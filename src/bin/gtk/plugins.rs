//! Plugins.

use super::*;

pub(super) fn plugins_page(ui: &Shared) -> gtk::Widget {
    let page = page_box();
    page.append(&label(tr("Plugin store"), &["heading"]));
    page.append(&label(tr("Add features to RyM; without them it stays a music player"), &["dim"]));
    let store = ui.borrow().store.clone();
    let Some(list) = store else {
        post(ui, async { Ev::Store(rymplayer::plugins::store().await) });
        page.append(&note(tr("Loading the store...")));
        return page.upcast();
    };
    for p in list {
        let installed = ui.borrow().config.plugins.get(&p.id).cloned();
        let card = gtk::Box::new(Orientation::Horizontal, 16);
        card.add_css_class("store-card");
        let text = gtk::Box::new(Orientation::Vertical, 4);
        text.set_hexpand(true);
        text.append(&label(p.name(), &["title"]));
        let d = label(p.description(), &["dim", "small"]);
        d.set_wrap(true);
        d.set_ellipsize(gtk::pango::EllipsizeMode::None);
        text.append(&d);
        let status = match &installed {
            Some(v) => format!("{} {v}", tr("Installed")),
            None => format!("{} {}", tr("Version"), p.version),
        };
        text.append(&label(&status, &["dim", "small"]));
        card.append(&text);
        let actions = gtk::Box::new(Orientation::Vertical, 6);
        actions.set_valign(Align::Center);
        let newer = installed.as_deref().is_some_and(|v| rymplayer::updates::newer(&p.version, v));
        let main = Button::with_label(match (&installed, newer) {
            (None, _) => tr("Install"),
            (Some(_), true) => tr("Update"),
            (Some(_), false) => tr("Remove"),
        });
        main.add_css_class(if installed.is_some() && !newer { "ghost" } else { "pill" });
        {
            let ui = ui.clone();
            let p = p.clone();
            let remove = installed.is_some() && !newer;
            main.connect_clicked(move |_| set_plugin(&ui, &p, !remove));
        }
        actions.append(&main);
        if installed.is_some() && newer {
            let remove = Button::with_label(tr("Remove"));
            remove.add_css_class("ghost");
            let ui = ui.clone();
            let p = p.clone();
            remove.connect_clicked(move |_| set_plugin(&ui, &p, false));
            actions.append(&remove);
        }
        card.append(&actions);
        page.append(&card);
    }
    page.upcast()
}

/// Installs (or updates) a plugin, or removes it; its features appear or go at once.
pub(super) fn set_plugin(ui: &Shared, p: &rymplayer::plugins::Plugin, on: bool) {
    {
        let mut s = ui.borrow_mut();
        if on {
            s.config.plugins.insert(p.id.clone(), p.version.clone());
        } else {
            s.config.plugins.remove(&p.id);
        }
        s.config.save();
    }
    let video = has_video(ui);
    FROM_LINK.with(|f| {
        if let Some(b) = f.borrow().as_ref().and_then(glib::WeakRef::upgrade) {
            b.set_visible(video);
        }
    });
    let soundcloud = has_plugin(ui, rymplayer::plugins::SOUNDCLOUD);
    SEARCH_IN.with(|f| {
        if let Some(d) = f.borrow().as_ref().and_then(glib::WeakRef::upgrade) {
            d.set_visible(soundcloud);
            if !soundcloud {
                d.set_selected(0);
            }
        }
    });
    toast(ui, tr(if on { "Plugin installed" } else { "Plugin removed" }));
    render(ui);
}

/// Video plugin: the song's video in VLC (picture and sound streamed together).
pub(super) fn watch_video(ui: &Shared, t: &Track) {
    toast(ui, tr("Opening the video..."));
    let t = t.clone();
    post(ui, async move {
        let links = rymplayer::video::links(&t.video_id).await;
        Ev::VideoLinks(t, links)
    });
}

pub(super) fn download_link(ui: &Shared, url: String, video: bool) {
    toast(ui, &format!("{} {url}", tr("Downloading")));
    post(ui, async move { Ev::Downloaded(rymplayer::video::download(&url, video).await) });
}

