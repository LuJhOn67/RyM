//! Preview Drop, focus, headphones.

use super::*;

/// Preview Drop: 15 seconds of a search result from its best part, on a player of its own (the
/// music playing pauses meanwhile and comes back after). The same button again stops it.
pub(super) fn preview(st: &Shared, key: &str) {
    let same = st.borrow().preview.as_ref().is_some_and(|p| p.0 == key);
    let waiting = with_app_get(st, |a| a.get_preview_key().to_string()).is_some_and(|k| k == key);
    stop_preview(st);
    if same || waiting {
        return;
    }
    let Some(t) = track_of(st, key) else { return };
    if t.video_id.is_empty() || rymplayer::local::is_local(&t.video_id) {
        return;
    }
    let id = {
        let mut s = st.borrow_mut();
        s.preview_req += 1;
        s.preview_req
    };
    with_app(st, |a| a.set_preview_key(key.into()));
    toast(st, tr("Preview: 15 seconds from the best part"));
    let (vid, length, key) = (t.video_id.clone(), parse_duration(&t.duration), key.to_string());
    post(async move {
        let (song, highlight) = tokio::join!(stream::open(vid.clone()), rymplayer::sponsorblock::highlight(&vid));
        Ev::Preview(id, key, song, core::preview_start(highlight, length))
    });
}

pub(super) fn preview_ready(st: &Shared, id: u64, key: String, song: anyhow::Result<stream::Playable>, at: f32) {
    if id != st.borrow().preview_req {
        return;
    }
    let volume = with_app_get(st, |a| a.get_volume()).unwrap_or(0.8);
    let started = song.and_then(|p| {
        let mut a = Audio::new()?;
        a.play(&p, None)?;
        a.seek(at);
        a.set_volume(volume);
        Ok(a)
    });
    match started {
        Ok(a) => {
            let mut s = st.borrow_mut();
            let playing = s.audio.as_ref().is_some_and(Audio::is_playing);
            if playing && let Some(main) = &s.audio {
                main.pause();
            }
            s.preview_paused = playing;
            s.preview = Some((key, a, Instant::now()));
        }
        Err(e) => {
            with_app(st, |a| a.set_preview_key(SharedString::new()));
            toast(st, &format!("{}: {e}", tr("Couldn't play the preview")));
        }
    }
}

/// The preview stops; the music it paused plays on.
pub(super) fn stop_preview(st: &Shared) {
    {
        let mut s = st.borrow_mut();
        s.preview_req += 1;
        if s.preview.take().is_some() && std::mem::take(&mut s.preview_paused)
            && let Some(a) = &s.audio
            && !a.is_playing()
        {
            a.toggle();
        }
        s.preview_paused = false;
    }
    with_app(st, |a| a.set_preview_key(SharedString::new()));
}

pub(super) fn preview_tick(st: &Shared) {
    let over = st.borrow().preview.as_ref().is_some_and(|(_, a, since)| since.elapsed().as_secs_f32() >= core::PREVIEW_SECS || a.finished());
    if over {
        stop_preview(st);
    }
}

/// The focus timer on or off: on, calm Lo-Fi plays with the rain look; off, the colors come back.
pub(super) fn toggle_focus(st: &Shared) {
    let part = st.borrow_mut().focus.toggle(Instant::now());
    // The rain look while focusing; the colors before it are kept (in the settings, should RyM
    // close meanwhile).
    let look = {
        let mut s = st.borrow_mut();
        if part.is_some() {
            if s.config.focus_palette.is_empty() {
                s.config.focus_palette = if s.config.palette.is_empty() { "-".into() } else { s.config.palette.clone() };
            }
            Some("Lo-Fi Rain".to_string())
        } else {
            match std::mem::take(&mut s.config.focus_palette).as_str() {
                "" => None,
                "-" => Some(String::new()),
                name => Some(name.to_string()),
            }
        }
    };
    if let Some(name) = look {
        set_colors(st, &name);
    }
    focus_level(st);
    if part.is_some() {
        toast(st, tr("Focus: 25 minutes of calm music, then a 5-minute break"));
        focus_music(st);
    } else {
        with_app(st, |a| a.set_focus_text(SharedString::new()));
        toast(st, tr("Focus timer stopped"));
    }
    fill_settings(st);
}

/// The focus music: calm Lo-Fi in place of the queue.
pub(super) fn focus_music(st: &Shared) {
    let Some(api) = st.borrow().api.clone() else { return };
    post(async move { Ev::FocusSongs(api.search(core::FOCUS_SEARCH.to_string()).await) });
}

