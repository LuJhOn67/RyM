//! Account, home, search.

use super::*;

/// The Google window, in a fresh profile (so any account can sign in).
pub(super) fn sign_in(st: &Shared) {
    toast(st, tr("A Google window opens: sign in there"));
    post(async {
        let r = async {
            let cookie = login::sign_in().await?;
            Api::with_cookie(cookie).await
        }
        .await;
        if let Err(e) = &r {
            log(&format!("sign-in: {e}"));
        }
        Ev::Auth(true, r)
    });
}

pub(super) fn sign_out(st: &Shared) {
    rymplayer::innertube::forget_account();
    rymplayer::secret::forget_cookie();
    {
        let mut s = st.borrow_mut();
        s.account = None;
        // Signed out: RyM Link stops answering for that account.
        if let Ok(mut p) = s.link.lock() {
            p.account = None;
        }
        s.last_phone = None;
        s.liked = Likes::default();
        s.liked_tracks.clear();
        s.playlists.clear();
        rymplayer::likes::forget();
    }
    with_app(st, |a| {
        a.set_signed_in(false);
        a.set_has_avatar(false);
        a.set_account_name(SharedString::new());
        a.set_account_handle(SharedString::new());
    });
    toast(st, tr("Signed out"));
    post(async { Ev::Auth(false, Api::guest().await) });
}

pub(super) fn refresh_home(st: &Shared) {
    let Some(api) = st.borrow().api.clone() else { return };
    st.borrow_mut().home_loading = true;
    with_app(st, |a| a.set_home_loading(true));
    post(async move { Ev::Home(feed::refresh(api).await) });
}

/// The open page goes on (home, or a list) when scrolled near its end.
pub(super) fn load_more(st: &Shared) {
    let mut s = st.borrow_mut();
    let page = s.ui.upgrade().map_or(0, |ui| ui.global::<App>().get_page());
    let Some(api) = s.api.clone() else { return };
    if s.loading_more {
        return;
    }
    match page {
        1 => {
            if let Some(more) = s.results_more.take() {
                s.loading_more = true;
                let id = s.search_id;
                post(async move { Ev::ResultsMore(id, api.more(more).await) });
            }
        }
        3 => {
            if let Some(more) = s.home_more.take() {
                s.loading_more = true;
                post(async move { Ev::HomeMore(api.more(more).await) });
            }
        }
        5 => {
            if let Some(more) = s.list_more.take() {
                s.loading_more = true;
                let id = s.list_id;
                post(async move { Ev::ListMore(id, api.more(more).await) });
            }
        }
        _ => {}
    }
}

pub(super) fn typed(st: &Shared, q: String) {
    let q = q.trim().to_string();
    let Some(api) = st.borrow().api.clone() else { return };
    st.borrow_mut().suggest_for = Some(q);
    let st2 = st.clone();
    st.borrow().suggest_timer.start(slint::TimerMode::SingleShot, Duration::from_millis(250), move || {
        let asked = st2.borrow().suggest_for.clone().unwrap_or_default();
        let api = api.clone();
        post(async move {
            let r = api.search_suggestions(asked.clone()).await;
            Ev::Suggestions(asked, r)
        });
    });
}

pub(super) fn search(st: &Shared, q: String) {
    use rymplayer::{plugins, soundcloud, spotify};
    let q = q.trim().to_string();
    if q.is_empty() {
        return;
    }
    let (api, on_soundcloud, has_sc, has_spotify) = {
        let s = st.borrow();
        let sc = s.config.plugins.contains_key(plugins::SOUNDCLOUD);
        let at = s.ui.upgrade().map_or(0, |ui| ui.global::<App>().get_search_in());
        (s.api.clone(), sc && at == 1, sc, s.config.plugins.contains_key(plugins::SPOTIFY))
    };
    let id = {
        let mut s = st.borrow_mut();
        s.search_id += 1;
        s.results_more = None;
        s.suggestions.clear();
        s.suggest_for = None;
        s.m.suggestions.set_vec(Vec::new());
        s.search_id
    };
    // Search by lyrics: "lyrics: a line of the song".
    if let Some(words) = rymplayer::lyrics::lyrics_query(&q).map(str::to_string) {
        let Some(api) = api else { return };
        open_list(st, format!("{}: \"{words}\"", tr("By lyrics")), api.search_by_lyrics(words));
        return;
    }
    // A Spotify or SoundCloud link (their plugins) opens as a list; SoundCloud searches there.
    if spotify::is_link(&q) {
        let Some(api) = api else { return };
        if !has_spotify {
            toast(st, tr("Install the Spotify plugin to open Spotify links"));
            return;
        }
        toast(st, tr("Finding the Spotify songs on YouTube Music..."));
        open_list(st, "Spotify".into(), spotify::import(api, q));
        return;
    }
    if soundcloud::is_link(&q) || on_soundcloud {
        if !has_sc {
            toast(st, tr("Install the SoundCloud plugin to open SoundCloud links"));
            return;
        }
        if soundcloud::is_link(&q) {
            open_list(st, "SoundCloud".into(), soundcloud::open_link(q));
            return;
        }
        with_app(st, |a| {
            a.set_searching(true);
            a.set_page(1);
        });
        post(async move { Ev::Search(id, soundcloud::search(q).await.map(|tracks| Paged { tracks, more: None })) });
        return;
    }
    let Some(api) = api else { return };
    with_app(st, |a| {
        a.set_searching(true);
        a.set_page(1);
    });
    // An artist's name: their page (their songs, the most played first), not songs like theirs.
    post(async move {
        let asked = q.clone();
        let (artist, page, lists) = tokio::join!(api.clone().artist_named(q.clone()), api.clone().search_paged(q.clone()), tokio::time::timeout(Duration::from_secs(4), api.search_playlists(q)));
        if let Ok(Some((name, channel))) = artist {
            return Ev::ArtistSearch(id, name, channel);
        }
        // Playlists after the songs (the "Playlists" chip shows them alone); slow or failed:
        // the songs come without them.
        let page = page.map(|mut p| {
            p.tracks.extend(lists.ok().and_then(Result::ok).unwrap_or_default());
            p
        });
        let look = page.as_ref().is_ok_and(|p| rymplayer::api::needs_youtube(&asked, &p.tracks));
        // The results show now; a match from all of YouTube joins them when it comes.
        send(Ev::Search(id, page));
        Ev::YouTubeHit(id, if look { rymplayer::api::youtube_match(asked).await } else { None })
    });
}