/// Video plugin: download from YouTube or any site yt-dlp knows, as a video or just the sound.
pub(super) fn link_dialog(ui: &Shared) {
    let parent = ui.borrow().w.window.clone();
    let win = gtk::Window::builder().transient_for(&parent).modal(true).default_width(520).title(tr("Download from a link")).build();
    win.add_css_class("rym");
    let col = gtk::Box::new(Orientation::Vertical, 12);
    col.set_margin_top(20);
    col.set_margin_bottom(20);
    col.set_margin_start(22);
    col.set_margin_end(22);
    col.append(&label(tr("Download from a link"), &["heading"]));
    let entry = gtk::Entry::new();
    entry.set_placeholder_text(Some(tr("Paste a link from YouTube or any site")));
    entry.add_css_class("search");
    col.append(&entry);
    let kind = gtk::DropDown::from_strings(&[tr("Video"), tr("Audio only")]);
    col.append(&kind);
    let get = Button::with_label(tr("Download"));
    get.add_css_class("pill");
    get.set_halign(Align::End);
    let go = {
        let (ui, win, entry, kind) = (ui.clone(), win.clone(), entry.clone(), kind.clone());
        move || {
            let url = entry.text().trim().to_string();
            if !url.is_empty() {
                download_link(&ui, url, kind.selected() == 0);
                win.close();
            }
        }
    };
    {
        let go = go.clone();
        get.connect_clicked(move |_| go());
    }
    entry.connect_activate(move |_| go());
    col.append(&get);
    win.set_child(Some(&col));
    win.present();
}

/// Right-click (or a long press on touch screens) on a song: play next, add to queue, radio,
/// like, download, go to the artist.
pub(super) fn song_menu_on(ui: &Shared, widget: &impl IsA<gtk::Widget>, t: Track) {
    let anchor = widget.clone().upcast::<gtk::Widget>();
    let click = gtk::GestureClick::new();
    click.set_button(3);
    {
        let (weak, anchor, t) = (Rc::downgrade(ui), anchor.clone(), t.clone());
        click.connect_pressed(move |_, _, x, y| {
            if let Some(ui) = weak.upgrade() {
                song_menu(&ui, &anchor, x, y, &t);
            }
        });
    }
    widget.add_controller(click);
    let hold = gtk::GestureLongPress::new();
    let weak = Rc::downgrade(ui);
    hold.connect_pressed(move |g, x, y| {
        g.set_state(gtk::EventSequenceState::Claimed);
        if let Some(ui) = weak.upgrade() {
            song_menu(&ui, &anchor, x, y, &t);
        }
    });
    widget.add_controller(hold);
}

/// What a song menu row does when picked.
pub(super) type MenuAction = Box<dyn Fn(&Shared, &Track)>;

pub(super) fn song_menu(ui: &Shared, anchor: &gtk::Widget, x: f64, y: f64, t: &Track) {
    let pop = gtk::Popover::new();
    pop.set_parent(anchor);
    pop.set_has_arrow(false);
    pop.set_pointing_to(Some(&gdk::Rectangle::new(x as i32, y as i32, 1, 1)));
    let col = gtk::Box::new(Orientation::Vertical, 0);
    let liked = ui.borrow().liked.contains(&t.video_id);
    let mut items: Vec<(&str, MenuAction)> = vec![
        (tr("Play next"), Box::new(|ui: &Shared, t: &Track| play_next(ui, t.clone()))),
        (tr("Add to queue"), Box::new(|ui: &Shared, t: &Track| add_to_queue(ui, t.clone()))),
        (tr("Start radio"), Box::new(|ui: &Shared, t: &Track| play_with_radio(ui, t.clone()))),
        (tr("Download"), Box::new(|ui: &Shared, t: &Track| download(ui, t.clone()))),
    ];
    if rymplayer::is_youtube(&t.video_id) {
        items.insert(3, (if liked { tr("Remove from liked songs") } else { tr("Add to liked songs") }, Box::new(|ui: &Shared, t: &Track| toggle_like(ui, t))));
    }
    if !rymplayer::local::is_local(&t.video_id) {
        items.push((tr("Share"), Box::new(|ui: &Shared, t: &Track| share(ui, t))));
    }
    if !t.artist.is_empty() && rymplayer::is_youtube(&t.video_id) {
        items.push((tr("Go to artist"), Box::new(|ui: &Shared, t: &Track| go_artist(ui, t))));
    }
    if t.link.is_none() && !t.video_id.is_empty() {
        items.push((tr("Why this song?"), Box::new(|ui: &Shared, t: &Track| toast(ui, &rymplayer::ram_points::why_text(t)))));
        items.push((tr("Recommend more"), Box::new(|ui: &Shared, t: &Track| {
            rymplayer::ram_points::recommend_more(t);
            toast(ui, &format!("{}: {}", tr("More like this"), t.artist));
        })));
        items.push((tr("Don't recommend"), Box::new(|ui: &Shared, t: &Track| {
            rymplayer::ram_points::dont_recommend(t);
            toast(ui, &format!("{}: {}", tr("Won't be suggested"), t.title));
        })));
    }
    if has_video(ui) && rymplayer::is_youtube(&t.video_id) {
        items.push((tr("Watch video"), Box::new(|ui: &Shared, t: &Track| watch_video(ui, t))));
        items.push((tr("Download video"), Box::new(|ui: &Shared, t: &Track| download_link(ui, rymplayer::video::watch_url(&t.video_id), true))));
    }
    for (text, act) in items {
        let b = Button::with_label(text);
        if let Some(l) = b.child().and_downcast::<Label>() {
            l.set_xalign(0.0);
        }
        let (ui, t, pop2) = (ui.clone(), t.clone(), pop.clone());
        b.connect_clicked(move |_| {
            pop2.popdown();
            act(&ui, &t);
        });
        col.append(&b);
    }
    pop.set_child(Some(&col));
    pop.connect_closed(|p| {
        let p = p.clone();
        glib::idle_add_local_once(move || p.unparent());
    });
    pop.popup();
}

