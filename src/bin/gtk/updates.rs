//! Updates.

use super::*;

pub(super) fn check_updates(ui: &Shared, asked: bool) {
    let beta = {
        let mut s = ui.borrow_mut();
        s.config.last_update_check = rymplayer::updates::now();
        s.config.save();
        s.config.beta_updates
    };
    if asked {
        toast(ui, tr("Checking for updates..."));
    }
    post(ui, async move { Ev::Update(rymplayer::updates::check(beta).await, asked) });
}

pub(super) fn auto_update_check(ui: &Shared) {
    let due = {
        let s = ui.borrow();
        rymplayer::updates::due(s.config.auto_update_check, s.config.last_update_check)
    };
    if due {
        check_updates(ui, false);
    }
}

/// The new version, its patch notes and a download button.
pub(super) fn show_update(ui: &Shared, r: &rymplayer::updates::Release) {
    let parent = ui.borrow().w.window.clone();
    let win = gtk::Window::builder().transient_for(&parent).modal(true).default_width(560).default_height(560).title(tr("New update")).build();
    win.add_css_class("rym");
    let col = gtk::Box::new(Orientation::Vertical, 12);
    col.set_margin_top(20);
    col.set_margin_bottom(20);
    col.set_margin_start(22);
    col.set_margin_end(22);
    let kind = if r.beta { tr("New beta") } else { tr("New update") };
    col.append(&label(&format!("{kind}: RyM {}", r.version), &["heading"]));
    col.append(&label(&format!("{} {}", tr("You have"), rymplayer::VERSION), &["dim"]));
    col.append(&label(tr("What's new"), &["shelf"]));
    let notes = gtk::Label::new(Some(&r.plain_notes().join("\n")));
    notes.set_wrap(true);
    notes.set_xalign(0.0);
    notes.set_yalign(0.0);
    notes.set_selectable(true);
    let scroll = gtk::ScrolledWindow::new();
    scroll.set_child(Some(&notes));
    scroll.set_vexpand(true);
    col.append(&scroll);
    let buttons = gtk::Box::new(Orientation::Horizontal, 10);
    buttons.set_halign(Align::End);
    let later = Button::with_label(tr("Later"));
    later.add_css_class("ghost");
    // Windows: the update downloads and goes in place here, then RyM opens again on it.
    let get = Button::with_label(if cfg!(windows) { tr("Update now") } else { tr("Download") });
    get.add_css_class("pill");
    let file = if cfg!(windows) { "RyM-GTK-Windows.zip" } else { rymplayer::updates::linux_file("RyM-linux-x86_64.tar.gz") };
    let url = r.download_for(file);
    let how = label("", &["dim"]);
    col.append(&how);
    {
        let win = win.clone();
        later.connect_clicked(move |_| win.close());
    }
    {
        let (win, ui, later) = (win.clone(), ui.clone(), later.clone());
        get.connect_clicked(move |b| {
            if !cfg!(windows) || !url.ends_with(".zip") {
                let _ = rymplayer::updates::open_link(&url);
                win.close();
                return;
            }
            b.set_sensitive(false);
            later.set_sensitive(false);
            let done = std::sync::Arc::new(std::sync::atomic::AtomicU32::new(0));
            {
                // The download's progress on the dialog, until it's done.
                let (done, how) = (done.clone(), how.downgrade());
                glib::timeout_add_local(Duration::from_millis(200), move || {
                    let Some(how) = how.upgrade() else { return glib::ControlFlow::Break };
                    let p = f32::from_bits(done.load(std::sync::atomic::Ordering::Relaxed));
                    how.set_text(&format!("{} {:.0}%", tr("Downloading the update..."), p * 100.0));
                    if p >= 1.0 { glib::ControlFlow::Break } else { glib::ControlFlow::Continue }
                });
            }
            let url = url.clone();
            post(&ui, async move { Ev::Installed(rymplayer::updates::install(&url, move |p| done.store(p.to_bits(), std::sync::atomic::Ordering::Relaxed)).await) });
        });
    }
    buttons.append(&later);
    buttons.append(&get);
    col.append(&buttons);
    win.set_child(Some(&col));
    win.present();
}
