//! Small widget helpers.

use super::*;

pub(super) fn label(text: &str, classes: &[&str]) -> Label {
    let l = Label::new(Some(text));
    l.set_xalign(0.0);
    l.set_ellipsize(gtk::pango::EllipsizeMode::End);
    for c in classes {
        l.add_css_class(c);
    }
    l
}

pub(super) fn icon_button(icon: &str, tip: &str, classes: &[&str]) -> Button {
    let b = Button::from_icon_name(icon);
    b.set_tooltip_text(Some(tip));
    b.add_css_class("icon");
    for c in classes {
        b.add_css_class(c);
    }
    b
}

/// A heart drawn as text: icon themes don't all have one, and its color follows the theme.
pub(super) fn heart_button(tip: &str) -> Button {
    let b = Button::with_label("♥");
    b.set_tooltip_text(Some(tip));
    b.add_css_class("icon");
    b.add_css_class("heart");
    b
}

pub(super) fn heart_glyph(px: i32) -> Label {
    let l = Label::new(Some("♥"));
    l.add_css_class("glyph");
    l.set_markup(&format!("<span size=\"{}pt\">♥</span>", px * 3 / 4));
    l
}

pub(super) fn picture(size: i32, class: &str) -> gtk::Picture {
    let p = gtk::Picture::new();
    p.set_size_request(size, size);
    p.set_content_fit(gtk::ContentFit::Cover);
    p.set_can_shrink(true);
    p.set_overflow(gtk::Overflow::Hidden);
    p.add_css_class(class);
    p.set_halign(Align::Start);
    p.set_valign(Align::Center);
    p.set_hexpand(false);
    p
}

/// A cover at `size` (shown pixels), from the cache or asked for.
pub(super) fn cover(state: &Ui, url: Option<&String>, px: u32, size: i32, class: &str, wants: &mut Wants) -> gtk::Picture {
    let pic = picture(size, class);
    if let Some(url) = url {
        let url = api::thumb_sized(url, px);
        match state.covers.get(&url) {
            Some(t) => pic.set_paintable(Some(t)),
            None => wants.push((url, px, pic.clone())),
        }
    }
    pic
}

pub(super) fn clear(b: &gtk::Box) {
    while let Some(c) = b.first_child() {
        b.remove(&c);
    }
}

pub(super) fn spawn(state: &Ui, task: impl Future<Output = Ev> + Send + 'static) {
    let tx = state.tx.clone();
    state.runtime.spawn(async move {
        let _ = tx.send(task.await);
    });
}

pub(super) fn post(ui: &Shared, task: impl Future<Output = Ev> + Send + 'static) {
    spawn(&ui.borrow(), task);
}

pub(super) fn covers_http() -> &'static reqwest::Client {
    static C: std::sync::OnceLock<reqwest::Client> = std::sync::OnceLock::new();
    C.get_or_init(|| reqwest::Client::builder().timeout(Duration::from_secs(20)).build().expect("http client"))
}

pub(super) fn covers_limit() -> &'static tokio::sync::Semaphore {
    static S: std::sync::OnceLock<tokio::sync::Semaphore> = std::sync::OnceLock::new();
    S.get_or_init(|| tokio::sync::Semaphore::new(6))
}

pub(super) fn want_covers(ui: &Shared, wants: Wants) {
    let mut s = ui.borrow_mut();
    for (url, px, pic) in wants {
        s.waiting.entry(url.clone()).or_default().push(pic.downgrade());
        if s.requested.insert(url.clone()) {
            spawn(&s, async move {
                // A few at a time over one connection pool, so covers don't hold up a song.
                let pixels = async {
                    let _turn = covers_limit().acquire().await.ok()?;
                    let r = covers_http().get(&url).send().await.ok()?.error_for_status().ok()?;
                    let bytes = r.bytes().await.ok()?;
                    tokio::task::spawn_blocking(move || decode_cover(&bytes, px)).await.ok().flatten()
                }
                .await;
                Ev::Cover(url, pixels)
            });
        }
    }
}

pub(super) fn toast(ui: &Shared, text: &str) {
    let id = {
        let mut s = ui.borrow_mut();
        s.toast_id += 1;
        s.w.toast_text.set_text(text);
        s.w.toast.set_reveal_child(!text.is_empty());
        s.toast_id
    };
    let weak = Rc::downgrade(ui);
    glib::timeout_add_local_once(Duration::from_secs(4), move || {
        if let Some(ui) = weak.upgrade()
            && let Ok(s) = ui.try_borrow()
            && s.toast_id == id
        {
            s.w.toast.set_reveal_child(false);
        }
    });
}

pub(super) fn api_of(ui: &Shared) -> Option<Api> {
    ui.borrow().api.clone()
}

pub(super) fn signed_in(ui: &Shared) -> bool {
    ui.borrow().api.as_ref().is_some_and(Api::logged_in)
}

pub(super) fn now_playing(ui: &Shared) -> Option<Track> {
    let s = ui.borrow();
    s.q.current.and_then(|i| s.q.songs.get(i).cloned())
}