/// An artist's name that opens their page when clicked.
pub(super) fn artist_label(ui: &Shared, t: &Track, classes: &[&str]) -> Label {
    let l = label(&t.artist, classes);
    if t.link.is_none() && !t.artist.is_empty() && rymplayer::is_youtube(&t.video_id) {
        l.set_cursor_from_name(Some("pointer"));
        let click = gtk::GestureClick::new();
        let (weak, t) = (Rc::downgrade(ui), t.clone());
        click.connect_released(move |g, _, _, _| {
            g.set_state(gtk::EventSequenceState::Claimed);
            if let Some(ui) = weak.upgrade() {
                go_artist(&ui, &t);
            }
        });
        l.add_controller(click);
    }
    l
}

/// The artist's page: every song, then albums and singles. Songs without the artist's id find
/// it by name first.
pub(super) fn go_artist(ui: &Shared, t: &Track) {
    let Some(api) = api_of(ui) else { return };
    let name = t.artist.split(", ").next().unwrap_or(&t.artist).to_string();
    match t.artist_id.clone() {
        Some(id) => open_songs(ui, name, api.artist_page(id)),
        None => {
            toast(ui, tr("Finding the artist..."));
            post(ui, async move { Ev::ArtistFound(name.clone(), api.artist_id_for(name).await) });
        }
    }
}

/// Downloads the liked songs (the first `limit`), one after another, skipping ones already in
/// Music/RymPlayer; the Liked page shows how it goes.
pub(super) fn download_all(ui: &Shared, limit: usize) {
    let Some(api) = api_of(ui).filter(Api::logged_in) else { return };
    let s = ui.borrow();
    if s.batch.is_some_and(|b| !b.finished()) {
        return;
    }
    let tx = s.tx.clone();
    s.runtime.spawn(async move {
        let songs = api.playlist_all(rymplayer::api::LIKED_ID.into(), limit).await.unwrap_or_default();
        stream::download_many(songs, |b| {
            let _ = tx.send(Ev::Batch(b));
        })
        .await;
    });
}

pub(super) fn update_batch(ui: &Shared) {
    let s = ui.borrow();
    let Some(b) = s.batch else { return };
    let mut words = format!("{} {} / {}", tr("Downloading songs"), b.done, b.total);
    for (n, what) in [(b.saved, tr("saved")), (b.skipped, tr("already there")), (b.failed, tr("failed"))] {
        if n > 0 {
            words.push_str(&format!(" · {n} {what}"));
        }
    }
    if let Some(l) = s.batch_label.as_ref().and_then(glib::WeakRef::upgrade) {
        l.set_text(&words);
    }
    if let Some(p) = s.batch_bar.as_ref().and_then(glib::WeakRef::upgrade) {
        p.set_fraction(if b.total > 0 { b.done as f64 / b.total as f64 } else { 0.0 });
    }
}
