//! Searching: suggestions, local matches, then the network.
use super::*;

impl App {
    /// Fetches YouTube Music account search history & live suggestions for `input`.
    pub(super) fn request_search_suggestions(&mut self, input: String) {
        self.search_asked_for = Some(input.clone());
        self.ask_account(async move {
            let Ok(api) = suggest_api().await else { return Got::SearchSuggestions(input, Vec::new()) };
            let list = api.search_suggestions(input.clone()).await.unwrap_or_default();
            Got::SearchSuggestions(input, list)
        });
    }

    /// Searches YouTube Music — or opens Spotify, SoundCloud, YouTube song/album/playlist/artist links directly.
    pub(super) fn search(&mut self) {
        let q = self.query.trim().to_string();
        if q.is_empty() {
            return;
        }
        // Keep recent searches locally so newly searched terms show immediately in the search popover.
        pill::drop_search(&mut self.search_history, &q);
        self.search_history.insert(0, q.clone());
        self.search_history.truncate(12);
        self.search_open = false;
        self.searches += 1;
        self.page_origin = None;
        self.page_requests += 1;
        self.shelf_pending = false;
        self.page_interrupted_shelf = false;
        self.search_origin = None;
        self.local_shown = None;
        let n = self.searches;
        if let Some(target) = rymplayer::links::parse(&q) {
            use rymplayer::links::Target;
            match target {
                Target::Album(id) => {
                    self.open_album("Album".into(), id);
                    return;
                }
                Target::Playlist(id) => {
                    self.open_link("Playlist".into(), rymplayer::api::Link::Playlist(id));
                    return;
                }
                Target::Mix(id) => {
                    self.open_link("Mix".into(), rymplayer::api::Link::Mix(id));
                    return;
                }
                Target::Artist(cid) => {
                    let ar = self.config.arabic;
                    self.page = Page::Songs;
                    self.toast(if ar { "جاي يفتح صفحة الفنان…" } else { "Opening artist…" });
                    let request = self.begin_page_request();
                    self.ask_account(async move {
                        let res = async {
                            let api = match signed().await {
                                Ok(a) => a,
                                Err(_) => rymplayer::api::Api::guest().await?,
                            };
                            api.artist_page(cid).await
                        }
                        .await;
                        Got::Page(request, if ar { "الفنان".into() } else { "Artist".into() }, res)
                    });
                    return;
                }
                Target::Spotify { link, .. } => {
                    self.toast(if self.config.arabic { "جاي يستورد رابط سبوتيفاي…" } else { "Importing Spotify link…" });
                    self.ask_account(async move {
                        let res = async {
                            let api = match signed().await {
                                Ok(a) => a,
                                Err(_) => rymplayer::api::Api::guest().await?,
                            };
                            rymplayer::spotify::import(api, link).await
                        }
                        .await;
                        Got::Found(n, res)
                    });
                    return;
                }
                Target::SoundCloud { link, .. } => {
                    self.toast(if self.config.arabic { "جاي يفتح رابط ساوندكلاود…" } else { "Opening SoundCloud link…" });
                    self.ask(async move { Got::Found(n, rymplayer::soundcloud::open_link(link).await) });
                    return;
                }
                Target::Song(vid) => {
                    self.toast(if self.config.arabic { "جاي يفتح رابط الأغنية…" } else { "Opening song link…" });
                    self.ask(async move {
                        Got::Found(n, async { rymplayer::api::Api::guest().await?.search(vid).await }.await)
                    });
                    return;
                }
            }
        }
        self.search_origin = Some(self.search_position(n));
        self.toast(format!("… {q}"));
        let (tx, wake, dirs) = (self.tx.clone(), self.wake.clone(), self.local_dirs());
        self.ask(async move {
            let words = q.clone();
            let online = tokio::spawn(async move { rymplayer::api::Api::guest().await?.search(words).await });
            let hits = tokio::task::spawn_blocking(move || rymplayer::local::matches(&q, &dirs, LOCAL_HITS)).await.unwrap_or_default();
            // Sent from this same job, so it can't arrive after the network's answer.
            if !hits.is_empty() {
                let _ = tx.send(Got::Local(n, hits));
                if let Some(w) = &wake {
                    let _ = w.send_event(UserEvent::Wake);
                }
            }
            Got::Found(n, online.await.unwrap_or_else(|e| Err(e.into())))
        });
    }

