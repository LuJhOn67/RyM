//! Likes.

use super::*;

pub(super) fn refresh_hearts(ui: &Shared) {
    let s = ui.borrow();
    for (id, b) in &s.hearts {
        if let Some(b) = b.upgrade() {
            if s.liked.contains(id) {
                b.add_css_class("on");
            } else {
                b.remove_css_class("on");
            }
        }
    }
    let on = s.q.current.and_then(|i| s.q.songs.get(i)).is_some_and(|t| s.liked.contains(&t.video_id));
    if on {
        s.w.bar_heart.add_css_class("on");
    } else {
        s.w.bar_heart.remove_css_class("on");
    }
}

pub(super) fn sync_liked(ui: &Shared, tracks: Vec<Track>) {
    let rerender = {
        let mut s = ui.borrow_mut();
        s.liked.sync(tracks.iter().map(|t| t.video_id.clone()));
        s.likes_synced = Instant::now();
        // The list matches the hearts (likes made here a moment ago stay).
        let tracks = s.liked.shown(tracks, &s.liked_tracks);
        s.liked_tracks = tracks.clone();
        if s.page == Page::Liked && !s.tracks_loading {
            let changed = s.tracks.len() != tracks.len() || s.tracks.iter().zip(&tracks).any(|(a, b)| a.video_id != b.video_id);
            s.tracks = tracks;
            changed
        } else {
            false
        }
    };
    if rerender {
        render(ui);
    } else {
        refresh_hearts(ui);
    }
}

pub(super) fn toggle_like(ui: &Shared, t: &Track) {
    if !rymplayer::is_youtube(&t.video_id) {
        toast(ui, tr("Likes are for YouTube Music songs"));
        return;
    }
    let Some(api) = api_of(ui).filter(Api::logged_in) else {
        toast(ui, tr("Sign in to like songs"));
        return;
    };
    let vid = t.video_id.clone();
    let (like, on_liked) = {
        let mut s = ui.borrow_mut();
        let like = !s.liked.contains(&vid);
        s.liked.set(&vid, like);
        // RaM points: a like counts toward the suggestions (an unlike takes it back).
        rymplayer::ram_points::loved(t.clone(), if like { rymplayer::ram_points::Love::Like } else { rymplayer::ram_points::Love::Unlike });
        if like {
            if !s.liked_tracks.iter().any(|x| x.video_id == vid) {
                s.liked_tracks.insert(0, t.clone());
            }
        } else {
            s.liked_tracks.retain(|x| x.video_id != vid);
        }
        let on_liked = s.page == Page::Liked;
        if on_liked {
            s.tracks = s.liked_tracks.clone();
        }
        (like, on_liked)
    };
    // The Liked page follows at once.
    if on_liked {
        render(ui);
    } else {
        refresh_hearts(ui);
    }
    post(ui, async move { Ev::Rated(vid.clone(), like, api.rate(vid, like).await) });
}

pub(super) fn sync_likes(ui: &Shared) {
    let Some(api) = api_of(ui).filter(Api::logged_in) else { return };
    let read = {
        let mut s = ui.borrow_mut();
        s.likes_synced = Instant::now();
        let before = s.liked_tracks.clone();
        let limit = s.config.liked_limit;
        s.likes_reading.read(api, before, limit)
    };
    post(ui, async move { Ev::Liked(read.await) });
}
