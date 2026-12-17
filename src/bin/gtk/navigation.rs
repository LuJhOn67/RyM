//! Navigation.

use super::*;

pub(super) fn go(ui: &Shared, page: Page) {
    to_page(ui);
    // The page comes in: it fades in and rises a little (the class again on the next turn restarts it).
    let scroll = ui.borrow().w.scroll.clone();
    scroll.remove_css_class("page-in");
    glib::idle_add_local_once(move || scroll.add_css_class("page-in"));
    {
        let mut s = ui.borrow_mut();
        s.page = page.clone();
        s.page_id += 1;
    }
    match page {
        Page::Liked => {
            if let Some(api) = api_of(ui).filter(Api::logged_in) {
                let id = ui.borrow().page_id;
                ui.borrow_mut().tracks_loading = true;
                post(ui, async move { Ev::Paged(id, api.playlist_paged(LIKED_ID.into()).await) });
            }
            let liked = ui.borrow().liked_tracks.clone();
            ui.borrow_mut().tracks = liked;
        }
        Page::History => {
            if let Some(api) = api_of(ui).filter(Api::logged_in) {
                let id = ui.borrow().page_id;
                let mut s = ui.borrow_mut();
                s.tracks.clear();
                s.tracks_loading = true;
                spawn(&s, async move { Ev::Tracks(id, api.history().await) });
            }
        }
        _ => {}
    }
    render(ui);
}

/// Opens a list page that goes on as it's scrolled down (search results, a playlist).
pub(super) fn open_paged(ui: &Shared, title: String, load: impl Future<Output = anyhow::Result<rymplayer::api::Paged>> + Send + 'static) {
    to_page(ui);
    {
        let mut s = ui.borrow_mut();
        s.from_search = false;
        s.page = Page::Songs(title);
        s.page_id += 1;
        s.tracks.clear();
        s.tracks_loading = true;
        s.list_more = None;
        let id = s.page_id;
        spawn(&s, async move { Ev::Paged(id, load.await) });
    }
    render(ui);
}


/// The sound settings into the players (effects for every song, speed for the playing one) and
/// saved.
pub(super) fn apply_sound(ui: &Shared) {
    let s = ui.borrow();
    rymplayer::fx::set(s.config.fx());
    if let Some(a) = &s.audio {
        a.set_speed(s.config.speed);
    }
    s.config.save();
}

pub(super) fn switch(on: bool, ui: &Shared, set: impl Fn(&mut Config, bool) + 'static) -> gtk::Switch {
    let w = gtk::Switch::new();
    w.set_active(on);
    w.set_valign(Align::Center);
    let ui = ui.clone();
    w.connect_active_notify(move |w| {
        set(&mut ui.borrow_mut().config, w.is_active());
        apply_sound(&ui);
    });
    w
}

/// A text box saved into the config as it's typed (`set`), with `hint` while empty.
pub(super) fn text_entry(ui: &Shared, now: &str, hint: &str, set: impl Fn(&mut Config, String) + 'static) -> gtk::Entry {
    let e = gtk::Entry::new();
    e.set_text(now);
    e.set_placeholder_text(Some(hint));
    e.set_width_chars(24);
    e.set_valign(Align::Center);
    let ui = ui.clone();
    e.connect_changed(move |e| {
        let mut s = ui.borrow_mut();
        set(&mut s.config, e.text().trim().to_string());
        s.config.save();
    });
    e
}

/// Settings: RyM huB (sharing what plays, the link for listening XP), Last.fm, and RyM AI.
pub(super) fn accounts_settings(ui: &Shared, page: &gtk::Box, config: &Config) {
    page.append(&label("RyM huB", &["shelf"]));
    page.append(&setting_row(
        tr("Share what I play in RyM huB"),
        tr("Each song you play shows in the now-playing room of RyM huB, RyM's Discord server"),
        &switch(config.hub_share, ui, |c, on| c.hub_share = on),
    ));
    page.append(&setting_row(tr("Name shown there"), tr("Empty: no name, just the song"), &text_entry(ui, &config.hub_name, "", |c, t| c.hub_name = t.chars().take(32).collect())));
    let code = gtk::Entry::new();
    code.set_placeholder_text(Some(if config.hub_key.is_empty() { tr("Link code") } else { tr("Linked") }));
    code.set_width_chars(12);
    code.set_valign(Align::Center);
    {
        let ui = ui.clone();
        code.connect_activate(move |e| {
            let text = e.text().trim().to_string();
            if !text.is_empty() {
                e.set_text("");
                post(&ui, async move { Ev::HubLinked(rymplayer::discord::link_hub(text).await) });
            }
        });
    }
    page.append(&setting_row(tr("Link code"), tr("From /link in RyM huB: each song you play then earns listening XP and levels"), &code));

    page.append(&label("Last.fm", &["shelf"]));
    page.append(&setting_row(tr("API key"), "", &text_entry(ui, &config.lastfm_key, "", |c, t| c.lastfm_key = t)));
    page.append(&setting_row(tr("Shared secret"), "", &text_entry(ui, &config.lastfm_secret, "", |c, t| c.lastfm_secret = t)));
    let connected = !config.lastfm_session.is_empty();
    let (row, about) = text_button_row(
        "Last.fm",
        &if connected { format!("{} {}", tr("Connected as"), config.lastfm_user) } else { tr("Songs you play go into your Last.fm profile (needs an API key and secret from last.fm/api)").to_string() },
        if connected { tr("Disconnect") } else { tr("Connect") },
    );
    keep_setting_text("lastfm", &about);
    {
        let ui = ui.clone();
        row.1.connect_clicked(move |b| {
            let (key, secret, session, token) = {
                let s = ui.borrow();
                (s.config.lastfm_key.clone(), s.config.lastfm_secret.clone(), s.config.lastfm_session.clone(), s.lastfm_token.clone())
            };
            if !session.is_empty() {
                let mut s = ui.borrow_mut();
                s.config.lastfm_session.clear();
                s.config.lastfm_user.clear();
                s.config.save();
                b.set_label(tr("Connect"));
                about.set_text(tr("Songs you play go into your Last.fm profile (needs an API key and secret from last.fm/api)"));
            } else if key.is_empty() || secret.is_empty() {
                toast(&ui, tr("Put your Last.fm API key and secret first (last.fm/api)"));
            } else if let Some(token) = token {
                post(&ui, async move { Ev::LastFmSession(rymplayer::lastfm::finish(&key, &secret, &token).await) });
            } else {
                b.set_label(tr("Finish connecting"));
                about.set_text(tr("Allow RyM on the Last.fm page that opened, then press here"));
                post(&ui, async move { Ev::LastFmToken(rymplayer::lastfm::start(&key, &secret).await) });
            }
        });
    }
    page.append(&row.0);

    page.append(&label(tr("AI (smarter RaM points)"), &["shelf"]));
    use rymplayer::ai::Provider;
    let names: Vec<&str> = Provider::ALL.iter().map(|p| tr(p.name())).collect();
    let provider = gtk::DropDown::from_strings(&names);
    provider.set_selected(Provider::ALL.iter().position(|p| *p == Provider::from_name(&config.ai_provider)).unwrap_or(0) as u32);
    provider.set_valign(Align::Center);
    {
        let ui = ui.clone();
        provider.connect_selected_notify(move |d| {
            let mut s = ui.borrow_mut();
            s.config.ai_provider = Provider::ALL[d.selected() as usize % Provider::ALL.len()].name().to_string();
            // Another provider's model name doesn't fit this one.
            s.config.ai_model.clear();
            s.config.save();
            rymplayer::ai::forget_picks();
        });
    }
    page.append(&setting_row(tr("AI"), "", &provider));
    // The key is sealed apart, never in config.json.
    let key = gtk::PasswordEntry::new();
    key.set_show_peek_icon(true);
    key.set_valign(Align::Center);
    if rymplayer::secret::read_named(rymplayer::ai::KEY_NAME).is_some() {
        key.set_placeholder_text(Some("••••••••"));
    }
    key.connect_activate(|e| {
        let text = e.text().trim().to_string();
        if !text.is_empty() {
            let _ = rymplayer::secret::write_named(rymplayer::ai::KEY_NAME, &text);
            rymplayer::ai::forget_picks();
            e.set_text("");
            e.set_placeholder_text(Some("••••••••"));
        }
    });
    page.append(&setting_row(tr("API key"), Provider::from_name(&config.ai_provider).key_from(), &key));
    page.append(&setting_row(tr("Model"), tr("Empty: automatic"), &text_entry(ui, &config.ai_model, tr("Automatic"), |c, t| c.ai_model = t)));
    page.append(&setting_row(tr("Address (Custom only)"), tr("Like http://localhost:1234/v1"), &text_entry(ui, &config.ai_base, "", |c, t| c.ai_base = t)));
    page.append(&setting_row(
        tr("Tell the kinds apart"),
        tr("Artists RaM points doesn't know: the AI says songs, Husseini, Quran, nasheeds or talks (your own word still wins)"),
        &switch(config.ai_kinds, ui, |c, on| c.ai_kinds = on),
    ));
    page.append(&setting_row(tr("Order Up next"), tr("The songs RaM points picked, in the order that fits what's playing"), &switch(config.ai_up_next, ui, |c, on| c.ai_up_next = on)));
    page.append(&setting_row(
        tr("AI picks on the home page"),
        tr("A shelf of songs for your taste (asked every 12 hours)"),
        &switch(config.ai_picks, ui, |c, on| c.ai_picks = on),
    ));
    let (row, about) = text_button_row(tr("Test the AI"), &{
        let st = rymplayer::ai::status();
        if st.is_empty() { tr("What's sent: song titles and artists only").to_string() } else { st }
    }, tr("Test"));
    keep_setting_text("ai", &about);
    {
        let ui = ui.clone();
        row.1.connect_clicked(move |_| match rymplayer::ai::settings() {
            None => about.set_text(tr("Pick an AI and paste its key first")),
            Some(s) => {
                about.set_text(tr("Asking…"));
                post(&ui, async move { Ev::SettingText("ai", rymplayer::ai::test(&s).await.unwrap_or_else(|e| e.to_string())) });
            }
        });
    }
    page.append(&row.0);
}

