//! Covers.

use super::*;

/// The cover at `px` if it's here; otherwise an empty picture, and it's fetched.
pub(super) fn cover(s: &mut State, url: Option<&String>, px: u32) -> Image {
    let Some(url) = url else { return Image::default() };
    let sized = rymplayer::api::thumb_sized(url, px);
    if let Some(img) = s.covers.get(&sized) {
        return img.clone();
    }
    if s.requested.insert(sized.clone()) {
        post(async move {
            let px_data = fetch_cover(&sized, px).await;
            Ev::Cover(sized, px_data)
        });
    }
    Image::default()
}

/// A cover downloaded and made square: at most 8 at a time, in the order they were asked for (a
/// fair queue), so the rows on screen don't wait behind hundreds of others; decoded on a
/// blocking thread; tried twice.
pub(super) async fn fetch_cover(url: &str, px: u32) -> Option<Pixels> {
    static SLOTS: tokio::sync::Semaphore = tokio::sync::Semaphore::const_new(8);
    let _slot = SLOTS.acquire().await.ok()?;
    for attempt in 0..2 {
        if attempt > 0 {
            tokio::time::sleep(Duration::from_millis(700)).await;
        }
        if let Ok(bytes) = fetch(url).await {
            return tokio::task::spawn_blocking(move || decode_square(&bytes, px)).await.ok().flatten();
        }
    }
    None
}

pub(super) fn covers_http() -> &'static reqwest::Client {
    static C: OnceLock<reqwest::Client> = OnceLock::new();
    C.get_or_init(|| reqwest::Client::builder().timeout(Duration::from_secs(15)).build().unwrap_or_default())
}

pub(super) async fn fetch(url: &str) -> anyhow::Result<Vec<u8>> {
    Ok(covers_http().get(url).send().await?.error_for_status()?.bytes().await?.to_vec())
}

/// A picture cut to a centered square and scaled to `px`, as RGBA.
pub(super) fn decode_square(bytes: &[u8], px: u32) -> Option<Pixels> {
    let img = image::load_from_memory(bytes).ok()?;
    let side = img.width().min(img.height());
    let square = img.crop_imm((img.width() - side) / 2, (img.height() - side) / 2, side, side);
    let sized = if side > px { square.resize_exact(px, px, image::imageops::FilterType::Triangle) } else { square };
    let rgba = sized.to_rgba8();
    Some((rgba.width(), rgba.height(), rgba.into_raw()))
}

pub(super) fn to_image((w, h, px): Pixels) -> Image {
    Image::from_rgba8(SharedPixelBuffer::<Rgba8Pixel>::clone_from_slice(&px, w, h))
}

pub(super) fn empty(img: &Image) -> bool {
    img.size().width == 0
}

/// Covers that came in go into the rows within 60 ms, all of them in one go: one look through
/// the rows for a batch, not one for each cover (hundreds came in at once and the window froze
/// in small steps while they did).
pub(super) fn fill_soon(st: &Shared) {
    if std::mem::replace(&mut st.borrow_mut().fill_due, true) {
        return;
    }
    let st = st.clone();
    slint::Timer::single_shot(Duration::from_millis(60), move || {
        st.borrow_mut().fill_due = false;
        let at = Instant::now();
        fill_covers(&st);
        slow("fill covers", at);
    });
}

/// A step that held the window's thread 6 ms or more goes into the log (at most one line a
/// second each): the stutters' trail.
pub(super) fn slow(what: &'static str, at: Instant) {
    thread_local! {
        static LAST: RefCell<HashMap<&'static str, Instant>> = RefCell::new(HashMap::new());
    }
    let took = at.elapsed();
    if took < Duration::from_millis(6) {
        return;
    }
    let due = LAST.with(|l| {
        let mut l = l.borrow_mut();
        let due = l.get(what).is_none_or(|t| t.elapsed() >= Duration::from_secs(1));
        if due {
            l.insert(what, Instant::now());
        }
        due
    });
    if due {
        log(&format!("slow: {what} {} ms", took.as_millis()));
    }
}

/// The open list's covers, for the rows on screen only (a list of 1,500 likes asked for all 1,500
/// at once, each answer then going over every row): ones already in go straight into their row.
pub(super) fn list_covers(s: &mut State) {
    let first = s.list_first.min(s.list.len());
    let end = (first + LIST_WINDOW).min(s.list.len());
    for i in first..end {
        let thumb = s.list[i].thumb.clone();
        let img = cover(s, thumb.as_ref(), ROW_PX);
        fill_song(&s.m.list, i, (!empty(&img)).then_some(img));
    }
}

