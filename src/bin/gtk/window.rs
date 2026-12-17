//! Window.

use super::*;

pub(super) fn build(app: &Application) {
    log(&format!("start: GTK ready after {} ms", since_start()));
    let config = Config::load();
    rymplayer::i18n::set_arabic(config.arabic);
    // Arabic: the whole window reads right to left.
    gtk::Widget::set_default_direction(if config.arabic { gtk::TextDirection::Rtl } else { gtk::TextDirection::Ltr });
    stream::use_source(config.source);
    rymplayer::ytmusicapi::use_engine(rymplayer::ytmusicapi::Engine::from_index(config.music_engine));
    rymplayer::ram_points::set_discovery(config.discovery);
    rymplayer::ytmusicapi::use_language(config.arabic);
    stream::prefer_lossless(config.prefer_lossless);
    stream::download_best(config.download_best);
    stream::download_parallel(config.download_connections, config.download_piece_mb);

    let provider = CssProvider::new();
    if let Some(display) = gdk::Display::default() {
        gtk::style_context_add_provider_for_display(&display, &provider, gtk::STYLE_PROVIDER_PRIORITY_APPLICATION);
    }
    apply_theme(&provider, config.gui_theme, current_colors(&config).as_ref());
    let lyrics_provider = CssProvider::new();
    if let Some(display) = gdk::Display::default() {
        gtk::style_context_add_provider_for_display(&display, &lyrics_provider, gtk::STYLE_PROVIDER_PRIORITY_APPLICATION + 1);
    }
    lyrics_provider.load_from_string(&lyrics_css(rymplayer::colors::PLAIN, ytm_layout(config.gui_theme)));
    apply_lyrics_font(config.lyrics_font);
    apply_button_size(config.button_size);

    let window = ApplicationWindow::builder().application(app).title("RyM").default_width(1240).default_height(800).build();
    window.add_css_class("rym");
    let ytm = ytm_layout(config.gui_theme);
    if ytm {
        window.add_css_class("ytm");
    }

    // Header: the system's title buttons, search in the middle, refresh at the end.
    let header = HeaderBar::new();
    let search = gtk::Entry::new();
    search.add_css_class("search");
    search.set_placeholder_text(Some(tr("Search songs, albums, artists")));
    search.set_primary_icon_name(Some("system-search-symbolic"));
    search.set_width_chars(46);
    let search_in = gtk::DropDown::from_strings(&["YouTube Music", "SoundCloud"]);
    search_in.set_tooltip_text(Some(tr("Search on")));
    let search_row = gtk::Box::new(Orientation::Horizontal, 6);
    search_row.append(&search_in);
    search_row.append(&search);
    header.set_title_widget(Some(&search_row));
    // Suggestions under the search box: the account's own search history (the same on the
    // phone), then YouTube Music's suggestions. It never takes the focus from the box.
    let suggest_box = gtk::Box::new(Orientation::Vertical, 0);
    let suggest = gtk::Popover::new();
    suggest.set_parent(&search);
    suggest.set_autohide(false);
    suggest.set_has_arrow(false);
    suggest.set_can_focus(false);
    suggest.set_position(gtk::PositionType::Bottom);
    suggest.set_halign(Align::Start);
    suggest.set_child(Some(&suggest_box));
    // RyM YTM: the menu button (folds the side menu) and the name on the left.
    let menu_button = icon_button("open-menu-symbolic", tr("Menu"), &[]);
    if ytm {
        header.add_css_class("ytm-head");
        header.pack_start(&menu_button);
        let logo = gtk::Box::new(Orientation::Horizontal, 6);
        let dot = Label::new(Some("▶"));
        dot.add_css_class("logo-dot");
        dot.set_valign(Align::Center);
        logo.append(&dot);
        logo.append(&label("RyM", &["logo"]));
        logo.set_margin_start(6);
        header.pack_start(&logo);
    }
    // The Google account: its picture (a menu with the name and Sign out), or "Sign in".
    let account = gtk::MenuButton::new();
    account.add_css_class("account");
    account.set_visible(false);
    let sign_in = Button::with_label(tr("Sign in"));
    sign_in.add_css_class("pill");
    sign_in.set_valign(Align::Center);
    sign_in.set_visible(false);
    header.pack_end(&account);
    header.pack_end(&sign_in);
    let refresh = icon_button("view-refresh-symbolic", tr("Refresh: new songs on top (F5)"), &[]);
    header.pack_end(&refresh);
    let from_link = icon_button("folder-download-symbolic", tr("Download from a link"), &[]);
    header.pack_end(&from_link);
    window.set_titlebar(Some(&header));

    // Rail (RyM YTM: a side menu with the pages' names, and the playlists under them).
    let rail_box = gtk::Box::new(Orientation::Vertical, 4);
    rail_box.add_css_class(if ytm { "side-nav" } else { "rail" });
    let mut rail = Vec::new();
    let mut nav_labels = Vec::new();
    for (page, icon, text) in [
        (Page::Home, "go-home-symbolic", tr("Home")),
        (Page::Liked, "", tr("Liked")),
        (Page::Library, "view-grid-symbolic", tr("Library")),
        (Page::History, "document-open-recent-symbolic", tr("History")),
        (Page::Settings, "emblem-system-symbolic", tr("Settings")),
    ] {
        let b = Button::new();
        if ytm {
            b.add_css_class("nav");
        }
        let col = if ytm { gtk::Box::new(Orientation::Horizontal, 18) } else { gtk::Box::new(Orientation::Vertical, 3) };
        let img: gtk::Widget = if page == Page::Liked {
            heart_glyph(20).upcast()
        } else {
            let i = gtk::Image::from_icon_name(icon);
            i.set_pixel_size(22);
            i.upcast()
        };
        let l = Label::new(Some(text));
        l.add_css_class(if ytm { "nav-label" } else { "rail-label" });
        if ytm {
            l.set_xalign(0.0);
            nav_labels.push(l.clone());
        }
        col.append(&img);
        col.append(&l);
        b.set_child(Some(&col));
        rail_box.append(&b);
        rail.push((page, b));
    }
    let nav_lists = gtk::Box::new(Orientation::Vertical, 0);
    if ytm {
        let line = gtk::Separator::new(Orientation::Horizontal);
        line.add_css_class("nav-line");
        rail_box.append(&line);
        let lists_scroll = gtk::ScrolledWindow::new();
        lists_scroll.set_hscrollbar_policy(gtk::PolicyType::Never);
        lists_scroll.set_child(Some(&nav_lists));
        lists_scroll.set_vexpand(true);
        rail_box.append(&lists_scroll);
        rail_box.set_size_request(240, -1);
        // The menu button folds it to its icons and back.
        let rail_box = rail_box.clone();
        menu_button.connect_clicked(move |_| {
            let open = !lists_scroll.is_visible();
            lists_scroll.set_visible(open);
            for l in &nav_labels {
                l.set_visible(open);
            }
            rail_box.set_size_request(if open { 240 } else { -1 }, -1);
        });
    }

    // Page area with a toast on top.
    let content = gtk::Box::new(Orientation::Vertical, 0);
    let scroll = gtk::ScrolledWindow::new();
    scroll.set_hscrollbar_policy(gtk::PolicyType::Never);
    scroll.set_child(Some(&content));
    scroll.set_hexpand(true);
    scroll.set_vexpand(true);
    scroll.add_css_class("page");
    let toast_text = label("", &[]);
    let toast_box = gtk::Box::new(Orientation::Horizontal, 0);
    toast_box.add_css_class("toast");
    toast_box.append(&toast_text);
    let toast_rev = gtk::Revealer::new();
    toast_rev.set_transition_type(gtk::RevealerTransitionType::SlideUp);
    toast_rev.set_child(Some(&toast_box));
    toast_rev.set_halign(Align::Center);
    toast_rev.set_valign(Align::End);
    let overlay = gtk::Overlay::new();
    overlay.add_overlay(&toast_rev);
    // RyM YTM: the pages, and the playing song's page over them.
    let main_stack = gtk::Stack::new();
    let np_art = picture(280, "np-art");
    let np_back = icon_button("go-down-symbolic", tr("Back"), &[]);

    // Lyrics on the right.
    let lyrics_box = gtk::Box::new(Orientation::Vertical, 4);
    let lyrics_scroll = gtk::ScrolledWindow::new();
    lyrics_scroll.set_hscrollbar_policy(gtk::PolicyType::Never);
    lyrics_scroll.set_child(Some(&lyrics_box));
    lyrics_scroll.set_vexpand(true);
    lyrics_scroll.set_size_request(440, -1);
    lyrics_scroll.add_css_class("lyrics");
    // Up next: the queue, reordered by holding a row for 2 s and dragging it.
    let queue_box = gtk::Box::new(Orientation::Vertical, 2);
    queue_box.set_margin_start(10);
    queue_box.set_margin_end(10);
    let queue_scroll = gtk::ScrolledWindow::new();
    queue_scroll.set_hscrollbar_policy(gtk::PolicyType::Never);
    queue_scroll.set_child(Some(&queue_box));
    queue_scroll.set_vexpand(true);
    let side = gtk::Stack::new();
    side.set_transition_type(gtk::StackTransitionType::Crossfade);
    side.set_hhomogeneous(false);
    side.set_vhomogeneous(false);
    // The lyrics page: one pill per source over the lines (LRCLIB | NetEase | KuGou | Genius | YouTube Music).
    let pills = gtk::Box::new(Orientation::Horizontal, 6);
    pills.set_margin_top(8);
    pills.set_margin_bottom(4);
    pills.set_margin_start(12);
    pills.set_margin_end(12);
    let pills_scroll = gtk::ScrolledWindow::new();
    pills_scroll.set_vscrollbar_policy(gtk::PolicyType::Never);
    pills_scroll.set_child(Some(&pills));
    let lyrics_page = gtk::Box::new(Orientation::Vertical, 0);
    lyrics_page.append(&pills_scroll);
    lyrics_page.append(&lyrics_scroll);
    if ytm {
        side.add_titled(&queue_scroll, Some("queue"), &tr("Up next").to_uppercase());
        side.add_titled(&lyrics_page, Some("lyrics"), &tr("Lyrics").to_uppercase());
    } else {
        side.add_titled(&lyrics_page, Some("lyrics"), tr("Lyrics"));
        side.add_titled(&queue_scroll, Some("queue"), tr("Up next"));
    }
    let switcher = gtk::StackSwitcher::new();
    switcher.set_stack(Some(&side));
    switcher.set_hexpand(true);
    let side_head = gtk::Box::new(Orientation::Horizontal, 6);
    side_head.set_margin_top(10);
    side_head.set_margin_start(10);
    side_head.set_margin_end(10);
    side_head.append(&switcher);
    let save_queue = icon_button("document-save-symbolic", tr("Save Up next as a playlist"), &["dim"]);
    save_queue.set_valign(Align::Center);
    side_head.append(&save_queue);
    let side_box = gtk::Box::new(Orientation::Vertical, 0);
    side_box.set_size_request(440, -1);
    side_box.append(&side_head);
    side_box.append(&side);
    lyrics_scroll.set_size_request(-1, -1);
    let middle = gtk::Box::new(Orientation::Horizontal, 0);
    middle.append(&rail_box);
    if ytm {
        content.add_css_class("page-glow");
    }
    let live = Rc::new(fx_view::Live::default());
    let art_stack = gtk::Stack::new();
    art_stack.set_transition_type(gtk::StackTransitionType::Crossfade);
    let aurora = fx_view::aurora(live.clone());
    let meters = fx_view::meters(live.clone());
    meters.set_margin_bottom(8);
    meters.set_visible(false);
    {
        // Liquid Aurora takes the cover's colors.
        let (live, aurora) = (live.clone(), aurora.clone());
        np_art.connect_paintable_notify(move |p| {
            if let Some(lights) = p.paintable().and_then(|p| p.downcast::<gdk::Texture>().ok()).and_then(|t| fx_view::cover_lights(&t)) {
                *live.lights.borrow_mut() = lights;
                aurora.queue_draw();
            }
        });
    }
    {
        // The cover as big as the room allows, always square (or the record in its place).
        np_art.set_halign(Align::Fill);
        np_art.set_valign(Align::Fill);
        let art_box = gtk::AspectFrame::new(0.5, 0.5, 1.0, false);
        art_stack.add_named(&np_art, Some("cover"));
        art_stack.add_named(&fx_view::vinyl(&np_art, live.clone()), Some("vinyl"));
        art_box.set_child(Some(&art_stack));
        side_box.prepend(&meters);
        art_box.set_hexpand(true);
        art_box.set_vexpand(true);
        art_box.set_margin_top(40);
        art_box.set_margin_bottom(40);
        art_box.set_margin_start(40);
        side_box.set_margin_top(14);
        side_box.set_margin_end(24);
        let np_view = gtk::Box::new(Orientation::Horizontal, 24);
        np_view.add_css_class("np-view");
        np_view.append(&art_box);
        np_view.append(&side_box);
        // Back to the page it came from (Esc too).
        let np_page = gtk::Overlay::new();
        // Liquid Aurora under the page.
        np_page.set_child(Some(&aurora));
        np_page.add_overlay(&np_view);
        np_page.set_measure_overlay(&np_view, true);
        aurora.set_visible(false);
        np_back.add_css_class("np-back");
        np_back.set_halign(Align::Start);
        np_back.set_valign(Align::Start);
        np_back.set_margin_top(14);
        np_back.set_margin_start(14);
        np_page.add_overlay(&np_back);
        main_stack.add_named(&scroll, Some("page"));
        main_stack.add_named(&np_page, Some("now"));
        main_stack.set_transition_duration(380);
        // Only the page on screen is measured (resizing measured the hidden one too).
        main_stack.set_hhomogeneous(false);
        main_stack.set_vhomogeneous(false);
        overlay.set_child(Some(&main_stack));
    }
    middle.append(&overlay);
    middle.set_vexpand(true);

    // Player bar: song on the left, controls in the middle, lyrics and volume on the right.
    let bar_cover = picture(if ytm { 44 } else { 52 }, "cover");
    let bar_title = label(tr("Nothing playing"), &["title"]);
    let bar_artist = label("", &["dim", "small"]);
    let names = gtk::Box::new(Orientation::Vertical, 2);
    names.set_valign(Align::Center);
    names.append(&bar_title);
    names.append(&bar_artist);
    names.set_hexpand(true);
    let bar_heart = heart_button(tr("Like"));
    let bar_share = icon_button("send-to-symbolic", tr("Share"), &["dim"]);
    bar_share.set_valign(Align::Center);
    bar_heart.set_valign(Align::Center);
    // RyM YTM: the playing song's menu beside it.
    let bar_more = icon_button("view-more-symbolic", tr("More"), &["dim"]);
    bar_more.set_valign(Align::Center);

    let prev = icon_button("media-skip-backward-symbolic", tr("Previous"), &[]);
    let play = Button::from_icon_name("media-playback-start-symbolic");
    play.add_css_class("icon");
    play.add_css_class("play");
    play.set_tooltip_text(Some(tr("Play / pause")));
    let next = icon_button("media-skip-forward-symbolic", tr("Next"), &[]);
    let pos = label("0:00", &["dim", "small", "clock"]);
    let len = label("0:00", &["dim", "small", "clock"]);
    let progress = Scale::with_range(Orientation::Horizontal, 0.0, 1.0, 0.5);
    progress.add_css_class("progress");
    progress.set_draw_value(false);
    progress.set_hexpand(true);

    // Opens the playing song's page and closes it again (RyM YTM: an arrow).
    let lyrics_toggle = if ytm { icon_button("pan-up-symbolic", tr("Now playing"), &[]) } else { icon_button("format-justify-left-symbolic", tr("Now playing"), &["dim"]) };
    let speed_button = gtk::MenuButton::new();
    speed_button.set_icon_name("media-seek-forward-symbolic");
    speed_button.set_tooltip_text(Some(tr("Speed and pitch")));
    speed_button.add_css_class("flat");
    let sleep_button = gtk::MenuButton::new();
    sleep_button.set_icon_name("alarm-symbolic");
    sleep_button.set_tooltip_text(Some(tr("Sleep timer")));
    sleep_button.add_css_class("flat");
    let overlay_toggle = icon_button("view-pin-symbolic", tr("Floating lyrics"), &["dim"]);
    let mini_toggle = icon_button("view-restore-symbolic", tr("Mini player"), &["dim"]);
    let vol_icon = gtk::Image::from_icon_name("audio-volume-high-symbolic");
    // As far as "Volume up to" says (above 100% the limiter holds it in).
    let volume = Scale::with_range(Orientation::Horizontal, 0.0, config.volume_max.clamp(1.0, 3.0) as f64, 0.01);
    volume.set_draw_value(false);
    // The last session: its volume now, its queue once the window is up.
    let session = rymplayer::session::load();
    let start_volume = session.as_ref().map_or(0.8, |s| s.volume);
    volume.set_value(start_volume as f64);
    volume.set_size_request(110, -1);
    let right = gtk::Box::new(Orientation::Horizontal, 8);
    right.set_size_request(320, -1);
    right.set_halign(Align::End);
    right.set_valign(Align::Center);

    let bar = gtk::Box::new(Orientation::Horizontal, 16);
    let bottom: gtk::Box;
    if ytm {
        // The progress line across the top; under it the controls and the time, the song in the
        // middle, the rest on the right.
        progress.add_css_class("ytm-progress");
        let controls = gtk::Box::new(Orientation::Horizontal, 6);
        controls.set_valign(Align::Center);
        controls.set_size_request(320, -1);
        controls.append(&prev);
        controls.append(&play);
        controls.append(&next);
        let time = gtk::Box::new(Orientation::Horizontal, 0);
        time.set_margin_start(10);
        time.set_valign(Align::Center);
        time.append(&pos);
        time.append(&label(" / ", &["dim", "small"]));
        time.append(&len);
        controls.append(&time);
        // Previous, play, next and the time read left to right in Arabic too.
        controls.set_direction(gtk::TextDirection::Ltr);
        let song = gtk::Box::new(Orientation::Horizontal, 12);
        song.set_hexpand(true);
        song.set_halign(Align::Center);
        song.append(&bar_cover);
        song.append(&names);
        song.append(&bar_heart);
        song.append(&bar_more);
        right.append(&volume);
        right.append(&vol_icon);
        right.append(&speed_button);
        right.append(&sleep_button);
        right.append(&overlay_toggle);
        right.append(&mini_toggle);
        right.append(&lyrics_toggle);
        bar.set_margin_start(16);
        bar.set_margin_end(16);
        bar.append(&controls);
        bar.append(&song);
        bar.append(&right);
        bottom = gtk::Box::new(Orientation::Vertical, 0);
        bottom.add_css_class("bar");
        bottom.append(&progress);
        bottom.append(&bar);
    } else {
        let left = gtk::Box::new(Orientation::Horizontal, 12);
        left.set_size_request(320, -1);
        left.append(&bar_cover);
        left.append(&names);
        left.append(&bar_heart);
        left.append(&bar_share);
        let controls = gtk::Box::new(Orientation::Horizontal, 10);
        controls.set_halign(Align::Center);
        controls.append(&prev);
        controls.append(&play);
        controls.append(&next);
        let line = gtk::Box::new(Orientation::Horizontal, 8);
        line.append(&pos);
        line.append(&progress);
        line.append(&len);
        // Previous, play, next and the time run left to right in Arabic too.
        controls.set_direction(gtk::TextDirection::Ltr);
        line.set_direction(gtk::TextDirection::Ltr);
        let center = gtk::Box::new(Orientation::Vertical, 2);
        center.set_hexpand(true);
        center.append(&controls);
        center.append(&line);
        right.append(&speed_button);
        right.append(&sleep_button);
        right.append(&overlay_toggle);
        right.append(&mini_toggle);
        right.append(&lyrics_toggle);
        right.append(&vol_icon);
        right.append(&volume);
        bar.add_css_class("bar");
        bar.append(&left);
        bar.append(&center);
        bar.append(&right);
        bottom = bar;
    }

    progress.set_direction(gtk::TextDirection::Ltr);
    volume.set_direction(gtk::TextDirection::Ltr);
    let root = gtk::Box::new(Orientation::Vertical, 0);
    root.append(&middle);
    root.append(&bottom);
    window.set_child(Some(&root));

    let audio = match Audio::new() {
        Ok(a) => Some(a),
        Err(e) => {
            log(&format!("no audio device: {e}"));
            None
        }
    };
    if let Some(a) = &audio {
        a.set_volume(start_volume);
        a.set_speed(config.speed);
    }
    rymplayer::fx::set(config.fx());
    let (tx, rx) = mpsc::channel();
    // A few threads are plenty for its background work (one per processor core made ~100 threads).
    let runtime = tokio::runtime::Builder::new_multi_thread().worker_threads(4).max_blocking_threads(8).enable_all().build().expect("async runtime");
    let ui: Shared = Rc::new(RefCell::new(Ui {
        runtime,
        tx,
        rx,
        api: None,
        config,
        w: Widgets {
            window: window.clone(),
            provider,
            lyrics_provider,
            rail,
            stack: main_stack.clone(),
            np_art: np_art.clone(),
            live: live.clone(),
            art_stack: art_stack.clone(),
            aurora: aurora.clone(),
            meters: meters.clone(),
            ytm,
            nav_lists: nav_lists.clone(),
            content,
            scroll,
            toast: toast_rev,
            toast_text,
            account: account.clone(),
            sign_in: sign_in.clone(),
            search: search.clone(),
            suggest: suggest.clone(),
            suggest_box: suggest_box.clone(),
            lyrics_box,
            lyrics_scroll,
            side,
            queue_box,
            pills: pills.clone(),
            bar_cover,
            bar_title,
            bar_artist,
            bar_heart: bar_heart.clone(),
            play: play.clone(),
            volume: volume.clone(),
            progress: progress.clone(),
            pos,
            len,
        },
        side_closed: false,
        sleep: None,
        crossfade_next: false,
        gapless_next: false,
        crossfade_for: 0,
        listened_at: Instant::now(),
        stats_written: Instant::now(),
        discord_sent: None,
        overlay: None,
        songs_since_cleanup: 0,
        volume: start_volume,
        resume_at: None,
        session_key: None,
        account: None,
        page: Page::Home,
        page_id: 0,
        home: Vec::new(),
        home_loading: false,
        tracks: Vec::new(),
        tracks_loading: false,
        playlists: Vec::new(),
        liked: Likes::default(),
        liked_tracks: Vec::new(),
        likes_synced: Instant::now(),
        likes_reading: Default::default(),
        q: Default::default(),
        played: HashSet::new(),
        ended_for: 0,
        alt_lyrics: None,
        wanted_source: None,
        sources_for: None,
        home_more: None,
        list_more: None,
        loading_more: false,
        more_box: None,
        more_spinner: None,
        armed: None,
        held: false,
        request_id: 0,
        romaji: (String::new(), Vec::new()),
        non_music: Default::default(),
        scrobbler: Default::default(),
        peers: Default::default(),
        streak: Default::default(),
        device_eq: Default::default(),
        output_watch: Default::default(),
        ai_order_due: false,
        ai_ordered: HashSet::new(),
        hub_sent: String::new(),
        lastfm_token: None,
        link: Default::default(),
        last_phone: None,
        focus: Default::default(),
        loading: false,
        radio_pending: false,
        bass_peak: 0.05,
        extras_key: None,
        reset_checked: None,
        word_fill: None,
        saving: false,
        saving_at: None,
        user_pick: false,
        pending_link: None,
        audio,
        vlc: None,
        lyrics: None,
        lyric_line: None,
        covers: HashMap::new(),
        cover_order: Default::default(),
        waiting: HashMap::new(),
        requested: HashSet::new(),
        hearts: Vec::new(),
        rows: Vec::new(),
        toast_id: 0,
        from_search: false,
        batch: None,
        batch_label: None,
        batch_bar: None,
        last_prev: Instant::now() - Duration::from_secs(60),
        store: None,
        shown_playing: None,
        shown_len: 0.0,
        shown_pos: None,
        shown_slider: -1.0,
        play_asked: Instant::now(),
        suggest_for: None,
        suggest_wait: None,
        queue_dirty: false,
        media: None,
        media_sent: None,
        mini: None,
        mini_for: None,
    }));
    if ui.borrow().audio.is_none() {
        toast(&ui, tr("No audio device found"));
    }
    from_link.set_visible(has_video(&ui));
    FROM_LINK.with(|f| *f.borrow_mut() = Some(from_link.downgrade()));
    search_in.set_visible(has_plugin(&ui, rymplayer::plugins::SOUNDCLOUD));
    SEARCH_IN.with(|f| *f.borrow_mut() = Some(search_in.downgrade()));

    // ---- signals
    for (page, b) in ui.borrow().w.rail.iter() {
        let ui = ui.clone();
        let page = page.clone();
        b.connect_clicked(move |_| go(&ui, page.clone()));
    }
    {
        let ui = ui.clone();
        search.connect_activate(move |e| {
            let q = e.text().trim().to_string();
            let pop = ui.borrow().w.suggest.clone();
            pop.popdown();
            if !q.is_empty() {
                search_songs(&ui, q);
            }
        });
    }
    {
        // Typing: suggestions once it pauses for a moment.
        let ui = ui.clone();
        search.connect_changed(move |e| {
            if e.has_focus() || e.first_child().is_some_and(|c| c.has_focus()) {
                ask_suggestions(&ui, 200);
            }
        });
    }
    {
        // Into the box: the history (or suggestions for what's there); out of it: the list goes
        // (a moment later, so a click on it still counts).
        let focus = gtk::EventControllerFocus::new();
        let ui2 = ui.clone();
        focus.connect_enter(move |_| ask_suggestions(&ui2, 0));
        let ui2 = ui.clone();
        focus.connect_leave(move |_| {
            let ui = ui2.clone();
            glib::timeout_add_local_once(Duration::from_millis(250), move || {
                let pop = ui.borrow().w.suggest.clone();
                pop.popdown();
            });
        });
        search.add_controller(focus);
        let keys = gtk::EventControllerKey::new();
        let ui2 = ui.clone();
        keys.connect_key_pressed(move |_, key, _, _| {
            let pop = ui2.borrow().w.suggest.clone();
            if key == gdk::Key::Escape && pop.is_visible() {
                pop.popdown();
                return glib::Propagation::Stop;
            }
            glib::Propagation::Proceed
        });
        search.add_controller(keys);
    }
    {
        let ui = ui.clone();
        refresh.connect_clicked(move |_| refresh_home(&ui));
    }
    {
        let ui = ui.clone();
        from_link.connect_clicked(move |_| link_dialog(&ui));
    }
    {
        let ui = ui.clone();
        sign_in.connect_clicked(move |_| sign_in_or_out(&ui));
    }
    {
        // Updates: at start when it's been 12 hours, then checked hourly whether it's time again.
        let ui2 = ui.clone();
        glib::timeout_add_seconds_local(3600, move || {
            auto_update_check(&ui2);
            glib::ControlFlow::Continue
        });
        auto_update_check(&ui);
        // The store's list, for plugin updates.
        post(&ui, async { Ev::Store(rymplayer::plugins::store().await) });
    }
    {
        // F5 refreshes, Ctrl+F goes to the search box, space pauses (outside the search box).
        let ui = ui.clone();
        let search = search.clone();
        let keys = gtk::EventControllerKey::new();
        keys.connect_key_pressed(move |_, key, _, mods| {
            if key == gdk::Key::F5 {
                refresh_home(&ui);
                return glib::Propagation::Stop;
            }
            // Esc leaves the song's page.
            if key == gdk::Key::Escape {
                let mut s = ui.borrow_mut();
                if side_shown(&s.w) {
                    s.side_closed = true;
                    show_side(&s.w, false);
                    return glib::Propagation::Stop;
                }
            }
            if key == gdk::Key::f && mods.contains(gdk::ModifierType::CONTROL_MASK) {
                search.grab_focus();
                return glib::Propagation::Stop;
            }
            // The arrow keys skip "Arrow keys skip" seconds (not while typing in a box).
            let typing = search.root().and_then(|r| r.focus()).is_some_and(|w| w.is::<gtk::Text>() || w.is::<gtk::TextView>());
            if (key == gdk::Key::Left || key == gdk::Key::Right) && !typing {
                let s = ui.borrow();
                if let Some(a) = &s.audio {
                    let step = s.config.seek_step as f32 * if key == gdk::Key::Right { 1.0 } else { -1.0 };
                    a.seek((a.position() + step).clamp(0.0, a.duration().unwrap_or(f32::MAX)));
                    return glib::Propagation::Stop;
                }
            }
            glib::Propagation::Proceed
        });
        window.add_controller(keys);
    }
    fill_pills(&ui);
    ytdlp_upkeep(&ui);
    {
        // RyM Link: the phones on this Wi-Fi say what they play.
        let tx = ui.borrow().tx.clone();
        rymplayer::link::listen(move |note, ip| {
            let _ = tx.send(Ev::Peer(note, ip));
        });
    }
    {
        // RyM Link the other way: the phones hear what plays here, take it, or control it.
        let s = ui.borrow();
        if let Ok(mut p) = s.link.lock() {
            p.enabled = s.config.link_announce;
        }
        let device = std::env::var("HOSTNAME").ok().or_else(|| std::fs::read_to_string("/etc/hostname").ok()).map(|h| h.trim().to_string()).filter(|h| !h.is_empty()).unwrap_or_else(|| "PC".into());
        let (pause_tx, control_tx) = (s.tx.clone(), s.tx.clone());
        rymplayer::link::announce(
            device,
            s.link.clone(),
            move || {
                let _ = pause_tx.send(Ev::LinkPause);
            },
            move |what, value| {
                let _ = control_tx.send(Ev::Remote(what, value));
            },
        );
    }
    speed_button.set_popover(Some(&speed_popover(&ui)));
    sleep_button.set_popover(Some(&sleep_popover(&ui)));
    {
        let ui2 = ui.clone();
        overlay_toggle.connect_clicked(move |b| {
            let on = {
                let mut s = ui2.borrow_mut();
                s.config.lyrics_overlay = !s.config.lyrics_overlay;
                s.config.save();
                s.config.lyrics_overlay
            };
            if on { b.remove_css_class("dim") } else { b.add_css_class("dim") }
            show_overlay(&ui2, on);
        });
        if ui.borrow().config.lyrics_overlay {
            overlay_toggle.remove_css_class("dim");
            let ui3 = ui.clone();
            glib::idle_add_local_once(move || show_overlay(&ui3, true));
        }
    }
    {
        // Near the bottom of a page that goes on, its next part loads.
        let ui2 = ui.clone();
        ui.borrow().w.scroll.vadjustment().connect_value_changed(move |a| {
            if a.value() + a.page_size() >= a.upper() - 700.0 {
                let ui = ui2.clone();
                glib::idle_add_local_once(move || load_more(&ui));
            }
        });
    }
    {
        // The bar's cover opens the lyrics (it never skips the song); RyM YTM: the song's page.
        let ui2 = ui.clone();
        let click = gtk::GestureClick::new();
        click.connect_released(move |_, _, _, _| {
            let mut s = ui2.borrow_mut();
            s.side_closed = false;
            show_side(&s.w, true);
        });
        let s = ui.borrow();
        s.w.bar_cover.add_controller(click);
        s.w.bar_cover.set_cursor_from_name(Some("pointer"));
        s.w.bar_cover.set_tooltip_text(Some(tr("Lyrics")));
    }
    {
        let ui2 = ui.clone();
        let click = gtk::GestureClick::new();
        click.connect_released(move |_, _, _, _| {
            if let Some(t) = now_playing(&ui2) {
                go_artist(&ui2, &t);
            }
        });
        let s = ui.borrow();
        s.w.bar_artist.add_controller(click);
        s.w.bar_artist.set_cursor_from_name(Some("pointer"));
    }
    {
        let ui = ui.clone();
        bar_share.connect_clicked(move |_| {
            if let Some(t) = now_playing(&ui) {
                share(&ui, &t);
            }
        });
    }
    {
        let ui = ui.clone();
        save_queue.connect_clicked(move |_| save_queue_dialog(&ui));
    }
    {
        let ui = ui.clone();
        mini_toggle.connect_clicked(move |_| {
            let open = ui.borrow().mini.is_some();
            show_mini(&ui, !open);
        });
    }
    {
        let ui = ui.clone();
        bar_more.connect_clicked(move |b| {
            if let Some(t) = now_playing(&ui) {
                song_menu(&ui, b.upcast_ref(), b.width() as f64 / 2.0, b.height() as f64 / 2.0, &t);
            }
        });
    }
    {
        let ui = ui.clone();
        bar_heart.connect_clicked(move |_| {
            if let Some(t) = now_playing(&ui) {
                toggle_like(&ui, &t);
            }
        });
    }
    {
        let ui = ui.clone();
        play.connect_clicked(move |_| toggle_playback(&ui));
    }
    {
        let ui = ui.clone();
        prev.connect_clicked(move |_| previous(&ui));
    }
    {
        let ui = ui.clone();
        next.connect_clicked(move |_| skip(&ui));
    }
    {
        // Only the user's own drags and clicks seek (the ticker sets the value too).
        let ui = ui.clone();
        progress.connect_change_value(move |_, _, v| {
            if let Some(a) = &ui.borrow().audio {
                a.seek(v.max(0.0) as f32);
            }
            glib::Propagation::Proceed
        });
    }
    {
        let ui = ui.clone();
        volume.connect_value_changed(move |s| {
            if let Ok(mut st) = ui.try_borrow_mut() {
                st.volume = s.value() as f32;
                if let Some(a) = &st.audio {
                    a.set_volume(st.volume);
                }
                // This song's own volume, for next time.
                if let Some(t) = st.q.now() {
                    rymplayer::song_volume::set(&t.video_id, st.volume);
                }
            }
        });
    }
    {
        let ui2 = ui.clone();
        lyrics_toggle.connect_clicked(move |_| {
            let mut st = ui2.borrow_mut();
            let open = !side_shown(&st.w);
            // Closed by hand: it stays closed when the next song starts.
            st.side_closed = !open;
            show_side(&st.w, open);
        });
        // The button is lit while the panel shows, however it opened (RyM YTM: its arrow turns).
        let b = lyrics_toggle.clone();
        let ytm = ui.borrow().w.ytm;
        {
            let ui2 = ui.clone();
            // The page switches inside calls that hold the app's state (playing a song, going to
            // a page): reading it here would stop the app. Looked at a moment later instead.
            let built = move || {
                let ui = ui2.clone();
                glib::idle_add_local_once(move || {
                    let dirty = ui.borrow().queue_dirty;
                    if dirty {
                        render_queue(&ui);
                    }
                });
            };
            let again = built.clone();
            ui.borrow().w.stack.connect_visible_child_name_notify(move |_| built());
            ui.borrow().w.side.connect_visible_child_name_notify(move |_| again());
        }
        ui.borrow().w.stack.connect_visible_child_name_notify(move |s| {
            let open = s.visible_child_name().as_deref() == Some("now");
            if ytm {
                b.set_icon_name(if open { "pan-down-symbolic" } else { "pan-up-symbolic" });
            } else if open {
                b.remove_css_class("dim");
            } else {
                b.add_css_class("dim");
            }
        });
    }
    {
        let ui = ui.clone();
        np_back.connect_clicked(move |_| {
            let mut s = ui.borrow_mut();
            s.side_closed = true;
            show_side(&s.w, false);
        });
    }

    let poll = ui.clone();
    glib::timeout_add_local(Duration::from_millis(80), move || {
        let started = Instant::now();
        poll_events(&poll);
        let took = started.elapsed();
        if took > Duration::from_millis(40) {
            log(&format!("slow turn: {} ms (page {})", took.as_millis(), page_name(&poll.borrow().page)));
        }
        glib::ControlFlow::Continue
    });
    {
        // Which renderer GTK picked (GL on the graphics card, or cairo on the processor).
        let window = window.clone();
        glib::timeout_add_local_once(Duration::from_secs(2), move || {
            let renderer = window.native().and_then(|n| n.renderer()).map(|r| r.type_().name().to_string()).unwrap_or_default();
            log(&format!("started: renderer {renderer}, GSK_RENDERER={:?}", std::env::var("GSK_RENDERER").ok()));
        });
    }

    // Start: the last home feed at once, then sign in and fetch a fresh one.
    match rymplayer::secret::read_cookie_io().ok().filter(|c| !c.trim().is_empty()) {
        Some(cookie) => {
            ui.borrow_mut().home = page_cache::load_home();
            post(&ui, async move { Ev::Auth(AuthMode::Saved, Api::with_cookie(cookie).await) });
        }
        None => post(&ui, async { Ev::Auth(AuthMode::Guest, Api::guest().await) }),
    }
    ui.borrow_mut().home_loading = true;
    if let Some(saved) = session {
        restore_session(&ui, &saved);
    }
    {
        // Over the memory limit: cleaned up at once (checked every 30 seconds).
        let ui = ui.clone();
        glib::timeout_add_seconds_local(30, move || {
            if rymplayer::memory::working_set_mb().is_some_and(|mb| mb > rymplayer::memory::LIMIT_MB) {
                clean_up_memory(&ui, "over the limit");
            }
            glib::ControlFlow::Continue
        });
    }
    {
        // What plays and where, kept every 3 seconds (a crash loses at most that much).
        let ui = ui.clone();
        glib::timeout_add_seconds_local(3, move || {
            save_session(&ui);
            glib::ControlFlow::Continue
        });
    }
    {
        let ui = ui.clone();
        window.connect_close_request(move |_| {
            rymplayer::stats::flush();
            let (overlay, mini) = {
                let mut s = ui.borrow_mut();
                (s.overlay.take(), s.mini.take())
            };
            if let Some((w, ..)) = overlay {
                w.destroy();
            }
            if let Some((w, ..)) = mini {
                w.destroy();
            }
            save_session(&ui);
            glib::Propagation::Proceed
        });
    }
    log(&format!("start: window built after {} ms", since_start()));
    render(&ui);
    watch_frames(&ui);
    {
        let ui2 = ui.clone();
        window.connect_map(move |_| {
            let ui = ui2.clone();
            glib::idle_add_local_once(move || start_media_controls(&ui));
        });
    }
    #[cfg(windows)]
    redraw_after_display_changes(&ui.borrow().w.window);
    window.present();
    offer_crash_report(&ui);
    {
        let tx = ui.borrow().tx.clone();
        rymplayer::link::take_handed_links(move |link| {
            let _ = tx.send(Ev::Incoming(link));
        });
    }
    if let Some(link) = INCOMING.get().cloned() {
        open_incoming(&ui, link);
    }
}