/// RyM huB: the playing song sent (shared, or linked for listening XP), once per song.
pub(super) fn hub_share(ui: &Shared) {
    let (vid, name, key, share) = {
        let mut s = ui.borrow_mut();
        let Some(t) = s.q.now().cloned() else { return };
        let (share, key) = (s.config.hub_share, s.config.hub_key.clone());
        if (!share && key.is_empty()) || !rymplayer::is_youtube(&t.video_id) || s.hub_sent == t.video_id {
            return;
        }
        s.hub_sent = t.video_id.clone();
        (t.video_id, s.config.hub_name.clone(), key, share)
    };
    post(ui, async move {
        if let Err(e) = rymplayer::discord::share_now_playing(vid, name, key, share).await {
            log(&format!("RyM huB: {e}"));
        }
        Ev::Done
    });
}

/// RyM AI: the next 10 to 15 coming songs in the AI's order (the song played 25 s), unless 3 or
/// more of them were ordered before.
pub(super) fn ask_ai_order(ui: &Shared) {
    let (settings, now, recent, coming) = {
        let mut s = ui.borrow_mut();
        s.ai_order_due = false;
        let Some(settings) = rymplayer::ai::settings() else { return };
        let (Some(current), Some(now)) = (s.q.current, s.q.now().cloned()) else { return };
        let start = (current + 2).min(s.q.songs.len());
        if s.q.songs[start..].iter().filter(|t| s.ai_ordered.contains(&t.video_id)).count() >= 3 {
            return;
        }
        let coming: Vec<Track> = s.q.songs[start..].iter().take(rymplayer::ai::ORDER_BATCH).cloned().collect();
        if coming.len() < 3 {
            return;
        }
        let recent: Vec<Track> = s.q.songs[..current.min(s.q.songs.len())].iter().rev().take(8).cloned().collect();
        (settings, now, recent, coming)
    };
    post(ui, async move {
        let seed = now.video_id.clone();
        Ev::AiOrder(seed, rymplayer::ai::order(&settings, &now, &recent, &coming).await)
    });
}

/// Settings > Sound, the playing: gapless, the arrow keys' step, long talks' speed, headphones,
/// and the songs kept on this computer (how much, and clearing them).
pub(super) fn playback_settings(ui: &Shared, page: &gtk::Box, config: &Config) {
    page.append(&setting_row(tr("Gapless"), tr("With no crossfade, the next song starts the instant this one ends"), &switch(config.gapless, ui, |c, on| c.gapless = on)));
    page.append(&setting_row(
        tr("Ask when headphones connect"),
        tr("Headphones or Bluetooth with nothing playing: go on with your last songs, or a Road Radio mix"),
        &switch(config.headphones_prompt, ui, |c, on| c.headphones_prompt = on),
    ));
    // A dropdown of `values` (shown by `show`), `pick` the saved one, `set` on a change.
    fn choice<T: Copy + PartialEq + 'static>(ui: &Shared, values: &'static [T], now: T, show: impl Fn(T) -> String, set: impl Fn(&mut Config, T) + 'static) -> gtk::DropDown {
        let names: Vec<String> = values.iter().map(|v| show(*v)).collect();
        let refs: Vec<&str> = names.iter().map(String::as_str).collect();
        let d = gtk::DropDown::from_strings(&refs);
        d.set_selected(values.iter().position(|v| *v == now).unwrap_or(0) as u32);
        d.set_valign(Align::Center);
        let ui = ui.clone();
        d.connect_selected_notify(move |d| {
            let mut s = ui.borrow_mut();
            set(&mut s.config, values[d.selected() as usize % values.len()]);
            s.config.save();
        });
        d
    }
    const SEEK: [u32; 4] = [5, 10, 15, 30];
    page.append(&setting_row(tr("Arrow keys skip"), tr("How far the left and right arrow keys move in the song"), &choice(ui, &SEEK, config.seek_step, |v| format!("{v} s"), |c, v| c.seek_step = v)));
    let talk = choice(ui, &rymplayer::talk_place::SPEEDS, config.talk_speed, |v| format!("{v}×"), |c, v| c.talk_speed = v);
    {
        // A long talk playing now takes the new speed at once.
        let ui = ui.clone();
        talk.connect_selected_notify(move |_| {
            let s = ui.borrow();
            if let Some(a) = s.audio.as_ref().filter(|a| a.duration().is_some_and(rymplayer::talk_place::is_long)) {
                a.set_speed(s.config.talk_speed);
            }
        });
    }
    page.append(&setting_row(tr("Long talks' speed"), tr("Podcasts and talks over 20 minutes play at this speed, and go on where you stopped"), &talk));
    const CACHE: [u32; 7] = [0, 1, 2, 5, 10, 20, 50];
    let limit = choice(ui, &CACHE, config.cache_limit_gb, |v| if v == 0 { tr("No limit").to_string() } else { format!("{v} GB") }, |c, v| c.cache_limit_gb = v);
    {
        let ui = ui.clone();
        limit.connect_selected_notify(move |_| {
            let (gb, keep) = {
                let s = ui.borrow();
                (s.config.cache_limit_gb, s.q.now().map(|t| t.video_id.clone()).unwrap_or_default())
            };
            if gb > 0 {
                post(&ui, async move {
                    let _ = tokio::task::spawn_blocking(move || stream::trim_cache(gb, &keep)).await;
                    Ev::Done
                });
            }
        });
    }
    page.append(&setting_row(tr("Played songs kept"), tr("The oldest go once there are more"), &limit));
    let clear = Button::with_label(tr("Clear"));
    clear.set_valign(Align::Center);
    {
        let ui = ui.clone();
        clear.connect_clicked(move |b| {
            let keep = ui.borrow().q.now().map(|t| t.video_id.clone()).unwrap_or_default();
            b.set_sensitive(false);
            b.set_label(tr("Cleared"));
            post(&ui, async move {
                let _ = tokio::task::spawn_blocking(move || stream::clear_cache(&keep)).await;
                Ev::Done
            });
        });
    }
    page.append(&setting_row(tr("Clear cache"), &format!("{}: {}", tr("Played songs kept on this PC"), stream::size_text(stream::cache_size())), &clear));
}