    pub(super) fn begin_page_request(&mut self) -> u64 {
        self.page_interrupted_shelf |= self.shelf_pending;
        self.shelf_pending = false;
        self.searches += 1;
        self.search_origin = None;
        self.local_shown = None;
        self.page_requests += 1;
        let request = self.page_requests;
        self.page_origin = Some(self.search_position(request));
        request
    }

    pub(super) fn accepts_page_reply(&self, request: u64) -> bool {
        page_reply_matches(self.page_origin.as_ref(), &self.search_position(request))
    }

    pub(super) fn search_position(&self, search: u64) -> SearchOrigin {
        SearchOrigin {
            search,
            page: self.page,
            shelf: self.shelf,
            title: self.view_title.clone(),
            playlists: self.playlists.len(),
            ticket: self.ticket,
            kb_row: self.kb_row,
            queue: self.queue.clone(),
        }
    }

    /// The player going on by itself (the song ended, the radio after it) isn't the user's choice:
    /// a search still waiting stays theirs.
    pub(super) fn by_itself(&mut self, change: impl FnOnce(&mut Self)) {
        let before = self.search_origin.as_ref().map(|o| self.search_position(o.search));
        // The same for the library matches on screen: the network's first song still plays.
        let untouched = self.local_shown.as_ref().is_some_and(|s| !s.picked(self.ticket, self.kb_row, &self.queue));
        change(self);
        if let Some(before) = before
            && let Some(saved) = self.search_origin.take()
        {
            let after = self.search_position(saved.search);
            self.search_origin = Some(carried(saved, &before, after));
        }
        if untouched && let Some(s) = &mut self.local_shown {
            (s.ticket, s.queue) = (self.ticket, self.queue.clone());
        }
    }

    pub(super) fn accepts_search_reply(&self, n: u64) -> bool {
        if n != self.searches {
            return false;
        }
        if let Some(shown) = self.local_shown.as_ref().filter(|shown| shown.search == n) {
            return shown.page == self.page && shown.shelf == self.shelf
                && self.playlists.is_empty() && shown.listed(&self.tracks, self.view_title.as_deref());
        }
        self.search_origin.as_ref().filter(|origin| origin.search == n).is_none_or(|origin| *origin == self.search_position(n))
    }

    /// RyM's folders: Music, the ones from the settings, and where RyM saves.
    pub(super) fn local_dirs(&self) -> Vec<std::path::PathBuf> {
        let mut dirs = rymplayer::local::folders(&self.config.local_folders);
        let saved = rymplayer::stream::music_dir();
        if !dirs.contains(&saved) {
            dirs.push(saved);
        }
        dirs
    }

    /// Lists this device's matches without playing any: the playing song and the queue stay.
    pub(super) fn show_local(&mut self, search: u64, hits: Vec<Track>) {
        let title = self.tr("البحث (الي على جهازك أولاً)", "Search (on this device first)").to_string();
        let queued: Vec<Track> = self.queue.iter().filter_map(|&i| self.tracks.get(i).cloned()).collect();
        // The song had ended and the radio was on its way: the longer list mustn't start one by itself.
        if self.radio_coming {
            self.stop_after_end();
        }
        self.song = keep_playing(&mut self.tracks, self.song, hits);
        let rows = self.tracks.len();
        self.queue = keep_queue(&mut self.tracks, queued);
        self.playlists.clear();
        self.reset_scroll();
        self.kb_row = None;
        self.list_in = 0.0;
        self.view_title = Some(title.clone());
        let ids = self.tracks.iter().map(|t| t.video_id.clone()).collect();
        self.search_origin = None;
        self.local_shown = Some(LocalShown { search, page: self.page, shelf: self.shelf, title, ids, rows, ticket: self.ticket, queue: self.queue.clone() });
        // Over the search's "…".
        self.show(PANEL);
    }

    /// The network's answer to a search whose local matches are on screen.
    pub(super) fn add_to_local(&mut self, shown: LocalShown, found: Vec<Track>) {
        // Another list was opened meanwhile: it isn't touched.
        if !self.playlists.is_empty() || !shown.listed(&self.tracks, self.view_title.as_deref()) {
            return;
        }
        let picked = shown.picked(self.ticket, self.kb_row, &self.queue);
        if let Some(row) = add_online(&mut self.tracks, shown.rows, found, picked) {
            self.queue.clear();
            self.playing = true;
            self.skip(row as isize - self.song as isize);
        }
    }
}