/// Frames that took long to lay out or draw, with the window's size and what was on screen, go
/// to rym-gtk.log (for finding what makes resizing stutter).
pub(super) fn watch_frames(ui: &Shared) {
    fn count(w: &gtk::Widget) -> usize {
        let mut n = 1;
        let mut child = w.first_child();
        while let Some(c) = child {
            n += count(&c);
            child = c.next_sibling();
        }
        n
    }
    let window = ui.borrow().w.window.clone();
    let ui = Rc::downgrade(ui);
    window.connect_map(move |w| {
        log(&format!("start: window shown after {} ms", since_start()));
        let Some(clock) = w.frame_clock() else { return };
        let first = Rc::new(Cell::new(true));
        let started = Rc::new(Cell::new(None::<Instant>));
        let laid_out = Rc::new(Cell::new(None::<Instant>));
        {
            let started = started.clone();
            clock.connect_before_paint(move |_| started.set(Some(Instant::now())));
        }
        {
            // After GTK's own layout handler: the window has been laid out.
            let laid_out = laid_out.clone();
            clock.connect_layout(move |_| laid_out.set(Some(Instant::now())));
        }
        let (ui, window) = (ui.clone(), w.clone());
        clock.connect_after_paint(move |_| {
            if first.replace(false) {
                log(&format!("start: first frame drawn after {} ms", since_start()));
            }
            let Some(start) = started.take() else { return };
            let total = start.elapsed();
            let layout = laid_out.take().map_or(Duration::ZERO, |t| t.duration_since(start));
            if total < Duration::from_millis(120) {
                return;
            }
            let Some(ui) = ui.upgrade() else { return };
            let Ok(s) = ui.try_borrow() else { return };
            log(&format!(
                "slow frame: {} ms ({} ms layout), window {}x{}, page {}, song page {}, {} widgets in the page, {} in the lyrics, {} in Up next",
                total.as_millis(),
                layout.as_millis(),
                window.width(),
                window.height(),
                page_name(&s.page),
                if side_shown(&s.w) { "open" } else { "shut" },
                count(s.w.content.upcast_ref()),
                count(s.w.lyrics_box.upcast_ref()),
                count(s.w.queue_box.upcast_ref()),
            ));
        });
    });
}