/// Settings > Sound: crossfade, skip silence, equalizer, even loudness; Discord; floating lyrics.
pub(super) fn sound_settings(ui: &Shared, page: &gtk::Box, config: &Config) {
    page.append(&label(tr("Sound"), &["shelf"]));
    playback_settings(ui, page, config);
    let fade = Scale::with_range(Orientation::Horizontal, 0.0, 10.0, 1.0);
    fade.set_direction(gtk::TextDirection::Ltr);
    fade.set_value(config.crossfade as f64);
    fade.set_digits(0);
    fade.set_draw_value(true);
    fade.set_size_request(220, -1);
    {
        let ui = ui.clone();
        fade.connect_value_changed(move |w| {
            ui.borrow_mut().config.crossfade = w.value().round() as u8;
            apply_sound(&ui);
        });
    }
    page.append(&setting_row(tr("Crossfade"), tr("Seconds the end of a song and the start of the next play together (0 = off)"), &fade));
    page.append(&setting_row(tr("Smart Automix"), tr("Songs blend like a DJ mix: on the fade-out, on the beat, without the basses clashing"), &switch(config.automix, ui, |c, on| c.automix = on)));
    page.append(&setting_row(tr("Skip non-music parts"), tr("SponsorBlock: a music video's intro, talk and outro are skipped"), &switch(config.sponsorblock, ui, |c, on| c.sponsorblock = on)));
    page.append(&setting_row(tr("Remove vocals (karaoke)"), tr("The voice taken out (it sits in the middle of the stereo); the music stays"), &switch(config.vocals_off, ui, |c, on| {
        c.vocals_off = on;
        rymplayer::fx::set(c.fx());
    })));
    page.append(&setting_row(tr("Romaji"), tr("Japanese lines in Latin letters under them"), &switch(config.romaji, ui, |c, on| c.romaji = on)));
    {
        // RaM points: Up next from familiar songs to new ones.
        let names: Vec<&str> = rymplayer::ram_points::DISCOVERY_NAMES.iter().map(|n| tr(n)).collect();
        let pick = gtk::DropDown::from_strings(&names);
        pick.set_selected(config.discovery.min(5) as u32);
        pick.set_valign(Align::Center);
        let ui = ui.clone();
        pick.connect_selected_notify(move |d| {
            let level = d.selected().min(5) as u8;
            rymplayer::ram_points::set_discovery(level);
            let mut s = ui.borrow_mut();
            s.config.discovery = level;
            s.config.save();
        });
        page.append(&setting_row(tr("Familiar or new"), tr("Up next: songs you like, or songs you haven't heard"), &pick));
    }
    {
        // The alarm: on or off, and its time (07:30).
        let row = gtk::Box::new(Orientation::Horizontal, 8);
        let time = gtk::Entry::new();
        time.set_text(if config.alarm_time.is_empty() { "07:30" } else { &config.alarm_time });
        time.set_width_chars(6);
        time.set_max_length(5);
        time.set_valign(Align::Center);
        {
            let ui = ui.clone();
            time.connect_changed(move |e| {
                let t = e.text().to_string();
                let ok = t.split_once(':').and_then(|(h, m)| Some((h.parse::<u32>().ok()?, m.parse::<u32>().ok()?))).filter(|(h, m)| *h < 24 && *m < 60);
                if let Some((h, m)) = ok {
                    let mut s = ui.borrow_mut();
                    s.config.alarm_time = format!("{h:02}:{m:02}");
                    s.config.alarm_rang.clear();
                    s.config.save();
                }
            });
        }
        row.append(&time);
        row.append(&switch(config.alarm_on, ui, |c, on| c.alarm_on = on));
        page.append(&setting_row(tr("Alarm"), tr("Music starts at this time (RyM has to be open)"), &row));
    }
    {
        // Japanese lyrics: English under each line, or not (the lyrics shown again either way).
        let w = gtk::Switch::new();
        w.set_active(config.lyrics_translation);
        w.set_valign(Align::Center);
        let page_ui = ui.clone();
        let ui = ui.clone();
        w.connect_active_notify(move |w| {
            let lyrics = {
                let mut s = ui.borrow_mut();
                s.config.lyrics_translation = w.is_active();
                s.config.save();
                s.lyrics.clone()
            };
            if lyrics.is_some() {
                let shown = lyrics.and_then(|l| now_playing(&ui).map(|t| (t, l)));
                // Turned on: the saved lyrics may already hold the English.
                let l = shown.map(|(t, l)| rymplayer::lyrics::cached(&t.video_id).flatten().filter(|c| c.source == l.source).unwrap_or(l));
                show_lyrics(&ui, l);
            }
        });
        let size = Scale::with_range(Orientation::Horizontal, 14.0, 48.0, 1.0);
        size.set_direction(gtk::TextDirection::Ltr);
        size.set_value(config.lyrics_font as f64);
        size.set_digits(0);
        size.set_draw_value(true);
        size.set_size_request(220, -1);
        {
            let ui = page_ui.clone();
            size.connect_value_changed(move |w| {
                let px = w.value().round() as u8;
                apply_lyrics_font(px);
                let mut s = ui.borrow_mut();
                s.config.lyrics_font = px;
                s.config.save();
            });
        }
        page.append(&setting_row(tr("Lyrics size"), tr("How big the lyrics are on the song's page"), &size));
        const SIZES: [f32; 3] = [1.0, 1.2, 1.4];
        let names = [tr("Normal"), tr("Bigger"), tr("Biggest")];
        let buttons = gtk::DropDown::from_strings(&names);
        buttons.set_selected(SIZES.iter().position(|v| (*v - config.button_size).abs() < 0.01).unwrap_or(0) as u32);
        {
            let ui = page_ui.clone();
            buttons.connect_selected_notify(move |d| {
                let k = SIZES.get(d.selected() as usize).copied().unwrap_or(1.0);
                apply_button_size(k);
                let mut s = ui.borrow_mut();
                s.config.button_size = k;
                s.config.save();
            });
        }
        page.append(&setting_row(tr("Button size"), tr("Bigger buttons and icons, easier to hit"), &buttons));
        // In Arabic every song not in Arabic gets Arabic under its lines; in English, Japanese songs get English.
        let about = if config.arabic {
            tr("Arabic in small letters under each line of songs in other languages (also the Translation button above the lyrics)")
        } else {
            tr("English in small letters under each line: the lyrics site's own translation, else a machine translation")
        };
        page.append(&setting_row(tr("Translate lyrics"), about, &w));
    }
    page.append(&setting_row(
        "Seamless Music",
        tr("Music playing on your phone can move to this PC (same Wi-Fi and Google account); off: the phone is ignored"),
        &switch(config.cross_ears, ui, |c, on| c.cross_ears = on),
    ));
    page.append(&setting_row(
        tr("Take over from the phone"),
        tr("Music playing on your phone (same Wi-Fi and account) moves here when RyM opens; off: it asks first"),
        &switch(config.link_auto, ui, |c, on| c.link_auto = on),
    ));
    page.append(&setting_row(tr("Tell the phone what plays here"), tr("Open RyM on your phone and it takes the music from here"), &switch(config.link_announce, ui, |c, on| c.link_announce = on)));
    page.append(&setting_row(
        tr("Remote from the phone"),
        tr("Your phone can play, pause, skip, seek and set the volume here, and play along in step"),
        &switch(config.remote_control, ui, |c, on| c.remote_control = on),
    ));
    let ip = rymplayer::link::lan_ipv4().map(|ip| ip.to_string());
    let (row, _) = text_button_row(
        tr("This PC's address"),
        &ip.as_ref().map_or_else(|| tr("Not on a network").to_string(), |ip| format!("{ip} · {}", tr("Phone on another Wi-Fi or router: type it on the phone, Settings > Devices > PC address"))),
        tr("Copy"),
    );
    {
        let ui = ui.clone();
        row.1.connect_clicked(move |b| match &ip {
            Some(ip) => {
                b.clipboard().set_text(ip);
                toast(&ui, tr("Address copied"));
            }
            None => toast(&ui, tr("Not on a network")),
        });
    }
    page.append(&row.0);
    let (row, _) = text_button_row(tr("Mix Tastes"), tr("Your top songs and the phone's (RaM points), mixed into one queue · same Wi-Fi and account"), tr("Mix"));
    {
        let ui = ui.clone();
        row.1.connect_clicked(move |_| {
            let phone = ui.borrow().last_phone.clone();
            match phone {
                Some((ip, port, key)) => {
                    toast(&ui, tr("Mixing your tastes…"));
                    post(&ui, async move { Ev::Blended(rymplayer::link::fetch_top(ip, port, &key).await) });
                }
                None => toast(&ui, tr("No phone heard yet (same Wi-Fi and account, RyM open on it)")),
            }
        });
    }
    page.append(&row.0);
    let on = ui.borrow().focus.on();
    let (row, about) = text_button_row(tr("Focus timer"), &focus_text(ui), tr(if on { "Stop" } else { "Start" }));
    keep_setting_text("focus", &about);
    {
        let ui = ui.clone();
        row.1.connect_clicked(move |b| {
            toggle_focus(&ui);
            b.set_label(tr(if ui.borrow().focus.on() { "Stop" } else { "Start" }));
        });
    }
    page.append(&row.0);
    page.append(&setting_row(tr("Skip silence"), tr("A quiet start is skipped; a long quiet end finishes the song"), &switch(config.skip_silence, ui, |c, on| c.skip_silence = on)));
    page.append(&setting_row(tr("Even loudness"), tr("Every song at about the same loudness, without sudden loud parts"), &switch(config.normalize, ui, |c, on| c.normalize = on)));

    let names: Vec<&str> = rymplayer::fx::PRESETS.iter().map(|p| tr(p.0)).collect();
    let preset = gtk::DropDown::from_strings(&names);
    preset.set_selected(config.eq_preset as u32);
    let bands = gtk::Box::new(Orientation::Horizontal, 14);
    // Low to high, left to right, in Arabic too.
    bands.set_direction(gtk::TextDirection::Ltr);
    let mut sliders = Vec::new();
    for (i, hz) in rymplayer::fx::BANDS.iter().enumerate() {
        let col = gtk::Box::new(Orientation::Vertical, 4);
        let sl = Scale::with_range(Orientation::Vertical, -12.0, 12.0, 0.5);
        sl.set_inverted(true);
        sl.set_size_request(-1, 130);
        sl.set_draw_value(false);
        sl.set_value(config.fx().eq[i] as f64);
        col.append(&sl);
        col.append(&label(&if *hz >= 1000.0 { format!("{}k", hz / 1000.0) } else { format!("{hz}") }, &["dim", "small"]));
        bands.append(&col);
        sliders.push(sl);
    }
    {
        let (ui, sliders) = (ui.clone(), sliders.clone());
        preset.connect_selected_notify(move |d| {
            let gains = {
                let mut s = ui.borrow_mut();
                s.config.eq_preset = d.selected() as usize;
                // The EQ changed by hand: it's this output device's from now on.
                let s = &mut *s;
                s.device_eq.changed(&mut s.config);
                s.config.fx().eq
            };
            apply_sound(&ui);
            // The sliders show the preset (moving one makes it "Custom").
            for (sl, g) in sliders.iter().zip(gains) {
                sl.set_value(g as f64);
            }
        });
    }
    for (i, sl) in sliders.iter().enumerate() {
        let (ui, preset) = (ui.clone(), preset.clone());
        sl.connect_change_value(move |_, _, v| {
            let custom = rymplayer::fx::PRESETS.len() - 1;
            {
                let mut s = ui.borrow_mut();
                if s.config.eq_preset != custom {
                    s.config.eq_custom = s.config.fx().eq;
                }
                s.config.eq_custom[i] = v.clamp(-12.0, 12.0) as f32;
                s.config.eq_preset = custom;
                let s = &mut *s;
                s.device_eq.changed(&mut s.config);
            }
            if preset.selected() as usize != custom {
                preset.set_selected(custom as u32);
            }
            apply_sound(&ui);
            glib::Propagation::Proceed
        });
    }
    page.append(&setting_row(tr("Equalizer"), tr("Flat, Bass Boost, Vocal, Rock, Pop, or your own (move a band)"), &preset));
    page.append(&bands);

    page.append(&label(tr("Suggestions (RaM points)"), &["shelf"]));
    let summary = label(&ram_summary(), &["dim", "small"]);
    summary.set_wrap(true);
    summary.set_halign(Align::Start);
    page.append(&summary);
    let reset_all = Button::with_label(tr("Reset all"));
    reset_all.add_css_class("ghost");
    {
        // Twice to be sure: the first press asks.
        let asked = Rc::new(std::cell::Cell::new(None::<Instant>));
        let summary = summary.clone();
        reset_all.connect_clicked(move |b| {
            if asked.get().is_some_and(|at| at.elapsed() < Duration::from_secs(5)) {
                asked.set(None);
                rymplayer::ram_points::reset_all();
                b.set_label(tr("Reset all"));
                summary.set_text(tr("All points are back to 0"));
            } else {
                asked.set(Some(Instant::now()));
                b.set_label(tr("Press again to reset all points"));
            }
        });
    }
    page.append(&setting_row(tr("Reset all points"), "", &reset_all));
    let reset_neg = Button::with_label(tr("Reset"));
    reset_neg.add_css_class("ghost");
    {
        let summary = summary.clone();
        reset_neg.connect_clicked(move |_| {
            rymplayer::ram_points::reset_negative();
            summary.set_text(tr("Negative points are back to 0"));
        });
    }
    page.append(&setting_row(tr("Reset negative points only"), tr("Skipped songs come back; your favorites stay"), &reset_neg));
    // Only this kind (songs, Husseini, Quran...) in For you and Up next; empty: every kind heard.
    let kinds: Vec<&'static str> = std::iter::once("").chain(rymplayer::ram_points::Kind::ALL.iter().map(|k| k.name())).collect();
    let shown: Vec<&str> = kinds.iter().map(|k| if k.is_empty() { tr("Every kind heard") } else { tr(k) }).collect();
    let only = gtk::DropDown::from_strings(&shown);
    only.set_selected(kinds.iter().position(|k| *k == config.only_kind).unwrap_or(0) as u32);
    only.set_valign(Align::Center);
    {
        let ui = ui.clone();
        only.connect_selected_notify(move |d| {
            {
                let mut s = ui.borrow_mut();
                s.config.only_kind = kinds[d.selected() as usize % kinds.len()].to_string();
                s.config.save();
            }
            refresh_home(&ui);
        });
    }
    page.append(&setting_row(tr("Only this kind"), "", &only));
    // The points as a file (Downloads), and a file's points added (the newer play wins).
    let save = Button::with_label(tr("Save"));
    save.add_css_class("ghost");
    {
        let ui = ui.clone();
        save.connect_clicked(move |_| {
            let dir = directories::UserDirs::new().and_then(|u| u.download_dir().map(|d| d.to_path_buf())).unwrap_or_else(rymplayer::data_dir);
            let file = dir.join(format!("RyM RaM points {}.txt", rymplayer::ram_points::today()));
            match std::fs::write(&file, rymplayer::ram_points::export_scores()) {
                Ok(()) => toast(&ui, &format!("{} {}", tr("Points saved to"), file.display())),
                Err(e) => toast(&ui, &e.to_string()),
            }
        });
    }
    page.append(&setting_row(tr("Save points to a file"), tr("Your RaM points as a file: keep it, or open it in RyM on another device"), &save));
    let open = Button::with_label(tr("Open"));
    open.add_css_class("ghost");
    {
        let ui = ui.clone();
        open.connect_clicked(move |_| {
            let window = ui.borrow().w.window.clone();
            let ui = ui.clone();
            gtk::FileDialog::builder().title(tr("Add points from a file")).modal(true).build().open(Some(&window), None::<&gtk::gio::Cancellable>, move |file| {
                let Some(path) = file.ok().and_then(|f| f.path()) else { return };
                match std::fs::read_to_string(&path) {
                    Ok(text) if text.lines().any(|l| l.starts_with("#reset\t") || l.split('\t').count() >= 3) => {
                        let n = rymplayer::ram_points::merge_file(&text);
                        toast(&ui, &format!("{}: {n}", tr("Songs added or updated")));
                    }
                    Ok(_) => toast(&ui, tr("Not a RaM points file")),
                    Err(e) => toast(&ui, &e.to_string()),
                }
            });
        });
    }
    page.append(&setting_row(tr("Add points from a file"), tr("A RaM points file from RyM (PC or phone): for each song the newer play wins"), &open));
    // A day the points reset by themselves (empty: none).
    let date = gtk::Entry::new();
    date.set_text(&config.ram_reset_date);
    date.set_placeholder_text(Some("2026-12-31"));
    date.set_width_chars(12);
    {
        let ui = ui.clone();
        date.connect_changed(move |e| {
            let text = e.text();
            let mut s = ui.borrow_mut();
            if text.trim().is_empty() {
                s.config.ram_reset_date.clear();
            } else if let Some(d) = rymplayer::ram_points::reset_date(&text) {
                s.config.ram_reset_date = d;
            } else {
                e.add_css_class("error");
                return;
            }
            e.remove_css_class("error");
            s.config.save();
        });
    }
    page.append(&setting_row(tr("Reset on a date"), tr("Like 2026-12-31; empty: no date. On that day all points go back to 0"), &date));
    // Every week: off unless turned on, and only after the warning.
    let weekly = gtk::Switch::new();
    weekly.set_active(config.ram_weekly_reset);
    weekly.set_valign(Align::Center);
    {
        let ui = ui.clone();
        weekly.connect_active_notify(move |w| {
            let on = w.is_active();
            if on == ui.borrow().config.ram_weekly_reset {
                return;
            }
            if !on {
                let mut s = ui.borrow_mut();
                s.config.ram_weekly_reset = false;
                s.config.save();
                return;
            }
            w.set_active(false);
            let dialog = gtk::AlertDialog::builder()
                .modal(true)
                .message(tr("Turn on the weekly reset?"))
                .detail(tr("Every 7 days, all the points RyM learned from what you play go back to 0, and the suggestions start learning again from scratch. Your likes, playlists and history stay. You can still reset by hand or pick a date instead."))
                .buttons([tr("Cancel"), tr("Turn on")])
                .cancel_button(0)
                .default_button(1)
                .build();
            let window = ui.borrow().w.window.clone();
            let (ui, w) = (ui.clone(), w.clone());
            dialog.choose(Some(&window), None::<&gtk::gio::Cancellable>, move |answer| {
                if answer.is_ok_and(|i| i == 1) {
                    {
                        let mut s = ui.borrow_mut();
                        s.config.ram_weekly_reset = true;
                        // The first reset comes a week from now.
                        s.config.ram_last_reset = rymplayer::updates::now();
                        s.config.save();
                    }
                    w.set_active(true);
                }
            });
        });
    }
    page.append(&setting_row(tr("Weekly reset"), tr("Every 7 days all points go back to 0 (off unless you turn it on)"), &weekly));

    page.append(&label(tr("On this device"), &["shelf"]));
    let folders = gtk::Entry::new();
    folders.set_text(&config.local_folders.join("; "));
    folders.set_placeholder_text(Some("/home/you/Songs"));
    folders.set_width_chars(28);
    {
        let ui = ui.clone();
        folders.connect_changed(move |e| {
            let mut s = ui.borrow_mut();
            s.config.local_folders = e.text().split(';').map(|f| f.trim().to_string()).filter(|f| !f.is_empty()).collect();
            s.config.save();
        });
    }
    // The system's folder window: the folder picked joins the list.
    let add_folder = Button::with_label(tr("Add a folder"));
    add_folder.add_css_class("ghost");
    {
        let ui = ui.clone();
        let folders = folders.clone();
        add_folder.connect_clicked(move |_| {
            let dialog = gtk::FileDialog::builder().title(tr("Pick a music folder")).modal(true).build();
            let window = ui.borrow().w.window.clone();
            let folders = folders.clone();
            dialog.select_folder(Some(&window), None::<&gtk::gio::Cancellable>, move |picked| {
                let Some(dir) = picked.ok().and_then(|f| f.path()) else { return };
                let dir = dir.to_string_lossy().to_string();
                let mut list: Vec<String> = folders.text().split(';').map(|f| f.trim().to_string()).filter(|f| !f.is_empty()).collect();
                if !list.contains(&dir) {
                    list.push(dir);
                    // The box's own handler saves it.
                    folders.set_text(&list.join("; "));
                }
            });
        });
    }
    let folder_row = gtk::Box::new(Orientation::Horizontal, 8);
    folder_row.append(&folders);
    folder_row.append(&add_folder);
    page.append(&setting_row(tr("Other music folders"), tr("Besides your Music folder; separate them with ;"), &folder_row));

    page.append(&label("Discord", &["shelf"]));
    let app_id = gtk::Entry::new();
    app_id.set_text(&config.discord_app_id);
    app_id.set_placeholder_text(Some(tr("Application ID")));
    app_id.set_width_chars(22);
    {
        let ui = ui.clone();
        app_id.connect_changed(move |e| {
            let mut s = ui.borrow_mut();
            s.config.discord_app_id = e.text().trim().to_string();
            s.discord_sent = None;
            s.config.save();
        });
    }
    let discord = gtk::Switch::new();
    discord.set_active(config.discord);
    discord.set_valign(Align::Center);
    {
        let ui = ui.clone();
        discord.connect_active_notify(move |w| {
            let mut s = ui.borrow_mut();
            s.config.discord = w.is_active();
            s.discord_sent = None;
            s.config.save();
            if !s.config.discord {
                rymplayer::discord::show("", rymplayer::discord::Show::Off);
            }
        });
    }
    page.append(&setting_row(tr("Show on Discord"), tr("The song you're playing on your Discord profile (Discord must be running)"), &discord));
    page.append(&setting_row(tr("Discord application ID"), tr("Make an application at discord.com/developers and paste its ID"), &app_id));
    accounts_settings(ui, page, config);

    page.append(&label(tr("Floating lyrics"), &["shelf"]));
    let through = switch(config.overlay_click_through, ui, |c, on| c.overlay_click_through = on);
    {
        let ui = ui.clone();
        through.connect_active_notify(move |_| {
            let on = ui.borrow().config.lyrics_overlay;
            if on {
                show_overlay(&ui, false);
                show_overlay(&ui, true);
            }
        });
    }
    page.append(&setting_row(tr("Clicks go through"), tr("The floating lyrics can't be dragged then, and never get in the way"), &through));
}

