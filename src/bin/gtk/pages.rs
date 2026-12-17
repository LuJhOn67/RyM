//! Pages.

use super::*;

pub(super) fn page_name(p: &Page) -> &'static str {
    match p {
        Page::Home => "home",
        Page::Liked => "liked",
        Page::Library => "library",
        Page::History => "history",
        Page::Settings => "settings",
        Page::Plugins => "plugins",
        Page::Recap => "recap",
        Page::Songs(_) => "songs",
    }
}

pub(super) fn render(ui: &Shared) {
    let started = Instant::now();
    render_page(ui);
    let took = started.elapsed();
    if took > Duration::from_millis(30) {
        log(&format!("render {}: {} ms", page_name(&ui.borrow().page), took.as_millis()));
    }
}

pub(super) fn render_page(ui: &Shared) {
    let mut wants = Wants::new();
    {
        let mut s = ui.borrow_mut();
        s.hearts.clear();
        s.rows.clear();
    }
    let page = {
        let s = ui.borrow();
        for (p, b) in &s.w.rail {
            if *p == s.page {
                b.add_css_class("active");
            } else {
                b.remove_css_class("active");
            }
        }
        clear(&s.w.content);
        s.w.scroll.vadjustment().set_value(0.0);
        drop(s);
        let mut s = ui.borrow_mut();
        s.more_box = None;
        s.more_spinner = None;
        s.page.clone()
    };
    let body: gtk::Widget = match &page {
        Page::Home => home_page(ui, &mut wants),
        Page::Liked => list_page(ui, tr("Liked Music"), true, &mut wants),
        Page::History => list_page(ui, tr("History"), false, &mut wants),
        Page::Songs(title) => list_page(ui, title, false, &mut wants),
        Page::Library => library_page(ui, &mut wants),
        Page::Settings => settings_page(ui),
        Page::Plugins => plugins_page(ui),
        Page::Recap => recap_page(ui, &mut wants),
    };
    ui.borrow().w.content.append(&body);
    want_covers(ui, wants);
    refresh_hearts(ui);
    update_batch(ui);
}

pub(super) fn page_box() -> gtk::Box {
    let b = gtk::Box::new(Orientation::Vertical, 14);
    b.set_margin_top(22);
    b.set_margin_bottom(22);
    b.set_margin_start(26);
    b.set_margin_end(26);
    b
}

pub(super) fn note(text: &str) -> gtk::Widget {
    let l = Label::new(Some(text));
    l.add_css_class("dim");
    l.set_margin_top(60);
    l.upcast()
}

pub(super) fn home_page(ui: &Shared, wants: &mut Wants) -> gtk::Widget {
    let page = page_box();
    let (home, loading) = {
        let s = ui.borrow();
        (s.home.clone(), s.home_loading)
    };
    let top = gtk::Box::new(Orientation::Horizontal, 8);
    let h = label(tr("Home"), &["heading"]);
    h.set_hexpand(true);
    top.append(&h);
    let refresh = Button::with_label(if loading { tr("Refreshing…") } else { tr("Refresh") });
    refresh.add_css_class("ghost");
    refresh.set_sensitive(!loading);
    refresh.set_tooltip_text(Some(tr("New songs on top (F5)")));
    {
        let ui = ui.clone();
        refresh.connect_clicked(move |_| refresh_home(&ui));
    }
    top.append(&refresh);
    page.append(&top);
    if home.is_empty() {
        page.append(&note(if loading { tr("Loading your feed…") } else { tr("Nothing here yet") }));
        return page.upcast();
    }
    // "Recently played" as a row, then the shelves ("For you" first), each a grid of cards.
    let ytm = ui.borrow().w.ytm;
    for (name, items) in shelves(home) {
        page.append(&label(shelf_name(&name), &["shelf"]));
        if ytm {
            page.append(&big_row(ui, &items, wants));
            continue;
        }
        if name == feed::RECENTLY_PLAYED {
            page.append(&recent_row(ui, &items, wants));
            continue;
        }
        let grid = home_grid();
        for t in items {
            grid.insert(&home_card(ui, &t, wants), -1);
        }
        page.append(&grid);
    }
    more_tail(ui, &page, None);
    page.upcast()
}

/// Items grouped by their shelf, in order.
pub(super) fn shelves(items: Vec<Track>) -> Vec<(String, Vec<Track>)> {
    let mut out: Vec<(String, Vec<Track>)> = Vec::new();
    for t in items {
        match out.iter_mut().find(|(name, _)| *name == t.album) {
            Some((_, items)) => items.push(t),
            None => out.push((t.album.clone(), vec![t])),
        }
    }
    out
}

/// The feed's own shelves in the app's language; YouTube's as they come.
pub(super) fn shelf_name(name: &str) -> &str {
    match name {
        feed::RECENTLY_PLAYED => tr("Recently played"),
        feed::FOR_YOU => tr("For you"),
        feed::MORE_FOR_YOU => tr("More for you"),
        // A second kind's own shelf ("Husseini for you"...).
        other => rymplayer::ram_points::SHELVES.iter().find(|s| **s == other).map_or(other, |s| tr(s)),
    }
}