/// The last run crashed: the report is offered (it shows what would be sent); "Open report"
/// opens a GitHub issue filled in with it, and you send it yourself.
pub(super) fn offer_crash_report(ui: &Shared) {
    let Some(report) = rymplayer::crash::pending() else { return };
    let dialog = gtk::AlertDialog::builder()
        .modal(true)
        .message(tr("RyM closed unexpectedly last time"))
        .detail(format!("{}\n\n{report}", tr("OK opens a GitHub issue with this report filled in, and you send it yourself. Nothing is sent otherwise.")))
        .buttons([tr("Not now"), tr("Open report")])
        .cancel_button(0)
        .default_button(1)
        .build();
    let window = ui.borrow().w.window.clone();
    dialog.choose(Some(&window), None::<&gtk::gio::Cancellable>, move |answer| {
        rymplayer::crash::dismiss();
        if answer.is_ok_and(|i| i == 1) {
            let _ = rymplayer::updates::open_link(&rymplayer::crash::issue_url(&report));
        }
    });
}

/// Windows: when the screen's resolution changes (a game running in another resolution, say),
/// the window can lose the surface it draws on through the graphics card and show black from
/// then on. Display changes are noted, and when the window is used again its surface is made anew.
#[cfg(windows)]
pub(super) fn redraw_after_display_changes(window: &ApplicationWindow) {
    let Some(display) = gdk::Display::default() else { return };
    let changed = Rc::new(Cell::new(false));
    fn watch(m: &gdk::Monitor, changed: &Rc<Cell<bool>>) {
        let c = changed.clone();
        m.connect_geometry_notify(move |m| {
            let g = m.geometry();
            log(&format!("display changed: {}x{}", g.width(), g.height()));
            c.set(true);
        });
        let c = changed.clone();
        m.connect_scale_factor_notify(move |_| c.set(true));
    }
    let monitors = display.monitors();
    for i in 0..monitors.n_items() {
        if let Some(m) = monitors.item(i).and_downcast::<gdk::Monitor>() {
            watch(&m, &changed);
        }
    }
    {
        let changed = changed.clone();
        monitors.connect_items_changed(move |list, at, _, added| {
            log("display changed: screens added or removed");
            changed.set(true);
            for i in at..at + added {
                if let Some(m) = list.item(i).and_downcast::<gdk::Monitor>() {
                    watch(&m, &changed);
                }
            }
        });
    }
    // Not while a game holds the screen: only once the window is in use again.
    window.connect_is_active_notify(move |w| {
        if w.is_active() && changed.replace(false) {
            let w = w.clone();
            glib::idle_add_local_once(move || remake_surface(&w));
        }
    });
}

