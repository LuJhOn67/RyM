//! What goes on whether or not the window is drawn.
use super::*;

impl App {
    /// Adds the time heard since the last call to RyM's stats; nothing while paused or loading.
    pub(super) fn tick_listened(&mut self) {
        let elapsed = self.listen_at.elapsed().as_secs_f32();
        self.listen_at = Instant::now();
        if self.playing
            && !self.loading
            && self.audio.as_ref().is_some_and(|a| a.is_loaded())
            && let Some(t) = self.tracks.get(self.song)
        {
            rymplayer::stats::listened(t, home::listened_ms(elapsed, true));
        }
        self.order_up_next();
    }

    /// While a song plays, the next time the window looks different: the progress line moves
    /// a pixel, or the next lyrics line starts. Between a 20th of a second and one second, so
    /// a laptop isn't woken ten times a second for nothing.
    pub(super) fn next_change(&self) -> std::time::Duration {
        let hidden = self.unseen();
        if let Some(every) = look::frame_every(self.motion.moved, self.playing, hidden) {
            return every;
        }
        // A blend's volumes move in steps: they need to be small.
        if self.audio.as_ref().is_some_and(|a| a.crossfading()) {
            return std::time::Duration::from_millis(50);
        }
        let width = self.gpu.as_ref().map_or(1000.0, |g| self.progress_width(g)).max(1.0);
        let pixel = self.length() / width;
        let line = self.lyrics.iter().find(|(t, _)| *t > self.at).map_or(f32::MAX, |(t, _)| t - self.at);
        std::time::Duration::try_from_secs_f32(pixel.min(line).clamp(0.05, 1.0)).unwrap_or(std::time::Duration::from_secs(1))
    }