pub(super) fn home_grid() -> gtk::FlowBox {
    let grid = gtk::FlowBox::new();
    grid.set_selection_mode(gtk::SelectionMode::None);
    grid.set_homogeneous(true);
    grid.set_min_children_per_line(2);
    grid.set_max_children_per_line(5);
    grid.set_column_spacing(6);
    grid.set_row_spacing(6);
    grid
}

/// "Recently played": one row of covers that scrolls sideways; a click plays the song again.
pub(super) fn recent_row(ui: &Shared, items: &[Track], wants: &mut Wants) -> gtk::Widget {
    let row = gtk::Box::new(Orientation::Horizontal, 4);
    for t in items {
        let b = Button::new();
        b.add_css_class("recent");
        let col = gtk::Box::new(Orientation::Vertical, 4);
        col.append(&cover(&ui.borrow(), t.thumb.as_ref(), CARD_PX, 116, "cover", wants));
        let title = label(&t.title, &["title", "small"]);
        title.set_max_width_chars(14);
        col.append(&title);
        let artist = label(&t.artist, &["dim", "small"]);
        artist.set_max_width_chars(14);
        col.append(&artist);
        b.set_child(Some(&col));
        let (ui2, track) = (ui.clone(), t.clone());
        b.connect_clicked(move |_| play_with_radio(&ui2, track.clone()));
        song_menu_on(ui, &b, t.clone());
        row.append(&b);
    }
    let scroll = gtk::ScrolledWindow::new();
    scroll.set_vscrollbar_policy(gtk::PolicyType::Never);
    scroll.set_child(Some(&row));
    scroll.set_min_content_height(196);
    scroll.upcast()
}

/// RyM YTM: a shelf as one row of big covers that scrolls sideways; songs play (with radio
/// after), the rest open.
pub(super) fn big_row(ui: &Shared, items: &[Track], wants: &mut Wants) -> gtk::Widget {
    let row = gtk::Box::new(Orientation::Horizontal, 18);
    for t in items {
        let b = Button::new();
        b.add_css_class("big-card");
        let col = gtk::Box::new(Orientation::Vertical, 6);
        col.append(&cover(&ui.borrow(), t.thumb.as_ref(), BIG_PX / 2, 190, "cover", wants));
        let title = label(&t.title, &["title"]);
        title.set_max_width_chars(20);
        col.append(&title);
        let kind = match &t.link {
            Some(Link::Playlist(_)) => tr("Playlist"),
            Some(Link::Album(_)) => tr("Album"),
            Some(Link::Mix(_)) => tr("Mix"),
            None => tr("Song"),
        };
        let sub = label(&format!("{kind} · {}", t.artist), &["dim", "small"]);
        sub.set_max_width_chars(24);
        col.append(&sub);
        b.set_child(Some(&col));
        let (ui2, track) = (ui.clone(), t.clone());
        b.connect_clicked(move |_| {
            feed::opened(&track);
            if track.link.is_some() {
                open_link(&ui2, &track);
            } else {
                play_with_radio(&ui2, track.clone());
            }
        });
        if t.link.is_none() {
            song_menu_on(ui, &b, t.clone());
        }
        row.append(&b);
    }
    let scroll = gtk::ScrolledWindow::new();
    scroll.set_vscrollbar_policy(gtk::PolicyType::Never);
    scroll.set_child(Some(&row));
    scroll.set_min_content_height(268);
    scroll.upcast()
}

/// Under a page that goes on: where its next parts go (`list`, or a new box), and a spinner.
pub(super) fn more_tail(ui: &Shared, page: &gtk::Box, list: Option<&gtk::Box>) {
    let target = match list {
        Some(l) => l.clone(),
        None => {
            let b = gtk::Box::new(Orientation::Vertical, 14);
            page.append(&b);
            b
        }
    };
    let spin = gtk::Spinner::new();
    spin.set_visible(false);
    spin.set_size_request(28, 28);
    spin.set_margin_top(10);
    page.append(&spin);
    let mut s = ui.borrow_mut();
    s.more_box = Some(target.downgrade());
    s.more_spinner = Some(spin.downgrade());
}