/// The bar's speed and pitch: two sliders and the quick picks (Normal, Nightcore, Slowed).
pub(super) fn speed_popover(ui: &Shared) -> gtk::Popover {
    let pop = gtk::Popover::new();
    let col = gtk::Box::new(Orientation::Vertical, 8);
    col.set_margin_top(12);
    col.set_margin_bottom(12);
    col.set_margin_start(14);
    col.set_margin_end(14);
    let config = ui.borrow().config.clone();
    let slider = |name: &str, v: f32| {
        col.append(&label(name, &["dim", "small"]));
        let sl = Scale::with_range(Orientation::Horizontal, 0.5, 2.0, 0.05);
        sl.set_direction(gtk::TextDirection::Ltr);
        sl.set_value(v as f64);
        sl.set_digits(2);
        sl.set_draw_value(true);
        sl.set_size_request(240, -1);
        col.append(&sl);
        sl
    };
    let speed = slider(tr("Speed"), config.speed);
    let pitch = slider(tr("Pitch"), config.pitch);
    {
        let ui = ui.clone();
        speed.connect_value_changed(move |w| {
            ui.borrow_mut().config.speed = w.value() as f32;
            apply_sound(&ui);
        });
    }
    {
        let ui = ui.clone();
        pitch.connect_value_changed(move |w| {
            ui.borrow_mut().config.pitch = w.value() as f32;
            apply_sound(&ui);
        });
    }
    let modes = gtk::Box::new(Orientation::Horizontal, 6);
    for (name, sp, pi, _) in rymplayer::fx::MODES {
        let b = Button::with_label(tr(name));
        b.add_css_class("ghost");
        let (ui, speed, pitch) = (ui.clone(), speed.clone(), pitch.clone());
        b.connect_clicked(move |_| {
            ui.borrow_mut().config.set_mode(name);
            speed.set_value(sp as f64);
            pitch.set_value(pi as f64);
            apply_sound(&ui);
        });
        modes.append(&b);
    }
    col.append(&modes);
    // Smart automix on or off, from the player too (it shows the setting each time it opens).
    let mix_row = gtk::Box::new(Orientation::Horizontal, 10);
    mix_row.set_margin_top(6);
    let mix_name = label(tr("Smart Automix"), &["title"]);
    mix_name.set_hexpand(true);
    mix_row.append(&mix_name);
    let mix = switch(config.automix, ui, |c, on| c.automix = on);
    mix_row.append(&mix);
    col.append(&mix_row);
    // Skip silence too (the quiet starts and ends of songs, in mixes as well).
    let quiet_row = gtk::Box::new(Orientation::Horizontal, 10);
    let quiet_name = label(tr("Skip silence"), &["title"]);
    quiet_name.set_hexpand(true);
    quiet_row.append(&quiet_name);
    let quiet = switch(config.skip_silence, ui, |c, on| c.skip_silence = on);
    quiet_row.append(&quiet);
    col.append(&quiet_row);
    {
        let ui = ui.clone();
        pop.connect_show(move |_| {
            let (automix, skip) = {
                let s = ui.borrow();
                (s.config.automix, s.config.skip_silence)
            };
            mix.set_active(automix);
            quiet.set_active(skip);
        });
    }
    pop.set_child(Some(&col));
    pop
}