/// Covers that came in go into the rows still waiting for them.
pub(super) fn fill_covers(st: &Shared) {
    let s = st.borrow();
    let covers = &s.covers;
    let get = |t: &Track, px: u32| t.thumb.as_ref().and_then(|u| covers.get(&rymplayer::api::thumb_sized(u, px)).cloned());
    let start = s.q.current.map_or(0, |c| c + 1);
    for (i, t) in s.q.songs.iter().skip(start).take(QUEUE_SHOWN).enumerate() {
        fill_song(&s.m.queue, i, get(t, ROW_PX));
    }
    let first = s.list_first.min(s.list.len());
    for (i, t) in s.list.iter().enumerate().skip(first).take(LIST_WINDOW) {
        fill_song(&s.m.list, i, get(t, ROW_PX));
    }
    for (i, t) in shown_results(&s).iter().enumerate() {
        fill_song(&s.m.results, i, get(t, ROW_PX));
    }
    list_window(&s);
    for (model, tracks) in [(&s.m.similar, &s.similar), (&s.m.same, &s.same)] {
        for (i, t) in tracks.iter().enumerate() {
            fill_card(model, i, get(t, CARD_PX));
        }
    }
    for (shelf, rows) in s.home_shelves.iter().enumerate() {
        if let Some(model) = s.m.home_cards.get(shelf) {
            for (i, &at) in rows.iter().enumerate() {
                if let Some(t) = s.home.get(at) {
                    fill_card(model, i, get(t, CARD_PX));
                }
            }
        }
    }
    if let Some(t) = s.liked_tracks.first() {
        fill_card(&s.m.playlists, 0, get(t, CARD_PX));
    }
    for (i, t) in s.jump.iter().enumerate() {
        fill_card(&s.m.jump, i, get(t, CARD_PX));
    }
    for (i, p) in s.playlists.iter().enumerate() {
        let img = p.thumb.as_ref().and_then(|u| covers.get(&rymplayer::api::thumb_sized(u, CARD_PX)).cloned());
        fill_card(&s.m.playlists, i + 2, img);
    }
}

pub(super) fn fill_song(model: &VecModel<Song>, i: usize, img: Option<Image>) {
    if let (Some(img), Some(mut row)) = (img, model.row_data(i))
        && empty(&row.cover)
    {
        row.cover = img;
        model.set_row_data(i, row);
    }
}

pub(super) fn fill_card(model: &VecModel<Card>, i: usize, img: Option<Image>) {
    if let (Some(img), Some(mut row)) = (img, model.row_data(i))
        && empty(&row.cover)
    {
        row.cover = img;
        model.set_row_data(i, row);
    }
}

pub(super) fn song_item(s: &mut State, key: String, t: &Track) -> Song {
    song_row(s, key, t, true)
}

/// A song's row; `ask_cover`: fetch its cover when it isn't in yet (else only a cover already in).
pub(super) fn song_row(s: &mut State, key: String, t: &Track, ask_cover: bool) -> Song {
    let playing = s.q.now().is_some_and(|n| n.video_id == t.video_id);
    Song {
        key: key.into(),
        title: t.title.clone().into(),
        artist: t.artist.clone().into(),
        cover: if ask_cover { cover(s, t.thumb.as_ref(), ROW_PX) } else { t.thumb.as_ref().and_then(|u| s.covers.get(&rymplayer::api::thumb_sized(u, ROW_PX)).cloned()).unwrap_or_default() },
        liked: s.liked.contains(&t.video_id),
        playing,
        video: rymplayer::api::found_as_video(&t.video_id),
        // How often it was played (an artist's top songs).
        why: rymplayer::api::plays_of(&t.video_id).map(|p| p.replace("plays", tr("plays")).replace("views", tr("views"))).unwrap_or_default().into(),
    }
}

/// The search's rows under the chosen filter.
pub(super) fn shown_results(s: &State) -> Vec<&Track> {
    s.results_shown.iter().filter_map(|&i| s.results.get(i)).collect()
}

pub(super) fn card_item(s: &mut State, key: String, t: &Track) -> Card {
    let sub = if t.link.is_some() && t.artist.is_empty() { t.album.clone() } else { t.artist.clone() };
    Card { key: key.into(), title: t.title.clone().into(), sub: sub.into(), cover: cover(s, t.thumb.as_ref(), CARD_PX) }
}