/// A home card: cover, title, and what it is. Songs play (with radio after), the rest open.
pub(super) fn home_card(ui: &Shared, t: &Track, wants: &mut Wants) -> gtk::Widget {
    let b = Button::new();
    b.add_css_class("card");
    let row = gtk::Box::new(Orientation::Horizontal, 12);
    row.append(&cover(&ui.borrow(), t.thumb.as_ref(), CARD_PX, 72, "cover", wants));
    let text = gtk::Box::new(Orientation::Vertical, 3);
    text.set_valign(Align::Center);
    text.set_hexpand(true);
    let kind = match &t.link {
        Some(Link::Playlist(_)) => tr("Playlist"),
        Some(Link::Album(_)) => tr("Album"),
        Some(Link::Mix(_)) => tr("Mix"),
        None => tr("Song"),
    };
    let title = label(&t.title, &["title"]);
    title.set_max_width_chars(28);
    text.append(&title);
    text.append(&label(&format!("{kind} · {}", t.artist), &["dim", "small"]));
    row.append(&text);
    b.set_child(Some(&row));
    b.set_size_request(260, -1);
    let track = t.clone();
    {
        let ui = ui.clone();
        let track = track.clone();
        b.connect_clicked(move |_| {
            feed::opened(&track);
            if track.link.is_some() {
                open_link(&ui, &track);
            } else {
                play_with_radio(&ui, track.clone());
            }
        });
    }
    if t.link.is_none() {
        song_menu_on(ui, &b, track);
    }
    b.upcast()
}

pub(super) fn list_page(ui: &Shared, title: &str, liked_page: bool, wants: &mut Wants) -> gtk::Widget {
    let page = page_box();
    let (tracks, loading, signed) = {
        let s = ui.borrow();
        (s.tracks.clone(), s.tracks_loading, s.api.as_ref().is_some_and(Api::logged_in))
    };
    // Header: cover (or the heart tile), title, count, play button.
    let head = gtk::Box::new(Orientation::Horizontal, 20);
    let art: gtk::Widget = if liked_page {
        let tile = gtk::Box::new(Orientation::Vertical, 0);
        tile.add_css_class("tile");
        tile.set_size_request(140, 140);
        let img = heart_glyph(56);
        img.set_vexpand(true);
        tile.append(&img);
        tile.upcast()
    } else {
        cover(&ui.borrow(), tracks.first().and_then(|t| t.thumb.as_ref()), ART_PX, 140, "cover-big", wants).upcast()
    };
    art.set_valign(Align::End);
    head.append(&art);
    let info = gtk::Box::new(Orientation::Vertical, 8);
    info.set_valign(Align::End);
    info.append(&label(title, &["heading"]));
    let count = if loading && tracks.is_empty() { tr("Loading…").to_string() } else { count(tracks.len(), "songs") };
    info.append(&label(&count, &["dim"]));
    let play_all = Button::with_label(tr("Play all"));
    play_all.add_css_class("pill");
    play_all.set_halign(Align::Start);
    play_all.set_sensitive(!tracks.is_empty());
    let songs: Rc<Vec<Track>> = Rc::new(tracks.iter().filter(|t| t.link.is_none()).cloned().collect());
    {
        let ui = ui.clone();
        let songs = songs.clone();
        play_all.connect_clicked(move |_| play_list(&ui, &songs, 0));
    }
    let buttons = gtk::Box::new(Orientation::Horizontal, 10);
    buttons.append(&play_all);
    if liked_page && signed {
        let count = gtk::Entry::new();
        count.set_placeholder_text(Some(tr("How many (empty = all)")));
        count.set_input_purpose(gtk::InputPurpose::Digits);
        count.set_width_chars(18);
        count.add_css_class("search");
        let all = Button::with_label(tr("Download all"));
        all.add_css_class("ghost");
        let start = {
            let ui = ui.clone();
            let count = count.clone();
            move || download_all(&ui, count.text().trim().parse::<usize>().ok().filter(|n| *n > 0).unwrap_or(5000))
        };
        {
            let start = start.clone();
            all.connect_clicked(move |_| start());
        }
        count.connect_activate(move |_| start());
        buttons.append(&count);
        buttons.append(&all);
    }
    info.append(&buttons);
    if liked_page && signed {
        let words = label("", &["dim", "small"]);
        let bar = gtk::ProgressBar::new();
        bar.set_size_request(280, -1);
        bar.set_halign(Align::Start);
        info.append(&words);
        info.append(&bar);
        let mut s = ui.borrow_mut();
        s.batch_label = Some(words.downgrade());
        s.batch_bar = Some(bar.downgrade());
    }
    head.append(&info);
    page.append(&head);

    if tracks.is_empty() {
        let why = if loading {
            tr("Loading…")
        } else if !signed && matches!(ui.borrow().page, Page::Liked | Page::History) {
            tr("Sign in (Settings) to see this")
        } else {
            tr("No songs here")
        };
        page.append(&note(why));
        return page.upcast();
    }
    let list = gtk::Box::new(Orientation::Vertical, 2);
    let playing = now_playing(ui).map(|t| t.video_id);
    for (i, t) in tracks.iter().enumerate() {
        list.append(&song_row(ui, i, t, playing.as_deref(), wants));
    }
    page.append(&list);
    more_tail(ui, &page, Some(&list));
    page.upcast()
}