/// The bar's sleep timer: 15, 30, 45, 60 minutes or the end of the song; the last 10 seconds fade out.
pub(super) fn sleep_popover(ui: &Shared) -> gtk::Popover {
    let pop = gtk::Popover::new();
    let col = gtk::Box::new(Orientation::Vertical, 2);
    col.set_margin_top(8);
    col.set_margin_bottom(8);
    let mut choices: Vec<String> = [15, 30, 45, 60].iter().map(|m| count(*m, "minutes")).collect();
    choices.push(tr("End of this song").to_string());
    choices.push(tr("Off").to_string());
    for (i, text) in choices.iter().enumerate() {
        let b = Button::with_label(text);
        b.add_css_class("flat-row");
        let (ui, pop2) = (ui.clone(), pop.clone());
        b.connect_clicked(move |_| {
            pop2.popdown();
            let sleep = match i {
                0..=3 => Some(Sleep::At(Instant::now() + Duration::from_secs(15 * 60 * (i as u64 + 1)))),
                4 => Some(Sleep::EndOfSong),
                _ => None,
            };
            ui.borrow_mut().sleep = sleep;
            if let Some(a) = &ui.borrow().audio {
                a.set_fade(1.0);
            }
            toast(&ui, match sleep {
                Some(Sleep::At(_)) => tr("Sleep timer set"),
                Some(Sleep::EndOfSong) => tr("The music stops after this song"),
                None => tr("Sleep timer off"),
            });
        });
        col.append(&b);
    }
    pop.set_child(Some(&col));
    pop
}