/// Throws the window's drawing surface away and makes a new one (same size, same state).
#[cfg(windows)]
pub(super) fn remake_surface(w: &ApplicationWindow) {
    log("display changed: making the window's drawing surface anew");
    let (width, height, maximized) = (w.width(), w.height(), w.is_maximized());
    w.set_visible(false);
    WidgetExt::unrealize(w);
    w.set_default_size(width, height);
    if maximized {
        w.maximize();
    }
    w.present();
}

/// The last session's queue, with its song in the bar, paused where it was left: play goes on from there.
pub(super) fn restore_session(ui: &Shared, saved: &rymplayer::session::Session) {
    let mut wants = Wants::new();
    {
        let mut s = ui.borrow_mut();
        s.q = saved.queue();
        let Some(t) = s.q.now().cloned() else { return };
        s.resume_at = Some((t.video_id.clone(), saved.position));
        s.w.bar_title.set_text(&t.title);
        s.w.bar_artist.set_text(&t.artist);
        s.w.pos.set_text(&fmt_time(saved.position));
        s.w.len.set_text(if t.duration.is_empty() { "0:00" } else { &t.duration });
        show_cover(&s, &t, &mut wants);
    }
    want_covers(ui, wants);
    render_queue(ui);
}

/// Lets go of covers no page is waiting for (the ones on screen keep their own copy) and gives
/// the freed memory back to Windows.
pub(super) fn clean_up_memory(ui: &Shared, why: &str) {
    let before = rymplayer::memory::working_set_mb();
    {
        let Ok(mut s) = ui.try_borrow_mut() else { return };
        s.songs_since_cleanup = 0;
        let waiting: HashSet<String> = s.waiting.keys().cloned().collect();
        s.covers.retain(|url, _| waiting.contains(url));
        s.cover_order.retain(|url| waiting.contains(url));
        s.requested.retain(|url| waiting.contains(url));
    }
    rymplayer::memory::trim();
    log(&format!("memory cleaned up ({why}): {:?} MB -> {:?} MB", before, rymplayer::memory::working_set_mb()));
}

/// Writes what plays, where in it, and the volume to the session file, when any of it changed.
pub(super) fn save_session(ui: &Shared) {
    let Ok(mut s) = ui.try_borrow_mut() else { return };
    let now = s.q.now().map(|t| t.video_id.clone()).unwrap_or_default();
    let position = match (&s.resume_at, &s.audio) {
        (Some((id, at)), _) if *id == now => *at,
        (_, Some(a)) if a.is_loaded() => a.position(),
        _ => 0.0,
    };
    let key = (now, position as u32, (s.volume * 100.0) as u32, s.q.songs.len());
    if s.session_key.as_ref() == Some(&key) {
        return;
    }
    rymplayer::session::save(&rymplayer::session::Session::new(&s.q, position, s.volume));
    s.session_key = Some(key);
}