    /// Answers from the background, the playing song and what follows it: everything that must
    /// go on whether or not the window is drawn.
    pub(super) fn advance(&mut self) {
        while let Ok(got) = self.rx.try_recv() {
            let Some(got) = accounts::current(got, self.account) else { continue };
            match got {
                Got::Song(t, song) if t == self.ticket => {
                    let i = self.song;
                    self.loading = false;
                    self.trim_cache();
                    // The next two songs' links, now that this one has its own (shuffle picks later).
                    if !self.shuffle || !self.queue.is_empty() {
                        let next = home::up_next_indices(&self.queue, self.tracks.len(), self.song);
                        self.look_ahead(next.iter().skip(1).take(2).map(|&n| self.tracks[n].video_id.clone()).collect());
                    }
                    self.fetch_for_gapless();
                    // Its own listed length: the player may still hold the song before.
                    let known = extras::listed_secs(&self.tracks[i].duration);
                    let secs = if self.config.automix { rymplayer::automix::mix_secs(self.config.crossfade) } else { self.config.crossfade as f32 };
                    match (song, &mut self.audio) {
                        (Ok(p), Some(a)) => {
                            let res = if self.follow_ticket == t && a.is_loaded() {
                                if self.config.automix && secs > 0.0 {
                                    a.automix_to(&p, known, secs)
                                } else if secs > 0.0 {
                                    a.crossfade_to(&p, known, secs)
                                } else if self.config.gapless {
                                    a.gapless_to(&p, known)
                                } else {
                                    a.play(&p, known)
                                }
                            } else {
                                a.play(&p, known)
                            };
                            if let Err(e) = res {
                                eprintln!("{}: {e}", self.tracks[i].title);
                                // Else the song before would go on under this one's name.
                                a.stop();
                            }
                            // Set on every song: the one after a long talk goes back to the songs' speed.
                            let length = a.duration().or_else(|| extras::listed_secs(&self.tracks[i].duration));
                            a.set_speed(extras::speed_for(self.config.speed, self.config.talk_speed, length));
                            if self.resume_at > 1.0 {
                                a.seek(self.resume_at);
                                self.at = self.resume_at;
                                self.resume_at = 0.0;
                            }
                            if !self.playing {
                                a.pause();
                            }
                        }
                        (Err(e), audio) => {
                            eprintln!("{}: {e}", self.tracks[i].title);
                            self.playing = false;
                            if let Some(a) = audio {
                                a.stop();
                            }
                        }
                        _ => {}
                    }
                }
                Got::Cover(t, img, square) if t == self.ticket => {
                    self.tint = average(&img);
                    if let Some(g) = &mut self.gpu {
                        g.glass.invalidate_layers();
                        for (view, img) in [(&g.glass.views[0], &img), (&g.glass.views[2], &square)] {
                            let (w, h) = img.dimensions();
                            g.queue.write_texture(
                                wgpu::TexelCopyTextureInfo { texture: view.texture(), mip_level: 0, origin: wgpu::Origin3d::ZERO, aspect: wgpu::TextureAspect::All },
                                img,
                                wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(w * 4), rows_per_image: Some(h) },
                                wgpu::Extent3d { width: w, height: h, depth_or_array_layers: 1 },
                            );
                        }
                    }
                }
                Got::Lyrics(t, l, rom) if t == self.ticket => {
                    self.lyrics = l;
                    self.romaji = rom;
                }
                Got::Segments(t, segs) if t == self.ticket => {
                    self.skip_segments = segs;
                }
                Got::Said(msg) => self.toast(msg),
                Got::Colors(theme) => self.colors_read(theme),
                Got::Icon(path, img) => self.icon_picked(path, img),
                Got::Folder(dir) => self.folder_picked(dir),
                Got::Tool(said) => {
                    self.tools_note = said.clone();
                    self.toast(said);
                }
                Got::FocusSongs(Ok(list)) if self.focus.on() && !list.is_empty() => self.play_from(list, 0),
                Got::FocusSongs(_) => {}
                Got::InVlc(t, link) if t == self.ticket => self.vlc_ready(link),
                Got::AutoEq(found) => self.autoeq_found(found),
                Got::Taste(answer, fixing) => self.taste_answered(answer, fixing),
                Got::AiModels(server, models) => self.ai_models_arrived(server, models),
                Got::AiText(server, text) => self.ai_said(server, text),
                Got::Ordered(seed, order) => self.ordered(seed, order),
                Got::Cache(left, freed) => {
                    self.cache_bytes = left;
                    if let Some(freed) = freed {
                        // Songs fetched ahead may be gone with the rest.
                        self.looked_ahead.clear();
                        let size = rymplayer::stream::size_text(freed);
                        self.toast(if self.config.arabic { format!("انمسح {size} من الأغاني المحفوظة") } else { format!("Cleared {size} of saved songs") });
                    }
                }
                Got::ConfigChanged => {
                    self.ai_changed();
                    let fresh = rymplayer::config::Config::load();
                    apply_settings(&fresh);
                    let new_icon = fresh.gui_icon != self.config.gui_icon;
                    self.config_base = fresh.clone();
                    self.config = fresh;
                    self.apply_speed();
                    if new_icon {
                        self.apply_icon(&extras::icon_image(self.config.gui_icon.as_deref()));
                    }
                }
                Got::Thumb(id, Some(px)) => {
                    self.thumbs_failures.remove(&id);
                    if let (Some(ui), Some(g)) = (&mut self.ui, &self.gpu) {
                        // A cover pushed out can be asked for again when its row shows.
                        if let Some(gone) = ui.put_thumb(&g.queue, id, &px) {
                            self.thumbs_asked.remove(&gone);
                        }
                    }
                }
                Got::Thumb(id, None) => {
                    let failures = self.thumbs_failures.entry(id.clone()).or_default();
                    *failures = failures.saturating_add(1);
                    if *failures < 3 {
                        self.thumbs_retry.insert(id, Instant::now() + std::time::Duration::from_secs(30));
                    }
                }
                Got::Home(data) => {
                    self.home = Some(data);
                    self.home_at = Some(Instant::now());
                }
                Got::ForYou(account, _) if account != self.account => {}
                Got::ForYou(_, Ok(feed)) => self.for_you = feed,
                Got::LastFmToken(a) => self.lastfm_token(a),
                Got::LastFmSession(a) => self.lastfm_session(a),
                Got::HubLinked(a) => self.hub_linked(a),
                // Offline or signed out of date: the page keeps its own rows; try again on the next visit.
                Got::ForYou(_, Err(_)) => self.for_you_at = None,
                Got::Sources(t, all) if t == self.ticket => {
                    self.lyric_alts = all.into_iter().filter(|l| !l.synced.is_empty()).collect();
                    self.lyric_alt = 0;
                    if self.lyric_alts.is_empty() {
                        let msg = self.tr("ماكو مصدر ثاني للكلمات", "No other lyrics source").to_string();
                        self.toast(msg);
                    } else {
                        self.apply_lyric_alt();
                    }
                }
                Got::Update(found) if !self.updating => {
                    self.update_note = match found {
                        None => String::new(),
                        Some(None) => self.tr("محدّث", "up to date").to_string(),
                        Some(Some((v, file))) => {
                            // Windows only: the releases hold no Linux build of the engine.
                            if let Some(url) = file.filter(|_| cfg!(windows)) {
                                self.updating = true;
                                self.ask(async move { Got::Installed(rymplayer::updates::install(&url, |_| {}).await.map(|_| v).map_err(|e| e.to_string())) });
                                self.tr("جاي ينزّل الإصدار الجديد…", "Downloading the new version…").to_string()
                            } else {
                                format!("{} {v}", self.tr("إصدار جديد:", "new version:"))
                            }
                        }
                    };
                }
                Got::Update(_) => {}
                Got::Installed(Ok(v)) => {
                    self.update_note = format!("{v} {}", self.tr("تنزّل، ويشتغل من تعيد تشغيل البرنامج", "is ready: it starts the next time you open the app"));
                    let msg = self.update_note.clone();
                    self.toast(msg);
                }
                Got::Installed(Err(e)) => {
                    self.updating = false;
                    self.update_note = format!("{}: {e}", self.tr("التحديث ما نجح", "Update failed"));
                }
                Got::Media(key) => {
                    use souvlaki::MediaControlEvent as K;
                    match key {
                        K::Toggle => self.toggle(),
                        K::Play if !self.playing => self.toggle(),
                        K::Pause | K::Stop if self.playing => self.toggle(),
                        K::Next => self.next(),
                        K::Previous => self.skip(-1),
                        K::SetPosition(souvlaki::MediaPosition(at)) => {
                            if !self.loading
                                && let Some(a) = &self.audio
                            {
                                a.seek(at.as_secs_f32());
                            }
                        }
                        _ => {}
                    }
                }
                Got::SearchSuggestions(input, list) if input == self.query => {
                    self.search_suggestions = list;
                }
                Got::Screenshot(res, copied) => {
                    let ar = self.config.arabic;
                    let msg = match (res, copied) {
                        (Ok(name), true) => if ar { format!("تم حفظ ونسخ السكرين شوت (Ctrl+V): {name} 📸") } else { format!("Screenshot saved & copied (Ctrl+V): {name} 📸") },
                        (Ok(name), false) => if ar { format!("تم حفظ السكرين شوت: {name} 📸") } else { format!("Screenshot saved: {name} 📸") },
                        (Err(_), true) => if ar { "تم نسخ السكرين شوت للحافظة (Ctrl+V) لكن فشل الحفظ 📸".into() } else { "Copied to clipboard (Ctrl+V), but saving PNG failed 📸".into() },
                        (Err(e), false) => if ar { format!("تعذّر حفظ السكرين شوت: {e}") } else { format!("Screenshot failed: {e}") },
                    };
                    self.toast(msg);
                }
                Got::Theme(text) if text != self.saved => {
                    self.apply_theme(&text);
                    self.title();
                }
                // The first result plays, its name on the bar.
                Got::Local(n, _) | Got::Found(n, _) if !self.accepts_search_reply(n) => {
                    if cancel_search(&mut self.searches, n) {
                        self.search_origin = None;
                        self.local_shown = None;
                    }
                }
                Got::Local(n, hits) => self.show_local(n, hits),
                Got::Found(n, Ok(found)) if !found.is_empty() => {
                    self.search_origin = None;
                    // Over the search's "…": the lyrics of what plays redraw it.
                    self.show(PANEL);
                    match self.local_shown.take_if(|s| s.search == n) {
                        Some(shown) => self.add_to_local(shown, found),
                        None => self.play_from(found, 0),
                    }
                }
                Got::List(request, shelf, _) | Got::Playlists(request, shelf, _) if request != self.page_requests || shelf != self.shelf => {}
                Got::List(_, shelf, Ok(list)) if !list.is_empty() => {
                    self.shelf_pending = false;
                    self.view_title = None;
                    if shelf == Shelf::Home {
                        self.learn_kinds(&list);
                    }
                    // The song playing keeps playing, and stays in the list.
                    let again = std::mem::take(&mut self.refreshing);
                    let queued: Vec<Track> = if again { self.queue.iter().filter_map(|&i| self.tracks.get(i).cloned()).collect() } else { Vec::new() };
                    if !again {
                        self.reset_scroll();
                    }
                    self.kb_row = None;
                    self.look_ahead(list.iter().take(4).map(|t| t.video_id.clone()).collect());
                    self.song = keep_playing(&mut self.tracks, self.song, list);
                    self.queue = keep_queue(&mut self.tracks, queued);
                    self.list_in = 0.0;
                }
                Got::Page(request, _, _) if !self.accepts_page_reply(request) => {
                    if request == self.page_requests { self.page_origin = None; self.page_interrupted_shelf = false; }
                }
                Got::Page(_, title, Ok(list)) if !list.is_empty() => {
                    if self.radio_coming { self.stop_after_end(); }
                    let queued = self.page_origin.as_ref().filter(|origin| origin.queue != self.queue)
                        .map(|_| self.queue.iter().filter_map(|&i| self.tracks.get(i).cloned()).collect::<Vec<_>>());
                    self.page_origin = None;
                    self.page_interrupted_shelf = false;
                    self.view_title = Some(title);
                    self.playlists.clear();
                    self.queue.clear();
                    self.reset_scroll();
                    self.kb_row = None;
                    self.look_ahead(list.iter().take(4).map(|t| t.video_id.clone()).collect());
                    self.song = keep_playing(&mut self.tracks, self.song, list);
                    if let Some(queued) = queued { self.queue = keep_queue(&mut self.tracks, queued); }
                    self.list_in = 0.0;
                }
                Got::Page(_, _, r) => {
                    self.page_origin = None;
                    let why = r.err().map_or((if self.config.arabic { "فاضية" } else { "Empty" }).to_string(), |e| e.to_string());
                    self.toast(why);
                    if std::mem::take(&mut self.page_interrupted_shelf) && self.page == Page::Songs && self.view_title.is_none() {
                        self.open_shelf(self.shelf);
                    }
                }
                // Another song was picked while the auto radio was on its way.
                Got::Radio(request, _, ended, _) if (!ended && request != self.page_requests) || (ended && !self.radio_coming) => {}
                Got::Radio(_, title, ended, Ok(list)) if !list.is_empty() => {
                    let pending = if ended { self.page_origin.take() } else { None };
                    let interrupted = self.page_interrupted_shelf;
                    let shelf_pending = ended && self.shelf_pending;
                    let latest_request = self.page_requests;
                    let title = if self.config.arabic { format!("راديو: {title}") } else { format!("Radio: {title}") };
                    let start = |app: &mut Self| {
                        app.kb_row = None;
                        app.play_from(list, 0);
                        app.radio_started();
                        app.view_title = Some(title);
                    };
                    // The radio after the last song is the player's own doing; one asked for isn't.
                    if ended {
                        self.by_itself(start);
                    } else {
                        start(self);
                    }
                    if ended {
                        self.page_requests = latest_request;
                        self.shelf_pending = shelf_pending;
                    }
                    if let Some(origin) = pending {
                        self.page_origin = Some(self.search_position(origin.search));
                        self.page_interrupted_shelf = interrupted;
                    }
                    self.toast(if self.config.arabic { format!("اشتغل الراديو 📻 ({} أغنية)", self.tracks.len()) } else { format!("Radio started 📻 ({} songs)", self.tracks.len()) });
                }
                Got::Radio(_, _, ended, r) => {
                    let fallback = if self.config.arabic { "ما لقينا أغاني مشابهة" } else { "No similar songs found" };
                    let why = r.err().map_or(fallback.to_string(), |e| e.to_string());
                    self.toast(why);
                    // Nothing follows the song that ended: stop there, without asking again.
                    if ended {
                        self.stop_after_end();
                    }
                }
                Got::Downloaded(title, Ok(_)) => self.toast(if self.config.arabic { format!("انحفظت بالأوفلاين ✓ {title}") } else { format!("Saved offline ✓ {title}") }),
                Got::Downloaded(title, Err(e)) => self.toast(if self.config.arabic { format!("فشل تنزيل {title}: {e}") } else { format!("Download failed {title}: {e}") }),
                Got::Peer(note, ip) => self.heard_peer(note, ip),
                Got::LinkPause => self.phone_took_music(),
                Got::Remote(what, value) => self.remote(&what, value),
                Got::LinkKey(key) => self.link_key(key),
                Got::TookOver(device, state) => self.took_over(device, state),
                Got::Blended(theirs) => self.blended(theirs),
                Got::SignedIn(Ok(_)) => {
                    self.signing_in = false;
                    self.forget_feed();
                    // Maybe another account than before: its own key is asked for.
                    self.phone.forget();
                    self.phone_key();
                    self.fetch_likes();
                    self.toast(if self.config.arabic { "تم تسجيل الدخول ✓" } else { "Signed in ✓" });
                }
                Got::Liked(list) => self.take_likes(list),
                Got::SignedIn(Err(e)) => {
                    self.signing_in = false;
                    self.toast(if self.config.arabic { format!("ما كمل تسجيل الدخول: {e}") } else { format!("Sign-in didn't finish: {e}") });
                }
                Got::Playlists(_, _, Ok(p)) if !p.is_empty() => {
                    self.shelf_pending = false;
                    self.view_title = None;
                    self.playlists = p;
                    self.reset_scroll();
                }
                Got::List(_, _, r) => { self.shelf_pending = false; self.show(&format!("{}\n{PANEL}", r.err().map_or((if self.config.arabic { "فاضية" } else { "Empty" }).to_string(), |e| e.to_string()))); }
                Got::Playlists(_, _, r) => { self.shelf_pending = false; self.show(&format!("{}\n{PANEL}", r.err().map_or((if self.config.arabic { "ماكو قوائم" } else { "No playlists" }).to_string(), |e| e.to_string()))); }
                Got::Found(n, r) => {
                    self.search_origin = None;
                    let fallback = if self.config.arabic { "ماكو نتائج" } else { "No results" };
                    let why = r.err().map_or(fallback.to_string(), |e| e.to_string());
                    // The library's matches stay listed, and the song's panel with them.
                    if self.local_shown.take_if(|s| s.search == n).is_some() {
                        self.toast(why);
                    } else {
                        self.show(&format!("{why}\n{PANEL}"));
                    }
                }
                _ => {}
            }
        }
        // Before the match: a finished song gives way to the next one there.
        self.tick_listened();
        match &mut self.audio {
            // A real song: its own clock, and the next one when it ends.
            Some(a) if a.is_loaded() && !self.loading => {
                a.tick();
                self.at = a.position();
                // The place in a long talk (kept every 10 s at most).
                if self.at > 5.0
                    && let Some(t) = self.tracks.get(self.song)
                {
                    rymplayer::talk_place::note(&t.video_id, self.at, a.duration().unwrap_or(0.0));
                }
                if self.playing
                    && self.config.sponsorblock
                    && let Some(to) = rymplayer::sponsorblock::skip_to(&self.skip_segments, self.at)
                {
                    a.seek(to);
                    self.at = to;
                    self.line = None;
                    let msg = if self.config.arabic { "تخطّى مقطع غير موسيقي (SponsorBlock)" } else { "Skipped non-music segment (SponsorBlock)" };
                    self.status = Some((msg.to_string(), Instant::now()));
                }
                let (finished, duration) = (a.finished(), a.duration());
                // Looked for only near the end: it reads back seconds of what played.
                let near = duration.is_some_and(|d| self.at >= d - rymplayer::automix::WINDOW_SECS);
                let faded = self.config.automix && near && a.faded_out();
                if finished || (self.playing && self.follow_due(duration, faded)) {
                    self.by_itself(Self::advance_on_end);
                } else if self.playing && self.session_at.elapsed().as_secs() >= 20 {
                    self.save_session();
                }
            }
            // While the next song opens the player still holds the one before: only its fade moves.
            Some(a) => a.tick(),
            _ => {}
        }
        if self.last_flush.elapsed().as_secs() >= 30 {
            self.last_flush = Instant::now();
            self.rt.spawn_blocking(rymplayer::stats::flush);
        }
        if let Some(until) = self.sleep_until
            && Instant::now() >= until
        {
            self.sleep_until = None;
            if self.playing {
                self.toggle();
            }
            self.toast(if self.config.arabic { "انتهى مؤقت النوم — تم الإيقاف" } else { "Sleep timer ended — stopped" });
        }
        self.follow_lyrics();
        self.tell_media();
    }
}