/// "Your recap": hours listened (in all and this month), top songs, top artists this month.
pub(super) fn recap_page(ui: &Shared, wants: &mut Wants) -> gtk::Widget {
    let page = page_box();
    page.append(&label(tr("Your recap"), &["heading"]));
    let r = rymplayer::stats::recap();
    let numbers = gtk::Box::new(Orientation::Horizontal, 40);
    for (n, what) in [(r.hours_month, tr("hours this month")), (r.hours_total, tr("hours in all"))] {
        let col = gtk::Box::new(Orientation::Vertical, 2);
        col.append(&label(&format!("{n:.1}"), &["heading"]));
        col.append(&label(what, &["dim"]));
        numbers.append(&col);
    }
    page.append(&numbers);
    // RyM Rewind: this month in a line.
    let rewind = label(&rymplayer::ram_points::rewind_text(&rymplayer::ram_points::rewind(&rymplayer::recent::tracks())), &["dim"]);
    rewind.set_wrap(true);
    page.append(&rewind);
    page.append(&label(tr("Top songs"), &["shelf"]));
    if r.top_songs.is_empty() {
        page.append(&note(tr("Play some songs and they'll show here")));
    }
    for (t, plays) in &r.top_songs {
        let row = gtk::Box::new(Orientation::Horizontal, 12);
        row.append(&cover(&ui.borrow(), t.thumb.as_ref(), ROW_PX, 42, "cover", wants));
        let names = gtk::Box::new(Orientation::Vertical, 2);
        names.set_hexpand(true);
        names.append(&label(&t.title, &["title"]));
        names.append(&label(&t.artist, &["dim", "small"]));
        row.append(&names);
        row.append(&label(&count(*plays as usize, "plays"), &["dim", "small"]));
        let b = Button::new();
        b.add_css_class("flat-row");
        b.set_child(Some(&row));
        let (ui2, track) = (ui.clone(), t.clone());
        b.connect_clicked(move |_| play_with_radio(&ui2, track.clone()));
        page.append(&b);
    }
    page.append(&label(tr("Top artists this month"), &["shelf"]));
    for (artist, hours) in &r.top_artists {
        let row = gtk::Box::new(Orientation::Horizontal, 12);
        let name = label(artist, &["title"]);
        name.set_hexpand(true);
        row.append(&name);
        row.append(&label(&count((hours * 60.0).round() as usize, "minutes"), &["dim", "small"]));
        page.append(&row);
    }
    page.upcast()
}