/// The music's volume for the focus part (softer on a break).
pub(super) fn focus_level(st: &Shared) {
    let s = st.borrow();
    if s.sleep.is_none()
        && let Some(a) = &s.audio
    {
        a.set_fade(s.focus.level());
    }
}

pub(super) fn focus_tick(st: &Shared) {
    if !st.borrow().focus.on() {
        return;
    }
    let now = Instant::now();
    let moved = st.borrow_mut().focus.tick(now);
    if let Some(part) = moved {
        focus_level(st);
        let idle = !st.borrow().audio.as_ref().is_some_and(Audio::is_playing);
        match part {
            core::FocusPart::Break => toast(st, tr("Break: 5 minutes, the music softer")),
            core::FocusPart::Work => {
                toast(st, tr("Back to focus: 25 minutes"));
                if idle {
                    focus_music(st);
                }
            }
        }
        fill_settings(st);
    }
    let text = st.borrow().focus.left(now).map(|(p, left)| format!("{} · {}", tr(if p == core::FocusPart::Work { "Focus" } else { "Break" }), core::mm_ss(left)));
    let text: SharedString = text.unwrap_or_default().into();
    with_app(st, |a| {
        if a.get_focus_text() != text {
            a.set_focus_text(text);
        }
    });
}

/// Seconds since the last key press or mouse move anywhere on the computer (Windows; None elsewhere).
pub(super) fn idle_secs() -> Option<u64> {
    #[cfg(windows)]
    {
        #[repr(C)]
        struct LastInput {
            size: u32,
            time: u32,
        }
        #[link(name = "user32")]
        unsafe extern "system" {
            fn GetLastInputInfo(info: *mut LastInput) -> i32;
        }
        #[link(name = "kernel32")]
        unsafe extern "system" {
            fn GetTickCount() -> u32;
        }
        let mut info = LastInput { size: std::mem::size_of::<LastInput>() as u32, time: 0 };
        // SAFETY: plain Win32 calls with a struct of the size they expect.
        let (ok, now) = unsafe { (GetLastInputInfo(&mut info), GetTickCount()) };
        (ok != 0).then(|| u64::from(now.wrapping_sub(info.time)) / 1000)
    }
    #[cfg(not(windows))]
    None
}

/// Screen saver: idle long enough with music playing, the lyrics stage fills the screen; a key or
/// the mouse, and it goes (only the stage it opened).
pub(super) fn screen_saver(st: &Shared) {
    let (minutes, playing, on) = {
        let s = st.borrow();
        (s.config.screen_saver_min, s.audio.as_ref().is_some_and(Audio::is_playing), s.saver_on)
    };
    if minutes == 0 && !on {
        return;
    }
    let Some(idle) = idle_secs() else { return };
    if !on && playing && idle >= u64::from(minutes) * 60 {
        st.borrow_mut().saver_on = true;
        with_app(st, |a| a.set_stage(true));
    } else if on && idle < 2 {
        st.borrow_mut().saver_on = false;
        with_app(st, |a| a.set_stage(false));
    }
}

/// Headphones or Bluetooth just connected with nothing playing: ask what to play.
pub(super) fn watch_output(st: &Shared) {
    let ask = {
        let mut s = st.borrow_mut();
        let s = &mut *s;
        let playing = s.audio.as_ref().is_some_and(Audio::is_playing) || s.preview.is_some();
        let device = s.device_eq.device().map(str::to_string);
        s.output_watch.moved(device.as_deref(), playing, Instant::now()) && s.config.headphones_prompt
    };
    if !ask {
        return;
    }
    let last = st.borrow().q.now().map(|t| format!("{} · {}", t.title, t.artist));
    let text = match last {
        Some(song) => format!("{} ({song}), {}", tr("Go on with your last songs"), tr("or a Road Radio mix?")),
        None => tr("Go on with your last songs, or a Road Radio mix?").to_string(),
    };
    with_app(st, |a| {
        a.set_phones_text(text.into());
        a.set_phones_ask(true);
    });
}

/// Road Radio: a radio from one of your top songs (RaM points); a road-trip song without any.
pub(super) fn road_radio(st: &Shared) {
    let top = rymplayer::ram_points::top_tracks(10);
    if !top.is_empty() {
        let t = top[rymplayer::updates::now() as usize % top.len()].clone();
        toast(st, &format!("{}: {}", tr("Road Radio"), t.title));
        play_with_radio(st, t);
        return;
    }
    let Some(api) = st.borrow().api.clone() else { return };
    post(async move { Ev::RoadSongs(api.search("road trip songs".to_string()).await) });
}