pub(super) fn song_row(ui: &Shared, i: usize, t: &Track, playing: Option<&str>, wants: &mut Wants) -> gtk::Widget {
    let b = Button::new();
    b.add_css_class("flat-row");
    let row = gtk::Box::new(Orientation::Horizontal, 14);
    let n = Label::new(Some(&(i + 1).to_string()));
    n.add_css_class("dim");
    n.set_width_chars(3);
    n.set_xalign(1.0);
    row.append(&n);
    row.append(&cover(&ui.borrow(), t.thumb.as_ref(), ROW_PX, 42, "cover", wants));
    let names = gtk::Box::new(Orientation::Vertical, 2);
    names.set_valign(Align::Center);
    names.set_hexpand(true);
    names.append(&label(&t.title, &["title"]));
    names.append(&artist_label(ui, t, &["dim", "small"]));
    row.append(&names);
    let album = label(&t.album, &["dim", "small"]);
    album.set_width_chars(22);
    album.set_max_width_chars(22);
    row.append(&album);
    let heart = heart_button(tr("Like"));
    heart.set_valign(Align::Center);
    {
        let ui = ui.clone();
        let t = t.clone();
        heart.connect_clicked(move |_| toggle_like(&ui, &t));
    }
    row.append(&heart);
    let d = Label::new(Some(&t.duration));
    d.add_css_class("dim");
    d.add_css_class("small");
    d.set_width_chars(6);
    d.set_xalign(1.0);
    row.append(&d);
    b.set_child(Some(&row));
    if playing == Some(t.video_id.as_str()) {
        b.add_css_class("playing");
    }
    {
        let ui = ui.clone();
        let t = t.clone();
        b.connect_clicked(move |_| {
            if t.link.is_some() {
                open_link(&ui, &t);
            } else if ui.borrow().from_search {
                // A search result: the song, then a radio of songs like it.
                play_with_radio(&ui, t.clone());
            } else {
                // The list as it is now (parts loaded since included).
                let songs: Vec<Track> = ui.borrow().tracks.iter().filter(|s| s.link.is_none()).cloned().collect();
                if let Some(at) = songs.iter().position(|s| s.video_id == t.video_id) {
                    play_list(&ui, &songs, at);
                }
            }
        });
    }
    song_menu_on(ui, &b, t.clone());
    {
        let mut s = ui.borrow_mut();
        s.hearts.push((t.video_id.clone(), heart.downgrade()));
        s.rows.push((t.video_id.clone(), b.downgrade()));
    }
    b.upcast()
}

pub(super) fn library_page(ui: &Shared, wants: &mut Wants) -> gtk::Widget {
    let page = page_box();
    page.append(&label(tr("Library"), &["heading"]));
    let (playlists, liked_count, signed) = {
        let s = ui.borrow();
        (s.playlists.clone(), s.liked.len(), s.api.as_ref().is_some_and(Api::logged_in))
    };
    let recap = Button::with_label(tr("Your recap: listening stats"));
    recap.add_css_class("ghost");
    recap.set_halign(Align::Start);
    {
        let ui = ui.clone();
        recap.connect_clicked(move |_| go(&ui, Page::Recap));
    }
    // Songs on this computer (the Music folder and the folders from the settings): no account needed.
    let local = Button::with_label(tr("On this device"));
    local.add_css_class("ghost");
    {
        let ui = ui.clone();
        local.connect_clicked(move |_| {
            let folders = rymplayer::local::folders(&ui.borrow().config.local_folders);
            open_songs(&ui, tr("On this device").into(), async move {
                let songs = tokio::task::spawn_blocking(move || rymplayer::local::scan(&folders)).await?;
                if songs.is_empty() {
                    anyhow::bail!("{}", tr("No songs found in your Music folder"));
                }
                Ok(songs)
            });
        });
    }
    let buttons = gtk::Box::new(Orientation::Horizontal, 8);
    buttons.append(&local);
    buttons.append(&recap);
    page.append(&buttons);
    if !signed {
        page.append(&note(tr("Sign in (Settings) to see your playlists")));
        return page.upcast();
    }
    let grid = gtk::FlowBox::new();
    grid.set_selection_mode(gtk::SelectionMode::None);
    grid.set_homogeneous(true);
    grid.set_max_children_per_line(6);
    grid.set_min_children_per_line(2);
    let card = |art: gtk::Widget, title: &str, sub: &str| {
        let b = Button::new();
        b.add_css_class("card");
        let col = gtk::Box::new(Orientation::Vertical, 6);
        col.append(&art);
        let t = label(title, &["title"]);
        t.set_max_width_chars(18);
        col.append(&t);
        col.append(&label(sub, &["dim", "small"]));
        b.set_child(Some(&col));
        b
    };
    let tile = gtk::Box::new(Orientation::Vertical, 0);
    tile.add_css_class("tile");
    tile.set_size_request(150, 150);
    let img = heart_glyph(52);
    img.set_vexpand(true);
    tile.append(&img);
    let liked = card(tile.upcast(), tr("Liked Music"), &count(liked_count, "songs"));
    {
        let ui = ui.clone();
        liked.connect_clicked(move |_| go(&ui, Page::Liked));
    }
    grid.insert(&liked, -1);
    for p in playlists {
        let art = cover(&ui.borrow(), p.thumb.as_ref(), CARD_PX, 150, "cover-big", wants);
        let b = card(art.upcast(), &p.title, tr("Playlist"));
        let ui = ui.clone();
        b.connect_clicked(move |_| {
            if let Some(api) = api_of(&ui) {
                open_songs(&ui, p.title.clone(), api.playlist_tracks(p.id.clone()));
            }
        });
        grid.insert(&b, -1);
    }
    page.append(&grid);
    page.upcast()
}