/// The floating lyrics: a small borderless window above every other one (games too, when
/// they're windowed) with the sung line and the next. Dragged with the mouse, or set so clicks
/// go through it.
pub(super) fn show_overlay(ui: &Shared, on: bool) {
    if !on {
        if let Some((w, ..)) = ui.borrow_mut().overlay.take() {
            w.destroy();
        }
        return;
    }
    if ui.borrow().overlay.is_some() {
        return;
    }
    let win = gtk::Window::new();
    win.set_title(Some(OVERLAY_TITLE));
    win.set_decorated(false);
    win.set_default_size(760, 96);
    win.set_resizable(false);
    win.add_css_class("rym");
    win.add_css_class("overlay-win");
    let col = gtk::Box::new(Orientation::Vertical, 2);
    col.set_margin_top(10);
    col.set_margin_bottom(10);
    col.set_margin_start(18);
    col.set_margin_end(18);
    let now = label("♪", &["overlay-now"]);
    let next = label("", &["overlay-next"]);
    now.set_wrap(true);
    now.set_justify(gtk::Justification::Center);
    now.set_halign(Align::Center);
    next.set_halign(Align::Center);
    col.append(&now);
    col.append(&next);
    win.set_child(Some(&col));
    let through = ui.borrow().config.overlay_click_through;
    if !through {
        // Dragged anywhere with the left button.
        let press = gtk::GestureClick::new();
        let w = win.clone();
        press.connect_pressed(move |g, _, x, y| {
            if let (Some(surface), Some(device)) = (w.surface(), g.device())
                && let Ok(top) = surface.downcast::<gdk::Toplevel>()
            {
                top.begin_move(&device, g.current_button() as i32, x, y, g.current_event_time());
            }
        });
        win.add_controller(press);
    }
    win.present();
    // Above everything, and (if asked) not in the way of clicks.
    glib::timeout_add_local_once(Duration::from_millis(200), move || {
        #[cfg(windows)]
        overlay_on_top(through);
    });
    if through && let Some(surface) = win.surface() {
        surface.set_input_region(Some(&gtk::cairo::Region::create()));
    }
    ui.borrow_mut().overlay = Some((win, now, next));
}

pub(super) const OVERLAY_TITLE: &str = "RyM floating lyrics";

/// Windows: the floating lyrics window above every other (and clicks through it, when asked).
#[cfg(windows)]
pub(super) fn overlay_on_top(click_through: bool) {
    window_on_top(OVERLAY_TITLE, click_through);
}

/// Windows: one of our small windows (by its title) above every other, out of the taskbar.
#[cfg(windows)]
pub(super) fn window_on_top(window_title: &str, click_through: bool) {
    #[link(name = "user32")]
    unsafe extern "system" {
        fn FindWindowW(class: *const u16, title: *const u16) -> isize;
        fn SetWindowPos(hwnd: isize, after: isize, x: i32, y: i32, cx: i32, cy: i32, flags: u32) -> i32;
        fn GetWindowLongPtrW(hwnd: isize, index: i32) -> isize;
        fn SetWindowLongPtrW(hwnd: isize, index: i32, value: isize) -> isize;
    }
    let title: Vec<u16> = window_title.encode_utf16().chain(Some(0)).collect();
    // SAFETY: plain Win32 calls with a NUL-terminated title; a missing window gives 0 and is skipped.
    unsafe {
        let hwnd = FindWindowW(std::ptr::null(), title.as_ptr());
        if hwnd == 0 {
            return;
        }
        const HWND_TOPMOST: isize = -1;
        const SWP_NOMOVE: u32 = 0x2;
        const SWP_NOSIZE: u32 = 0x1;
        const SWP_NOACTIVATE: u32 = 0x10;
        SetWindowPos(hwnd, HWND_TOPMOST, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
        // Not in the taskbar or Alt+Tab (a tool window).
        const GWL_EXSTYLE: i32 = -20;
        const WS_EX_TOOLWINDOW: isize = 0x80;
        let style = GetWindowLongPtrW(hwnd, GWL_EXSTYLE);
        let _ = click_through;
        SetWindowLongPtrW(hwnd, GWL_EXSTYLE, style | WS_EX_TOOLWINDOW);
    }
}

/// The open page's next part, when it goes on and nothing is loading already.
pub(super) fn load_more(ui: &Shared) {
    let Some(api) = api_of(ui) else { return };
    let (more, id) = {
        let Ok(mut s) = ui.try_borrow_mut() else { return };
        if s.loading_more || s.tracks_loading || s.home_loading {
            return;
        }
        let more = match s.page {
            Page::Home => s.home_more.clone(),
            Page::Songs(_) | Page::Liked => s.list_more.clone(),
            _ => None,
        };
        let Some(more) = more else { return };
        s.loading_more = true;
        if let Some(spin) = s.more_spinner.as_ref().and_then(glib::WeakRef::upgrade) {
            spin.set_visible(true);
            spin.start();
        }
        (more, s.page_id)
    };
    post(ui, async move { Ev::More(id, api.more(more).await) });
}

/// The next part of the open page, put under what's there (nothing already on the page).
pub(super) fn add_more(ui: &Shared, part: rymplayer::api::Paged) {
    let mut wants = Wants::new();
    let (fresh, home, target) = {
        let mut s = ui.borrow_mut();
        let home = s.page == Page::Home;
        let have: HashSet<String> = if home { s.home.iter().map(item_key).collect() } else { s.tracks.iter().map(|t| t.video_id.clone()).collect() };
        let mut seen = have;
        let fresh: Vec<Track> = part.tracks.into_iter().filter(|t| seen.insert(item_key(t))).collect();
        if home {
            s.home_more = part.more;
            s.home.extend(fresh.iter().cloned());
        } else {
            s.list_more = part.more;
            s.tracks.extend(fresh.iter().cloned());
        }
        (fresh, home, s.more_box.as_ref().and_then(glib::WeakRef::upgrade))
    };
    let Some(target) = target else { return };
    if home {
        for (name, items) in shelves(fresh.clone()) {
            target.append(&label(shelf_name(&name), &["shelf"]));
            let grid = home_grid();
            for t in items {
                grid.insert(&home_card(ui, &t, &mut wants), -1);
            }
            target.append(&grid);
        }
    } else {
        let start = ui.borrow().tracks.len() - fresh.len();
        let playing = now_playing(ui).map(|t| t.video_id);
        for (i, t) in fresh.iter().enumerate() {
            target.append(&song_row(ui, start + i, t, playing.as_deref(), &mut wants));
        }
    }
    want_covers(ui, wants);
    refresh_hearts(ui);
    let ids: Vec<String> = fresh.iter().filter(|t| t.link.is_none()).map(|t| t.video_id.clone()).collect();
    post(ui, async move {
        stream::look_ahead(ids).await;
        Ev::Done
    });
    // Still short of the bottom: the next part comes too.
    let ui = ui.clone();
    glib::idle_add_local_once(move || {
        let a = ui.borrow().w.scroll.vadjustment();
        if a.value() + a.page_size() >= a.upper() - 700.0 {
            load_more(&ui);
        }
    });
}

pub(super) fn item_key(t: &Track) -> String {
    match &t.link {
        Some(Link::Playlist(id) | Link::Album(id) | Link::Mix(id)) => id.clone(),
        None => t.video_id.clone(),
    }
}

/// Opens a list page and loads its songs.
pub(super) fn open_songs(ui: &Shared, title: String, load: impl Future<Output = anyhow::Result<Vec<Track>>> + Send + 'static) {
    to_page(ui);
    {
        let mut s = ui.borrow_mut();
        s.from_search = false;
        s.page = Page::Songs(title);
        s.page_id += 1;
        s.tracks.clear();
        s.tracks_loading = true;
        let id = s.page_id;
        spawn(&s, async move { Ev::Tracks(id, load.await) });
    }
    render(ui);
}

/// "Play in RyM": a link from outside (the command line, a `rym://` link, another copy of RyM).
/// A song plays now, as one picked by hand (RaM points: a song below zero comes back to zero),
/// with its radio after it; a playlist, an album, a mix or an artist opens.
pub(super) fn open_incoming(ui: &Shared, link: String) {
    use rymplayer::links::Target;
    use rymplayer::plugins;
    let Some(target) = rymplayer::links::parse(&link) else {
        toast(ui, tr("Not a YouTube Music link"));
        return;
    };
    let Some(api) = api_of(ui) else {
        ui.borrow_mut().pending_link = Some(link);
        return;
    };
    match target {
        Target::Song(id) => {
            toast(ui, &format!("{}…", tr("Loading")));
            post(ui, async move { Ev::Handed(Ok(core::song_with_radio(api, id).await)) });
        }
        Target::Playlist(id) => open_paged(ui, tr("Playlist").into(), api.playlist_paged(id)),
        Target::Album(id) => open_songs(ui, tr("Album").into(), api.album_tracks(id)),
        Target::Mix(id) => open_songs(ui, tr("Mix").into(), api.mix_tracks(id)),
        Target::Artist(id) => open_songs(ui, tr("Artist").into(), api.artist_page(id)),
        t @ Target::Spotify { one_song: true, .. } if has_plugin(ui, plugins::SPOTIFY) => {
            toast(ui, tr("Finding the Spotify songs on YouTube Music..."));
            post(ui, async move { Ev::Handed(core::found_song(api, t).await) });
        }
        t @ Target::SoundCloud { one_song: true, .. } if has_plugin(ui, plugins::SOUNDCLOUD) => post(ui, async move { Ev::Handed(core::found_song(api, t).await) }),
        // A Spotify or SoundCloud list (or its plugin isn't there: the search says so).
        Target::Spotify { link, .. } | Target::SoundCloud { link, .. } => search_songs(ui, link),
    }
}

pub(super) fn open_link(ui: &Shared, t: &Track) {
    let Some(api) = api_of(ui) else { return };
    match t.link.clone() {
        Some(Link::Playlist(id)) => open_paged(ui, t.title.clone(), api.playlist_paged(id)),
        Some(Link::Album(id)) => open_songs(ui, t.title.clone(), api.album_tracks(id)),
        Some(Link::Mix(id)) => open_songs(ui, t.title.clone(), api.mix_tracks(id)),
        None => {}
    }
}

pub(super) fn search_songs(ui: &Shared, q: String) {
    use rymplayer::{plugins, soundcloud, spotify};
    if soundcloud::is_link(&q) || searching_soundcloud(ui) {
        if !has_plugin(ui, plugins::SOUNDCLOUD) {
            toast(ui, tr("Install the SoundCloud plugin to open SoundCloud links"));
            return;
        }
        if soundcloud::is_link(&q) {
            open_songs(ui, "SoundCloud".into(), soundcloud::open_link(q));
        } else {
            open_songs(ui, format!("SoundCloud: \"{q}\""), soundcloud::search(q));
            ui.borrow_mut().from_search = true;
        }
        return;
    }
    let Some(api) = api_of(ui) else {
        toast(ui, tr("Still connecting to YouTube Music"));
        return;
    };
    if spotify::is_link(&q) {
        if !has_plugin(ui, plugins::SPOTIFY) {
            toast(ui, tr("Install the Spotify plugin to open Spotify links"));
            return;
        }
        toast(ui, tr("Finding the Spotify songs on YouTube Music..."));
        open_songs(ui, "Spotify".into(), spotify::import(api, q));
        return;
    }
    // Search by lyrics: "lyrics: a line of the song".
    if let Some(words) = rymplayer::lyrics::lyrics_query(&q).map(str::to_string) {
        open_songs(ui, format!("{}: \"{words}\"", tr("By lyrics")), api.search_by_lyrics(words));
        ui.borrow_mut().from_search = true;
        return;
    }
    open_paged(ui, format!("{} \"{q}\"", tr("Results for")), api.search_with_youtube(q));
    ui.borrow_mut().from_search = true;
}

/// A fresh home feed: new songs on top, liked songs read on the way.
pub(super) fn refresh_home(ui: &Shared) {
    let Some(api) = api_of(ui) else { return };
    {
        let mut s = ui.borrow_mut();
        if s.home_loading && !s.home.is_empty() {
            return;
        }
        s.home_loading = true;
        spawn(&s, async move { Ev::Home(feed::refresh(api).await) });
    }
    if ui.borrow().page == Page::Home {
        render(ui);
    } else {
        go(ui, Page::Home);
    }
}