/// The reset the user scheduled (a day, or every week), when it's due; looked at once a minute.
pub(super) fn scheduled_reset(ui: &Shared) {
    let due = {
        let mut s = ui.borrow_mut();
        if s.reset_checked.is_some_and(|at| at.elapsed() < Duration::from_secs(60)) {
            return;
        }
        s.reset_checked = Some(Instant::now());
        let c = &s.config;
        rymplayer::ram_points::reset_due(&c.ram_reset_date, c.ram_weekly_reset, c.ram_last_reset, rymplayer::updates::now(), &rymplayer::ram_points::today())
    };
    let Some(due) = due else { return };
    rymplayer::ram_points::reset_all();
    {
        let mut s = ui.borrow_mut();
        s.config.ram_last_reset = rymplayer::updates::now();
        if due == rymplayer::ram_points::Due::Date {
            s.config.ram_reset_date.clear();
        }
        s.config.save();
    }
    toast(ui, if due == rymplayer::ram_points::Due::Date { tr("Points reset: the day you picked came") } else { tr("Points reset: a week passed") });
}

/// The label of lyric line `i` (a line is its label, or a box with the label and its translation).
pub(super) fn lyric_label(lyrics_box: &gtk::Box, i: usize) -> Option<Label> {
    let mut child = lyrics_box.first_child();
    for _ in 0..i {
        child = child?.next_sibling();
    }
    let c = child?;
    c.clone().downcast::<Label>().ok().or_else(|| c.first_child()?.downcast::<Label>().ok())
}

/// The RaM points line in the settings: songs with points, and the top artists.
pub(super) fn ram_summary() -> String {
    let sum = rymplayer::ram_points::summary();
    if sum.tracked == 0 {
        return tr("Nothing learned yet").into();
    }
    let mut text = format!("{} {}", count(sum.tracked, "songs"), tr("with points"));
    if !sum.top_artists.is_empty() {
        text += &format!(" · {}: {}", tr("Top artists"), sum.top_artists.join(", "));
    }
    text
}

pub(super) fn setting_row(title: &str, about: &str, control: &impl IsA<gtk::Widget>) -> gtk::Widget {
    let row = gtk::Box::new(Orientation::Horizontal, 16);
    let text = gtk::Box::new(Orientation::Vertical, 3);
    text.set_hexpand(true);
    text.append(&label(title, &["title"]));
    let a = label(about, &["dim", "small"]);
    a.set_wrap(true);
    text.append(&a);
    row.append(&text);
    control.set_valign(Align::Center);
    row.append(control);
    row.upcast()
}

pub(super) fn settings_page(ui: &Shared) -> gtk::Widget {
    let page = page_box();
    page.set_spacing(20);
    page.append(&label(tr("Settings"), &["heading"]));
    let config = ui.borrow().config.clone();

    let language = gtk::DropDown::from_strings(&["English", "العربية"]);
    language.set_selected(config.arabic as u32);
    {
        let ui = ui.clone();
        language.connect_selected_notify(move |d| {
            {
                let mut s = ui.borrow_mut();
                s.config.arabic = d.selected() == 1;
                rymplayer::i18n::set_arabic(s.config.arabic);
                s.config.save();
            }
            toast(&ui, tr("Restart the app to see everything in the new language"));
        });
    }
    page.append(&setting_row(tr("Language"), tr("The words in the apps"), &language));
    page.append(&label(&format!("RyM {}", rymplayer::VERSION), &["dim", "small"]));

    let names: Vec<&str> = THEMES.iter().map(|t| t.name).collect();
    let theme = gtk::DropDown::from_strings(&names);
    theme.set_selected((config.gui_theme % THEMES.len()) as u32);
    {
        let ui = ui.clone();
        theme.connect_selected_notify(move |d| {
            let (relayout, window) = {
                let mut s = ui.borrow_mut();
                let was = ytm_layout(s.config.gui_theme);
                s.config.gui_theme = d.selected() as usize;
                s.config.save();
                apply_theme(&s.w.provider, s.config.gui_theme, current_colors(&s.config).as_ref());
                (was != ytm_layout(s.config.gui_theme), s.w.window.clone())
            };
            // The RyM YTM layout is built when the window opens: RyM opens again, going on
            // where it was.
            if relayout {
                save_session(&ui);
                if let Ok(exe) = std::env::current_exe()
                    && std::process::Command::new(exe).spawn().is_ok()
                {
                    window.close();
                }
            }
        });
    }
    page.append(&setting_row(tr("Theme"), "", &theme));

    // Liquid Glass: off, the panels, or everything; and how strong the glass is.
    let glass = gtk::DropDown::from_strings(&[tr("Off"), tr("Panels only"), tr("Full glass")]);
    glass.set_selected(config.liquid_glass.min(2) as u32);
    {
        let ui = ui.clone();
        glass.connect_selected_notify(move |d| {
            let s = &mut *ui.borrow_mut();
            s.config.liquid_glass = d.selected() as u8;
            s.config.save();
            apply_theme(&s.w.provider, s.config.gui_theme, current_colors(&s.config).as_ref());
        });
    }
    page.append(&setting_row(tr("Liquid Glass"), tr("See-through glass over the blurred cover: the panels, or everything"), &glass));
    let strength = Scale::with_range(Orientation::Horizontal, 30.0, 100.0, 5.0);
    strength.set_direction(gtk::TextDirection::Ltr);
    strength.set_value((config.glass_strength.clamp(0.3, 1.0) * 100.0) as f64);
    strength.set_size_request(180, -1);
    {
        let ui = ui.clone();
        strength.connect_value_changed(move |sc| {
            let s = &mut *ui.borrow_mut();
            s.config.glass_strength = (sc.value() / 100.0) as f32;
            s.config.save();
            apply_theme(&s.w.provider, s.config.gui_theme, current_colors(&s.config).as_ref());
        });
    }
    page.append(&setting_row(tr("Glass strength"), tr("How tinted and lit the glass is · tap to change"), &strength));

    // How far the volume goes: 100%, 150%, 200% or 300% (a limiter keeps it clean).
    let steps = [1.0f32, 1.5, 2.0, 3.0];
    let vmax = gtk::DropDown::from_strings(&["100%", "150%", "200%", "300%"]);
    vmax.set_selected(steps.iter().position(|v| (*v - config.volume_max).abs() < 0.01).unwrap_or(0) as u32);
    {
        let ui = ui.clone();
        vmax.connect_selected_notify(move |d| {
            let max = steps[d.selected() as usize % steps.len()];
            let slider = {
                let s = &mut *ui.borrow_mut();
                s.config.volume_max = max;
                s.config.save();
                s.w.volume.clone()
            };
            slider.set_range(0.0, max as f64);
        });
    }
    page.append(&setting_row(tr("Volume up to"), tr("Above 100%, a limiter keeps it clean"), &vmax));

    // Colors over the theme: the layout's own, the built-in themes, or an imported one.
    let mut names: Vec<String> = vec![tr("The layout's own").to_string()];
    names.extend(rymplayer::themes::presets().into_iter().map(|t| t.name));
    names.push("Custom".into());
    let refs: Vec<&str> = names.iter().map(String::as_str).collect();
    let colors = gtk::DropDown::from_strings(&refs);
    let at = if config.palette.is_empty() { 0 } else { names.iter().position(|n| *n == config.palette).unwrap_or(0) };
    colors.set_selected(at as u32);
    {
        let ui = ui.clone();
        let names = names.clone();
        colors.connect_selected_notify(move |d| {
            let i = d.selected() as usize;
            let mut s = ui.borrow_mut();
            s.config.palette = if i == 0 { String::new() } else { names.get(i).cloned().unwrap_or_default() };
            s.config.save();
            apply_theme(&s.w.provider, s.config.gui_theme, current_colors(&s.config).as_ref());
        });
    }
    page.append(&setting_row(tr("Colors"), "", &colors));
    // Animations' frames a second.
    const FPS: [u32; 7] = [24, 30, 60, 120, 144, 240, 0];
    let fps_names: Vec<String> = FPS.iter().map(|f| if *f == 0 { tr("As fast as the screen").to_string() } else { format!("{f} FPS") }).collect();
    let fps_refs: Vec<&str> = fps_names.iter().map(String::as_str).collect();
    let fps = gtk::DropDown::from_strings(&fps_refs);
    fps.set_selected(FPS.iter().position(|f| *f == config.fps_cap).unwrap_or(2) as u32);
    {
        let ui = ui.clone();
        fps.connect_selected_notify(move |d| {
            let mut s = ui.borrow_mut();
            s.config.fps_cap = FPS[(d.selected() as usize).min(FPS.len() - 1)];
            s.config.save();
        });
    }
    page.append(&setting_row(tr("Animation frame rate"), "", &fps));
    let lossless = gtk::Switch::new();
    lossless.set_active(config.prefer_lossless);
    lossless.set_valign(Align::Center);
    {
        let ui = ui.clone();
        lossless.connect_active_notify(move |w| {
            let mut s = ui.borrow_mut();
            s.config.prefer_lossless = w.is_active();
            stream::prefer_lossless(w.is_active());
            s.config.save();
        });
    }
    page.append(&setting_row(tr("Prefer lossless (FLAC)"), tr("Looks for the song as FLAC on the Internet Archive first (free and legal); YouTube when it isn't there"), &lossless));
    for (title, about, on, set) in [
        (tr("Liquid Aurora"), tr("The cover's colors move behind everything with the bass"), config.aurora, (|c: &mut Config, on| c.aurora = on) as fn(&mut Config, bool)),
        (tr("Vinyl record"), tr("The cover turns like a record: faster with Nightcore, slower with Slowed"), config.vinyl, |c: &mut Config, on| c.vinyl = on),
    ] {
        let sw = gtk::Switch::new();
        sw.set_active(on);
        sw.set_valign(Align::Center);
        let ui = ui.clone();
        sw.connect_active_notify(move |w| {
            let mut s = ui.borrow_mut();
            set(&mut s.config, w.is_active());
            s.config.save();
        });
        page.append(&setting_row(title, about, &sw));
    }
    let path = gtk::Entry::new();
    path.set_placeholder_text(Some(tr("A .json theme file (its path), or the JSON itself")));
    path.set_width_chars(28);
    let import = Button::with_label(tr("Import"));
    import.add_css_class("ghost");
    {
        let ui = ui.clone();
        let path = path.clone();
        let colors = colors.clone();
        let last = names.len() - 1;
        import.connect_clicked(move |_| {
            let text = path.text().trim().to_string();
            let json = if text.starts_with('{') { Ok(text.clone()) } else { std::fs::read_to_string(text.trim_matches('"')).map_err(|e| e.to_string()) };
            match json.and_then(|j| rymplayer::themes::Theme::from_json(&j)) {
                Ok(t) => {
                    {
                        let mut s = ui.borrow_mut();
                        s.config.custom_theme = Some(t);
                        s.config.palette = "Custom".into();
                        s.extras_key = None;
                        s.config.save();
                        apply_theme(&s.w.provider, s.config.gui_theme, current_colors(&s.config).as_ref());
                    }
                    colors.set_selected(last as u32);
                }
                Err(e) => toast(&ui, &format!("{}: {e}", tr("Import colors"))),
            }
        });
    }
    let export = Button::with_label(tr("Export"));
    export.add_css_class("ghost");
    {
        let ui = ui.clone();
        export.connect_clicked(move |_| {
            let theme = current_colors(&ui.borrow().config).unwrap_or_else(|| rymplayer::themes::Theme { name: "RyM".into(), ..Default::default() });
            let dir = directories::UserDirs::new().and_then(|u| u.download_dir().map(|d| d.to_path_buf())).unwrap_or_else(rymplayer::data_dir);
            let file = dir.join(format!("RyM theme - {}.json", theme.name.replace(['/', '\\', ':'], "-")));
            match std::fs::write(&file, theme.to_json()) {
                Ok(()) => toast(&ui, &format!("{} {}", tr("Saved to"), file.display())),
                Err(e) => toast(&ui, &e.to_string()),
            }
        });
    }
    let row = gtk::Box::new(Orientation::Horizontal, 8);
    row.append(&path);
    row.append(&import);
    row.append(&export);
    page.append(&setting_row(tr("Import colors"), tr("Saves these colors as a .json file in Downloads"), &row));
    page.append(&setting_row(
        tr("Suggestions"),
        tr("For you and Up next by points: new songs, the same artist and kind (Husseini brings only Husseini, songs only songs)"),
        &label(rymplayer::ram_points::NAME, &["title"]),
    ));

    let source = gtk::DropDown::from_strings(&[tr("Auto"), "yt-dlp", "InnerTube"]);
    source.set_selected(match config.source {
        Source::Auto => 0,
        Source::YtDlp => 1,
        Source::InnerTube => 2,
    });
    {
        let ui = ui.clone();
        source.connect_selected_notify(move |d| {
            let mut s = ui.borrow_mut();
            s.config.source = match d.selected() {
                1 => Source::YtDlp,
                2 => Source::InnerTube,
                _ => Source::Auto,
            };
            stream::use_source(s.config.source);
            s.config.save();
        });
    }
    page.append(&setting_row(tr("Audio source"), tr("Auto: YouTube's player API, yt-dlp when a song is refused"), &source));

    let quality = gtk::DropDown::from_strings(&[tr("Best (yt-dlp)"), tr("Fast (playback file)")]);
    quality.set_selected(if config.download_best { 0 } else { 1 });
    {
        let ui = ui.clone();
        quality.connect_selected_notify(move |d| {
            let mut s = ui.borrow_mut();
            s.config.download_best = d.selected() == 0;
            stream::download_best(s.config.download_best);
            s.config.save();
        });
    }
    page.append(&setting_row(tr("Download quality"), tr("Songs saved with right-click > Download go to Music/RymPlayer"), &quality));
    network_settings(ui, &page, &config);
    sound_settings(ui, &page, &config);

    let steps = ["1", "2", "4", "6", "8", "10", "12", "16"];
    let connections = gtk::DropDown::from_strings(&steps);
    connections.set_selected(steps.iter().position(|s| *s == config.download_connections.to_string()).unwrap_or(4) as u32);
    {
        let ui = ui.clone();
        connections.connect_selected_notify(move |d| {
            let mut s = ui.borrow_mut();
            s.config.download_connections = steps[d.selected() as usize].parse().unwrap_or(8);
            stream::download_parallel(s.config.download_connections, s.config.download_piece_mb);
            s.config.save();
        });
    }
    page.append(&setting_row(tr("Download connections"), tr("Pieces of a song downloaded at once"), &connections));

    if vlc::find().is_some() {
        let player = gtk::DropDown::from_strings(&["RyM", "VLC"]);
        player.set_selected(config.play_in_vlc as u32);
        {
            let ui = ui.clone();
            player.connect_selected_notify(move |d| {
                let mut s = ui.borrow_mut();
                s.config.play_in_vlc = d.selected() == 1;
                s.config.save();
                if !s.config.play_in_vlc {
                    vlc::stop(&mut s.vlc);
                }
            });
        }
        page.append(&setting_row(tr("Play songs in"), tr("VLC: each song opens in VLC"), &player));
    }

    page.append(&label(tr("Updates"), &["shelf"]));
    let auto = gtk::Switch::new();
    auto.set_active(config.auto_update_check);
    {
        let ui = ui.clone();
        auto.connect_active_notify(move |w| {
            let mut s = ui.borrow_mut();
            s.config.auto_update_check = w.is_active();
            s.config.save();
        });
    }
    page.append(&setting_row(tr("Check for updates automatically"), tr("Every 12 hours, and when the app opens"), &auto));
    let beta = gtk::Switch::new();
    beta.set_active(config.beta_updates);
    {
        let ui = ui.clone();
        beta.connect_active_notify(move |w| {
            let mut s = ui.borrow_mut();
            s.config.beta_updates = w.is_active();
            s.config.save();
        });
    }
    page.append(&setting_row(tr("Beta updates"), tr("Test versions (pre-releases) count as updates too"), &beta));
    let check = Button::with_label(tr("Check for updates"));
    check.add_css_class("ghost");
    {
        let ui = ui.clone();
        check.connect_clicked(move |_| check_updates(&ui, true));
    }
    page.append(&setting_row(&format!("{} {}", tr("You have"), rymplayer::VERSION), "", &check));

    page.append(&label(tr("Community"), &["shelf"]));
    for (title, about, url) in [
        (tr("Join the Discord"), tr("RyM huB: news, help, and songs to share, in Arabic and English"), rymplayer::updates::DISCORD),
        (tr("RyM on GitHub"), tr("The code, releases and bug reports"), rymplayer::updates::GITHUB),
    ] {
        let open = Button::with_label(tr("Open"));
        open.add_css_class("ghost");
        open.connect_clicked(move |_| {
            let _ = rymplayer::updates::open_link(url);
        });
        page.append(&setting_row(title, about, &open));
    }

    page.append(&label(tr("Plugins"), &["shelf"]));
    let store = Button::with_label(tr("Plugin store"));
    store.add_css_class("pill");
    {
        let ui = ui.clone();
        store.connect_clicked(move |_| go(&ui, Page::Plugins));
    }
    page.append(&setting_row(tr("Plugins"), tr("Add features to RyM; without them it stays a music player"), &store));

    let signed = signed_in(ui);
    let account = Button::with_label(if signed { tr("Sign out") } else { tr("Sign in with Google") });
    account.add_css_class(if signed { "ghost" } else { "pill" });
    {
        let ui = ui.clone();
        account.connect_clicked(move |_| sign_in_or_out(&ui));
    }
    page.append(&setting_row(
        tr("Account"),
        if signed { tr("Signed in: likes and playlists sync with your phone") } else { tr("Sign in for your likes, playlists and history") },
        &account,
    ));
    page.upcast()
}

thread_local! {
    /// The header's "Download from a link" button: shown while the video plugin is installed.
    pub(super) static FROM_LINK: RefCell<Option<glib::WeakRef<Button>>> = const { RefCell::new(None) };
    /// Where the search looks (YouTube Music or SoundCloud): shown with the SoundCloud plugin.
    pub(super) static SEARCH_IN: RefCell<Option<glib::WeakRef<gtk::DropDown>>> = const { RefCell::new(None) };
}

pub(super) fn has_video(ui: &Shared) -> bool {
    has_plugin(ui, rymplayer::plugins::VIDEO)
}

pub(super) fn has_plugin(ui: &Shared, id: &str) -> bool {
    ui.borrow().config.plugins.contains_key(id)
}

/// The search box looks on SoundCloud (its plugin installed and picked next to the box).
pub(super) fn searching_soundcloud(ui: &Shared) -> bool {
    has_plugin(ui, rymplayer::plugins::SOUNDCLOUD) && SEARCH_IN.with(|f| f.borrow().as_ref().and_then(glib::WeakRef::upgrade).is_some_and(|d| d.selected() == 1))
}
