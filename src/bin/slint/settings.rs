//! Settings.

use super::*;

/// The plugins in use show their parts (video menu items, SoundCloud search).
pub(super) fn plugin_flags(st: &Shared) {
    let (video, sc) = {
        let s = st.borrow();
        (s.config.plugins.contains_key(rymplayer::plugins::VIDEO), s.config.plugins.contains_key(rymplayer::plugins::SOUNDCLOUD))
    };
    with_app(st, |a| {
        a.set_has_video(video);
        a.set_has_soundcloud(sc);
        if !sc {
            a.set_search_in(0);
        }
    });
}

pub(super) fn fill_settings(st: &Shared) {
    let s = st.borrow();
    let c = &s.config;
    let t = |x: &str| tr_any(x);
    let head = |title: &str| Setting { id: SharedString::new(), kind: 4, title: t(title).into(), about: SharedString::new(), on: false, value: SharedString::new() };
    let switch = |id: &str, title: &str, about: &str, on: bool| Setting { id: id.into(), kind: 0, title: t(title).into(), about: t(about).into(), on, value: SharedString::new() };
    let choice = |id: &str, title: &str, value: String| Setting { id: id.into(), kind: 1, title: t(title).into(), about: SharedString::new(), on: false, value: value.into() };
    let field = |id: &str, title: &str, about: &str, value: &str| Setting { id: id.into(), kind: 2, title: t(title).into(), about: t(about).into(), on: false, value: value.into() };
    let button = |id: &str, title: &str, about: String, label: &str| Setting { id: id.into(), kind: 3, title: t(title).into(), about: about.into(), on: false, value: t(label).into() };
    let sleep = match s.sleep {
        None => t("Off"),
        Some(Sleep::EndOfSong) => t("End of song"),
        Some(Sleep::At(when)) => format!("{} min", when.saturating_duration_since(Instant::now()).as_secs().div_ceil(60)),
    };
    let only = if c.only_kind.is_empty() { t("Every kind heard") } else { t(&c.only_kind) };
    let lastfm = if !c.lastfm_session.is_empty() {
        button("lastfm", "Last.fm", format!("{} {}", t("Connected as"), c.lastfm_user), "Disconnect")
    } else if s.lastfm_token.is_some() {
        button("lastfm", "Last.fm", t("Allow RyM on the Last.fm page that opened, then press here"), "Finish connecting")
    } else {
        button("lastfm", "Last.fm", t("Songs you play go into your Last.fm profile (needs an API key and secret from last.fm/api)"), "Connect")
    };
    let account = match (s.api.as_ref().is_some_and(Api::logged_in), s.account.as_ref()) {
        (true, a) => vec![
            button("sign-out", "Account", a.map_or_else(|| t("Signed in"), |a| format!("{} {}", a.name, a.handle)), "Sign out"),
            button("switch-account", "Another account", t("Sign out and sign in with a different Google account"), "Switch"),
        ],
        (false, _) => vec![button("sign-in", "Account", t("Sign in to see your liked songs and playlists"), "Sign in")],
    };
    let rows = vec![
        head("Look"),
        choice("theme", "Theme", THEMES[theme_slot(c.gui_theme)].0.to_string()),
        choice("palette", "Colors", if c.palette.is_empty() { t("The layout's own") } else { c.palette.clone() }),
        switch("aurora", "Liquid Aurora", "The cover's colors move behind everything with the bass", c.aurora),
        switch("vinyl", "Vinyl record", "The cover turns like a record: faster with Nightcore, slower with Slowed", c.vinyl),
        switch("less-motion", "Less motion", "No moving backgrounds, turning record or needles, and instant transitions", c.less_motion),
        choice("glass-blur", "Glass blur", format!("{}", c.glass_blur.round())),
        // Windows: its own glass (Mica / Acrylic) behind the window. Linux: the window goes
        // see-through and the desktop shows behind it (the compositor draws it).
        if cfg!(windows) {
            choice("window-glass", "Windows glass (after a restart)", t(["Off", "Mica", "Acrylic", "Clear, no blur"][c.window_glass.min(3) as usize]))
        } else {
            choice("window-glass", "See-through window", t(if c.window_glass > 0 { "On" } else { "Off" }))
        },
        choice("liquid-glass", "Liquid Glass", t(["Off", "Panels only", "Full glass"][c.liquid_glass.min(2) as usize])),
        switch("pure-glass", "Pure glass", "The glass and the background without the song's colors", c.pure_glass),
        choice("glass-strength", "Glass strength", format!("{}%", (c.glass_strength.clamp(0.3, 1.0) * 100.0).round() as u32)),
        choice("desktop-blur", "Background blur", if c.desktop_blur < 0.5 { t("Off") } else { format!("{} px", c.desktop_blur.round()) }),
        choice("see-amount", "See-through amount", format!("{}%", (c.see_amount.clamp(0.0, 1.0) * 100.0).round() as u32)),
        choice("seek-step", "Arrow keys skip", format!("{} s", c.seek_step)),
        choice("fps", "Animation frame rate", if c.fps_cap == 0 { t("As fast as the screen") } else { format!("{} FPS", c.fps_cap) }),
        switch("perf", "Performance monitor", "Frames a second, frame time and memory in a corner", c.perf_badge),
        switch("low-ram", "Use less RAM", "Draws on the processor in place of the graphics card and keeps fewer covers: less RAM, a little more CPU (after a restart)", c.low_ram),
        switch("lossless", "Prefer lossless (FLAC)", "Looks for the song as FLAC on the Internet Archive first (free and legal); YouTube when it isn't there", c.prefer_lossless),
        button("theme-export", "Export colors", t("Saves these colors as a .json file in Downloads"), "Export"),
        button("theme-import", "Import colors", t("A .json theme file (its path), or the JSON itself"), "Import"),
        choice("zoom", "App size", format!("{}%", (c.ui_zoom * 100.0).round())),
        switch("accent", "Accent from the cover", "The playing song's colors on the buttons and the wave", c.accent_from_cover),
        switch("expressive-light", "Light mode", "RyM Expressive in light colors, still from the cover", c.expressive_light),
        switch("visualizer", "Moving wave", "The wave under the song moves with the music", c.visualizer),
        switch("arabic", "العربية", "Arabic words, and the layout turned around (after a restart)", c.arabic),
        head("Sound"),
        switch("automix", "Smart Automix", "Songs blend like a DJ mix: on the fade-out, on the beat, without the basses clashing", c.automix),
        choice("crossfade", "Crossfade", format!("{} s", c.crossfade)),
        switch("skip-silence", "Skip silence", "Quiet starts and ends are skipped", c.skip_silence),
        switch("normalize", "Even loudness", "Every song about as loud (by YouTube's own measure when it has one)", c.normalize),
        switch("gapless", "Gapless", "With no crossfade, the next song starts the instant this one ends", c.gapless),
        switch("sponsorblock", "Skip non-music parts", "SponsorBlock: a music video's intro, talk and outro are skipped", c.sponsorblock),
        switch("vocals-off", "Remove vocals (karaoke)", "The voice taken out (it sits in the middle of the stereo); the music stays", c.vocals_off),
        choice("eq", "Equalizer", t(c.eq_name())),
        field("autoeq", "Headphones (AutoEq)", "Type your headphones' model (like WH-1000XM4) and press Enter: the equalizer is set from AutoEq's measurement", &c.autoeq_name),
        choice("mode", "Speed", t(c.mode_name())),
        choice("sleep", "Sleep timer", sleep),
        choice("saver", "Screen saver", if c.screen_saver_min == 0 { t("Off") } else { format!("{} {}", c.screen_saver_min, t("min idle")) }),
        head("On this device"),
        field("local-folders", "Other music folders", "Besides your Music folder; separate them with ;", &c.local_folders.join("; ")),
        button("local-add", "Add a folder", t("Pick a folder with songs; it joins the list above"), "Add"),
        head("Lyrics"),
        choice("lyrics-size", "Lyrics size", format!("{} px", c.lyrics_font)),
        // In Arabic every song not in Arabic gets Arabic under its lines; in English, Japanese songs get English.
        switch(
            "translate",
            "Translate lyrics",
            if c.arabic { "Arabic in small letters under each line of songs in other languages (also the Translation button above the lyrics)" } else { "English under each Japanese line" },
            c.lyrics_translation,
        ),
        switch("romaji", "Romaji", "Japanese lines in Latin letters under them", c.romaji),
        switch("float", "Floating lyrics", "The sung line in a small window above the others", c.lyrics_overlay),
        choice("app-icon", "App icon", match icon_slot(c.gui_icon.as_deref()) {
            Some(i) => t(APP_ICONS[i].1),
            None => c.gui_icon.as_deref().and_then(|p| std::path::Path::new(p).file_name()).map_or_else(String::new, |n| n.to_string_lossy().into_owned()),
        }),
        button("app-icon-file", "Your own picture", t("A picture from this PC as the app's icon"), "Choose"),
        switch("desk-widget", "Desktop widget", "Now playing and what's next on the wallpaper, under the windows", c.desk_widget),
        choice("desk-style", "Widget look", t(if c.desk_cd_only { "CD only" } else { "CD and list" })),
        choice("desk-size", "Widget size", format!("{} px", c.desk_size.clamp(120, 480))),
        choice("desk-side", "Widget side", t(if c.desk_side == "left" { "Left" } else { "Right" })),
        head("Suggestions (RaM points)"),
        choice("only-kind", "Only this kind", only),
        choice("discovery", "Familiar or new", rymplayer::ram_points::discovery_label(c.discovery)),
        button("ram-reset-all", "Reset all points", ram_summary(), "Reset all"),
        button("ram-reset-neg", "Reset negative points only", t("Skipped songs come back; your favorites stay"), "Reset"),
        button("ram-export", "Save points to a file", t("Your RaM points as a file: keep it, or open it in RyM on another device"), "Save"),
        button("ram-import", "Add points from a file", t("A RaM points file from RyM (PC or phone): for each song the newer play wins"), "Open"),
        field("ram-reset-date", "Reset on a date", "Like 2026-12-31; empty: no date. On that day all points go back to 0", &c.ram_reset_date),
        switch("ram-weekly", "Weekly reset", "Every 7 days all points go back to 0 (off unless you turn it on)", c.ram_weekly_reset),
        head("Alarm"),
        switch("alarm", "Alarm", "Music starts at this time (RyM has to be open)", c.alarm_on),
        field("alarm-time", "Time", "Like 07:30", &c.alarm_time),
        head("Focus timer"),
        button("focus", "Focus timer", match s.focus.left(Instant::now()) {
            Some((p, left)) => format!("{} · {} {}", t(if p == core::FocusPart::Work { "Focus" } else { "Break" }), core::mm_ss(left), t("left")),
            None => t("25 minutes of calm music with the rain look, then a 5-minute break with the music softer"),
        }, if s.focus.on() { "Stop" } else { "Start" }),
        head("Devices"),
        switch("headphones", "Ask when headphones connect", "Headphones or Bluetooth with nothing playing: go on with your last songs, or a Road Radio mix", c.headphones_prompt),
        button("mix-tastes", "Mix Tastes", t("Your top songs and the phone's (RaM points), mixed into one queue · same Wi-Fi and account"), "Mix"),
        switch("seamless", "Seamless Music", "Music playing on your phone (same account, same Wi-Fi) moves here when this app is idle", c.cross_ears),
        button("link-address", "This PC's address", match rymplayer::link::lan_ipv4() {
            Some(ip) => format!("{ip} · {}", t("Phone on another Wi-Fi or router: type it on the phone, Settings > Devices > PC address")),
            None => t("Not on a network"),
        }, "Copy"),
        switch("link-auto", "Take over from the phone by itself", "Off: RyM asks first", c.link_auto),
        switch("announce", "Tell the phone what plays here", "Open RyM on your phone and it takes the music from here", c.link_announce),
        switch("remote", "Remote from the phone", "Your phone can play, pause, skip, seek and set the volume here, and play along in step", c.remote_control),
        head("Playback and downloads"),
        choice("source", "Audio source", t(c.source.label())),
        choice("quality", "Download quality", t(if c.download_best { "Best (yt-dlp)" } else { "Fast" })),
        choice("connections", "Download connections", c.download_connections.to_string()),
        choice("button-size", "Button size", t(match (c.button_size * 10.0).round() as i32 { 14 => "Biggest", 12 => "Bigger", _ => "Normal" })),
        choice("volume-max", "Volume up to", format!("{}%", (c.volume_max.clamp(1.0, 3.0) * 100.0).round())),
        choice("talk-speed", "Long talks' speed", format!("{}×", c.talk_speed)),
        choice("liked-limit", "Liked songs to load", c.liked_limit.to_string()),
        choice("cache", "Keep played songs up to", if c.cache_limit_gb == 0 { t("No limit") } else { format!("{} GB", c.cache_limit_gb) }),
        button("cache-clear", "Clear cache", format!("{}: {}", t("Played songs kept on this PC"), stream::size_text(stream::cache_size())), "Clear"),
        button("innertube", "YouTube's ways", {
            let r = rymplayer::innertube::report();
            if r.is_empty() { t("How each way of asking YouTube did (after a few songs)") } else { r }
        }, "Refresh"),
        head("Discord"),
        switch("discord", "Show on Discord", "What you play on your Discord profile; it works as it is, or put your own application id below", c.discord),
        field("discord-id", "Application id", "", &c.discord_app_id),
        switch("hub-share", "Share what I play in RyM huB", "Each song you play shows in the now-playing room of RyM huB, RyM's Discord server", c.hub_share),
        field("hub-name", "Name shown there", "Empty: no name, just the song", &c.hub_name),
        field("hub-code", "Link code", if c.hub_key.is_empty() { "From /link in RyM huB, then press Enter: each song you play then earns listening XP and levels" } else { "Linked" }, ""),
        head("Last.fm"),
        field("lastfm-key", "API key", "", &c.lastfm_key),
        field("lastfm-secret", "Shared secret", "", &c.lastfm_secret),
        lastfm,
        head("AI (smarter RaM points)"),
        choice("ai-provider", "AI", t(rymplayer::ai::Provider::from_name(&c.ai_provider).name())),
        field("ai-key", "API key", rymplayer::ai::Provider::from_name(&c.ai_provider).key_from(), if rymplayer::secret::read_named(rymplayer::ai::KEY_NAME).is_some() { "••••••••" } else { "" }),
        choice("ai-model", "Model", {
            let p = rymplayer::ai::Provider::from_name(&c.ai_provider);
            if c.ai_model.is_empty() {
                let now = rymplayer::ai::auto_model(p).unwrap_or_else(|| p.default_model().to_string());
                format!("{} ({})", t("Automatic"), if now.is_empty() { "?".into() } else { now })
            } else {
                c.ai_model.clone()
            }
        }),
        field("ai-model-typed", "Model name (Custom only)", "Empty: automatic", &c.ai_model),
        field("ai-base", "Address (Custom only)", "Like http://localhost:1234/v1", &c.ai_base),
        switch("ai-kinds", "Tell the kinds apart", "Artists RaM points doesn't know: the AI says songs, Husseini, Quran, nasheeds or talks (your own word still wins)", c.ai_kinds),
        switch("ai-upnext", "Order Up next", "The songs RaM points picked, in the order that fits what's playing", c.ai_up_next),
        switch("ai-picks", "AI picks on the home page", "A shelf of songs for your taste (asked every 12 hours)", c.ai_picks),
        button("ai-test", "Test the AI", {
            let shown = if s.ai_text.is_empty() { rymplayer::ai::status() } else { s.ai_text.clone() };
            let n = rymplayer::ram_points::ai_kind_count();
            let about = t("What's sent: song titles and artists only");
            match (shown.is_empty(), n) {
                (true, 0) => about,
                (true, n) => format!("{about} · {}: {n}", t("Artists sorted by the AI")),
                (false, 0) => shown,
                (false, n) => format!("{shown} · {}: {n}", t("Artists sorted by the AI")),
            }
        }, "Test"),
        button("ai-best", "Find the cheapest model that works", t("Tries the cheapest models on RyM's own questions and keeps the best for Automatic (about 3 questions a model)"), "Find"),
        button("ai-taste", "Describe my taste", if s.taste_text.is_empty() { t("What RaM points learned about you, in a few sentences (one question; artists' names only are sent)") } else { s.taste_text.clone() }, "Describe"),
        field("ai-taste-fix", "Correct it", "Like: less Metallica, more Kadim (fewer or more of them in Up next and For you)", ""),
        head("Network & Parsers"),
        choice("engine", "Song finder", t(rymplayer::ytmusicapi::Engine::from_index(c.music_engine).label())),
        button("parsers", "Update parsers", {
            let mut text = if s.parsers_text.is_empty() { s.parsers_status.clone() } else { s.parsers_text.clone() };
            if let Some(why) = rymplayer::ytmusicapi::last_failure() {
                text = format!("{text} · {}: {why}", t("Last fallback"));
            }
            if text.is_empty() { t("yt-dlp and ytmusicapi to their newest, saved answers cleared") } else { text }
        }, "Update"),
        button("bgutil", "PO Token helper (bgutil)", if s.bgutil_text.is_empty() { rymplayer::bgutil::status() } else { s.bgutil_text.clone() }, if rymplayer::bgutil::installed() { "Update" } else { "Install" }),
        head("yt-dlp"),
        switch("ytdlp-auto", "Update by itself", "Once a week, when RyM opens", c.ytdlp_auto_update),
        switch("ytdlp-nightly", "Nightly builds", "The newest yt-dlp every day (fixes come sooner)", c.ytdlp_nightly),
        button("ytdlp", "Update yt-dlp", if s.ytdlp_text.is_empty() { s.ytdlp_status.clone() } else { format!("{} · {}", s.ytdlp_text, s.ytdlp_status) }, "Update"),
        head("Window"),
        choice("close", "When closing the window", t(match c.close_action.as_str() {
            "tray" => "Keep in background",
            "quit" => "Close RyM",
            _ => "Ask",
        })),
        head("Plugins"),
        head("Updates"),
        switch("auto-update", "Check for updates", "Every 12 hours", c.auto_update_check),
        switch("beta", "Beta updates", "Pre-releases too", c.beta_updates),
        button("check", "Check now", s.update_text.clone(), "Check"),
        head("Community"),
        button("join-discord", "Join the Discord", t("RyM huB: news, help, and songs to share, in Arabic and English"), "Open"),
        button("open-github", "RyM on GitHub", t("The code, releases and bug reports"), "Open"),
    ];
    let mut rows = rows;
    // Only a see-through window has backgrounds to take away.
    if c.window_glass == 0 && c.liquid_glass < 2 {
        rows.retain(|r| r.id != "see-amount");
    }
    // Only "Clear, no blur" on Windows draws its own blur.
    if !cfg!(windows) || c.window_glass != 3 {
        rows.retain(|r| r.id != "desktop-blur");
    }
    rows.splice(0..0, std::iter::once(head("Account")).chain(account));
    // Linux: RyM's own glass title bar, or the desktop's (after a restart).
    if cfg!(target_os = "linux") {
        let at = rows.iter().position(|r| r.id == "window-glass").map_or(rows.len(), |i| i + 1);
        rows.insert(at, switch("own-titlebar", "RyM's own title bar", "Glass with Liquid Glass, in place of the desktop's (after a restart)", c.own_titlebar));
    }
    if !c.hub_key.is_empty() {
        let at = rows.iter().position(|r| r.id == "hub-code").map_or(rows.len(), |i| i + 1);
        rows.insert(at, button("hub-unlink", "Unlink", t("Songs stop earning XP here; your XP stays"), "Unlink"));
    }
    if rymplayer::vlc::find().is_some() {
        let at = rows.iter().position(|r| r.id == "connections").map_or(rows.len(), |i| i + 1);
        rows.insert(at, switch("vlc", "Play songs in VLC", "Each song opens in VLC", c.play_in_vlc));
    }
    // Shortcuts: one row each; its button waits for the new key.
    if let Some(at) = rows.iter().position(|r| r.kind == 4 && r.title == tr_any("Updates")) {
        let mut keys = vec![head("Shortcuts")];
        for a in rymplayer::shortcuts::ACTIONS {
            let waiting = s.key_for == Some(a.id);
            let about = if waiting { t("Press the new key (Esc: leave it)") } else { String::new() };
            let value = if waiting { "…".to_string() } else { rymplayer::shortcuts::label(&rymplayer::shortcuts::key_of(&c.shortcuts, a.id)) };
            keys.push(button(&format!("key:{}", a.id), a.name, about, &value));
        }
        keys.push(button("keys-reset", "Default shortcuts", t("Every shortcut back to how it came"), "Reset"));
        for (i, row) in keys.into_iter().enumerate() {
            rows.insert(at + i, row);
        }
    }
    if let Some(at) = rows.iter().position(|r| r.kind == 4 && r.title == tr_any("Plugins")) {
        let mut extra: Vec<Setting> = s
            .store
            .iter()
            .map(|p| Setting { id: format!("plugin:{}", p.id).into(), kind: 0, title: p.name().into(), about: p.description().into(), on: c.plugins.contains_key(&p.id), value: SharedString::new() })
            .collect();
        if c.plugins.contains_key(rymplayer::plugins::VIDEO) {
            extra.push(button("link-dl", "Download from a link", tr_any("Video or sound from YouTube or any site"), "Download"));
            extra.push(button("link-audio", "Sound only from a link", tr_any("Saves just the sound, to Music/RymPlayer"), "Download"));
        }
        for (i, row) in extra.into_iter().enumerate() {
            rows.insert(at + 1 + i, row);
        }
    }
    s.m.settings.set_vec(rows);
}

pub(super) fn set_toggle(st: &Shared, id: &str, on: bool) {
    {
        let mut s = st.borrow_mut();
        let c = &mut s.config;
        match id {
            "accent" => c.accent_from_cover = on,
            "expressive-light" => c.expressive_light = on,
            "aurora" => c.aurora = on,
            "pure-glass" => c.pure_glass = on,
            "perf" => c.perf_badge = on,
            "low-ram" => c.low_ram = on,
            "lossless" => {
                c.prefer_lossless = on;
                stream::prefer_lossless(on);
            }
            // Turned on only after the warning (see `ask_weekly_reset`).
            "ram-weekly" if !on => c.ram_weekly_reset = false,
            "ram-weekly" => {}
            "vinyl" => c.vinyl = on,
            "less-motion" => c.less_motion = on,
            "visualizer" => c.visualizer = on,
            "arabic" => c.arabic = on,
            "automix" => c.automix = on,
            "skip-silence" => c.skip_silence = on,
            "normalize" => c.normalize = on,
            "karaoke" => c.karaoke = on,
            "translate" => c.lyrics_translation = on,
            "own-titlebar" => c.own_titlebar = on,
            "romaji" => c.romaji = on,
            "float" => c.lyrics_overlay = on,
            "desk-widget" => c.desk_widget = on,
            "alarm" => c.alarm_on = on,
            "seamless" => c.cross_ears = on,
            "announce" => c.link_announce = on,
            "link-auto" => c.link_auto = on,
            "hub-share" => c.hub_share = on,
            "ai-kinds" => c.ai_kinds = on,
            "ai-upnext" => c.ai_up_next = on,
            "ai-picks" => {
                c.ai_picks = on;
                rymplayer::ai::forget_picks();
            }
            "headphones" => c.headphones_prompt = on,
            "remote" => c.remote_control = on,
            "gapless" => c.gapless = on,
            "sponsorblock" => c.sponsorblock = on,
            "vocals-off" => c.vocals_off = on,
            "ytdlp-auto" => c.ytdlp_auto_update = on,
            "vlc" => c.play_in_vlc = on,
            p if p.starts_with("plugin:") => {
                let pid = &p[7..];
                if on {
                    let version = s.store.iter().find(|x| x.id == pid).map(|x| x.version.clone()).unwrap_or_default();
                    s.config.plugins.insert(pid.to_string(), version);
                } else {
                    s.config.plugins.remove(pid);
                }
            }
            "discord" => c.discord = on,
            "ytdlp-nightly" => c.ytdlp_nightly = on,
            "auto-update" => c.auto_update_check = on,
            "beta" => c.beta_updates = on,
            _ => {}
        }
        rymplayer::fx::set(s.config.fx());
        s.config.save();
        if let Ok(mut p) = s.link.lock() {
            p.enabled = s.config.link_announce;
        }
        if let Some(ui) = s.ui.upgrade() {
            ui.global::<App>().set_karaoke(s.config.karaoke);
            if id == "accent" && !on {
                ui.global::<Theme>().set_cover_accent(false);
            }
            if id == "expressive-light" {
                let theme = ui.global::<Theme>();
                expressive_colors(&theme, theme.get_cover_color(), on);
            }
        }
    }
    match id {
        "arabic" => toast(st, if on { "أعد تشغيل RyM لتغيير اللغة" } else { "Restart RyM to change the language" }),
        "low-ram" => toast(st, tr("Restart RyM to apply")),
        "float" => show_float(st, on),
        "desk-widget" => show_desk(st, on),
        "accent" if on => {
            st.borrow_mut().art_for.clear();
            show_now(st);
        }
        "discord" if !on => rymplayer::discord::show("", rymplayer::discord::Show::Off),
        "ram-weekly" if on => ask_weekly_reset(st),
        "pure-glass" => {
            if let Some(ui) = st.borrow().ui.upgrade() {
                ui.global::<Theme>().set_pure_glass(on);
            }
        }
        "aurora" => {
            if let Some(ui) = st.borrow().ui.upgrade() {
                ui.global::<Theme>().set_aurora(on);
                ui.global::<Theme>().set_energy(0.0);
            }
        }
        "vinyl" => {
            if let Some(ui) = st.borrow().ui.upgrade() {
                ui.global::<Theme>().set_vinyl(on);
            }
        }
        "less-motion" => {
            if let Some(ui) = st.borrow().ui.upgrade() {
                ui.global::<Ui>().set_calm(on);
                // Still where the motion stopped: the pulse and the needles at rest.
                let t = ui.global::<Theme>();
                t.set_energy(0.0);
                t.set_vu_l(0.0);
                t.set_vu_r(0.0);
            }
            animations(st);
        }
        "romaji" | "translate" => {
            let l = st.borrow().lyrics.clone();
            show_lyrics(st, l);
        }
        "visualizer" if !on => {
            st.borrow_mut().wave_live = false;
            let id = st.borrow().q.now().map(|t| t.video_id.clone()).unwrap_or_default();
            with_app(st, |a| a.set_wave(ModelRc::from(Rc::new(VecModel::from(wave_for(&id))))));
        }
        _ => {}
    }
    fill_settings(st);
}

/// One of the settings' "< value >" rows moved by `step`.
pub(super) fn choose(st: &Shared, id: &str, step: i32) {
    let cycle = |i: usize, n: usize| (i as i32 + step).rem_euclid(n as i32) as usize;
    match id {
        "theme" => {
            let next = cycle(theme_slot(st.borrow().config.gui_theme), THEMES.len());
            set_theme(st, next);
            return;
        }
        "palette" => {
            // The layout's own colors, the built-in themes, then the imported one (if any).
            let mut names = vec![String::new()];
            names.extend(rymplayer::themes::presets().into_iter().map(|t| t.name));
            if st.borrow().config.custom_theme.is_some() {
                names.push("Custom".into());
            }
            let at = names.iter().position(|n| *n == st.borrow().config.palette).unwrap_or(0);
            let name = names[cycle(at, names.len())].clone();
            set_colors(st, &name);
            return;
        }
        "saver" => {
            const STEPS: [u32; 5] = [0, 3, 5, 10, 15];
            let mut s = st.borrow_mut();
            let at = STEPS.iter().position(|m| *m == s.config.screen_saver_min).unwrap_or(0);
            s.config.screen_saver_min = STEPS[cycle(at, STEPS.len())];
            s.config.save();
        }
        "seek-step" => {
            const STEPS: [u32; 4] = [5, 10, 15, 30];
            let mut s = st.borrow_mut();
            let at = STEPS.iter().position(|f| *f == s.config.seek_step).unwrap_or(0);
            s.config.seek_step = STEPS[cycle(at, STEPS.len())];
            s.config.save();
        }
        "window-glass" => {
            {
                let mut s = st.borrow_mut();
                // Linux has one kind: off and on.
                s.config.window_glass = if cfg!(windows) { cycle(s.config.window_glass.min(3) as usize, 4) as u8 } else if s.config.window_glass > 0 { 0 } else { 2 };
                s.config.save();
            }
            apply_glass(st);
        }
        "liquid-glass" => {
            {
                let mut s = st.borrow_mut();
                s.config.liquid_glass = cycle(s.config.liquid_glass.min(2) as usize, 3) as u8;
                s.config.save();
            }
            apply_glass(st);
        }
        "desktop-blur" => {
            {
                let mut s = st.borrow_mut();
                let steps: [f32; 8] = [0.0, 1.0, 2.0, 4.0, 6.0, 10.0, 16.0, 24.0];
                let at = steps.iter().position(|v| *v >= s.config.desktop_blur - 0.01).unwrap_or(0);
                s.config.desktop_blur = steps[cycle(at, steps.len())];
                s.config.save();
            }
            apply_glass(st);
        }
        "see-amount" => {
            {
                let mut s = st.borrow_mut();
                let steps: [f32; 11] = [0.0, 0.1, 0.2, 0.3, 0.4, 0.5, 0.6, 0.7, 0.8, 0.9, 1.0];
                let at = steps.iter().position(|v| *v >= s.config.see_amount - 0.01).unwrap_or(0);
                s.config.see_amount = steps[cycle(at, steps.len())];
                s.config.save();
            }
            apply_glass(st);
        }
        "glass-strength" => {
            {
                let mut s = st.borrow_mut();
                let steps: [f32; 8] = [0.3, 0.4, 0.5, 0.6, 0.7, 0.8, 0.9, 1.0];
                let at = steps.iter().position(|v| (*v - s.config.glass_strength).abs() < 0.05).unwrap_or(3);
                s.config.glass_strength = steps[cycle(at, steps.len())];
                s.config.save();
            }
            apply_glass(st);
        }
        "fps" => {
            const STEPS: [u32; 7] = [24, 30, 60, 120, 144, 240, 0];
            let mut s = st.borrow_mut();
            let at = STEPS.iter().position(|f| *f == s.config.fps_cap).unwrap_or(2);
            s.config.fps_cap = STEPS[cycle(at, STEPS.len())];
            s.config.save();
        }
        "glass-blur" => {
            {
                let mut s = st.borrow_mut();
                s.config.glass_blur = (s.config.glass_blur + step as f32).clamp(2.0, 20.0);
                s.config.save();
                // The cover is blurred again.
                s.art_for.clear();
            }
            show_now(st);
        }
        "zoom" => {
            let z = st.borrow().config.ui_zoom + step as f32 * 0.05;
            set_zoom(st, z);
        }
        "sleep" => {
            let s = st.borrow().sleep;
            let at = match s {
                None => 0,
                Some(Sleep::EndOfSong) => SLEEP_CHOICES.len() - 1,
                Some(Sleep::At(when)) => {
                    let mins = when.saturating_duration_since(Instant::now()).as_secs() / 60;
                    SLEEP_CHOICES.iter().position(|m| *m as u64 >= mins).unwrap_or(1)
                }
            };
            let next = cycle(at, SLEEP_CHOICES.len());
            let mut s = st.borrow_mut();
            s.sleep = match SLEEP_CHOICES[next] {
                0 => None,
                u32::MAX => Some(Sleep::EndOfSong),
                m => Some(Sleep::At(Instant::now() + Duration::from_secs(m as u64 * 60))),
            };
            if s.sleep.is_none() && let Some(a) = &s.audio {
                a.set_fade(1.0);
            }
        }
        "close" => {
            let names = ["ask", "tray", "quit"];
            let mut s = st.borrow_mut();
            let at = names.iter().position(|n| *n == s.config.close_action).unwrap_or(0);
            s.config.close_action = names[cycle(at, names.len())].to_string();
            s.config.save();
        }
        "ai-provider" => {
            let all = rymplayer::ai::Provider::ALL;
            let mut s = st.borrow_mut();
            let at = all.iter().position(|p| *p == rymplayer::ai::Provider::from_name(&s.config.ai_provider)).unwrap_or(0);
            s.config.ai_provider = all[cycle(at, all.len())].name().to_string();
            // Another provider's model name doesn't fit this one.
            s.config.ai_model.clear();
            s.ai_models.clear();
            s.ai_text.clear();
            s.config.save();
            rymplayer::ai::forget_picks();
        }
        "ai-model" => {
            // Automatic, then each of the provider's models (read the first time).
            if st.borrow().ai_models.is_empty() {
                let Some(s) = rymplayer::ai::settings() else {
                    st.borrow_mut().ai_text = tr("Pick an AI and paste its key first").into();
                    fill_settings(st);
                    return;
                };
                st.borrow_mut().ai_text = tr("Asking…").into();
                fill_settings(st);
                post(async move { Ev::AiModels(rymplayer::ai::models(&s).await) });
                return;
            }
            let mut s = st.borrow_mut();
            let all: Vec<String> = std::iter::once(String::new()).chain(s.ai_models.iter().cloned()).collect();
            let at = all.iter().position(|m| *m == s.config.ai_model).unwrap_or(0);
            s.config.ai_model = all[cycle(at, all.len())].clone();
            s.config.save();
        }
        "engine" => {
            let mut s = st.borrow_mut();
            s.config.music_engine = cycle(s.config.music_engine as usize, 3) as u8;
            rymplayer::ytmusicapi::use_engine(rymplayer::ytmusicapi::Engine::from_index(s.config.music_engine));
            s.config.save();
        }
        "source" => {
            let mut s = st.borrow_mut();
            s.config.source = s.config.source.next();
            stream::use_source(s.config.source);
            s.config.save();
        }
        "quality" => {
            let mut s = st.borrow_mut();
            s.config.download_best = !s.config.download_best;
            stream::download_best(s.config.download_best);
            s.config.save();
        }
        "app-icon" => {
            // Freak, Pear, RyM logo (a picture of your own comes back to the first).
            let next = {
                let s = st.borrow();
                let at = icon_slot(s.config.gui_icon.as_deref()).map_or(0, |i| cycle(i, APP_ICONS.len()));
                if icon_slot(s.config.gui_icon.as_deref()).is_none() { 0 } else { at }
            };
            let id = (next > 0).then(|| APP_ICONS[next].0.to_string());
            if let Some(ui) = st.borrow().ui.upgrade() {
                set_app_icon(&ui, id.as_deref().or(Some(APP_ICONS[0].0)));
            }
            desktop_icon(id.as_deref(), true);
            {
                let mut s = st.borrow_mut();
                s.config.gui_icon = id;
                s.config.save();
            }
            toast(st, &format!("{}: {}", tr("App icon"), tr_any(APP_ICONS[next].1)));
        }
        "desk-style" | "desk-size" | "desk-side" => {
            {
                let mut s = st.borrow_mut();
                let c = &mut s.config;
                match id {
                    "desk-style" => c.desk_cd_only = !c.desk_cd_only,
                    "desk-side" => c.desk_side = if c.desk_side == "left" { "right".into() } else { "left".into() },
                    _ => {
                        const SIZES: [u32; 5] = [160, 220, 280, 340, 420];
                        let at = SIZES.iter().position(|v| *v == c.desk_size).unwrap_or(1);
                        c.desk_size = SIZES[cycle(at, SIZES.len())];
                    }
                }
                c.save();
            }
            desk_changed(st);
        }
        "button-size" => {
            const SIZES: [f32; 3] = [1.0, 1.2, 1.4];
            let size = {
                let mut s = st.borrow_mut();
                let at = SIZES.iter().position(|v| (*v - s.config.button_size).abs() < 0.01).unwrap_or(0);
                s.config.button_size = SIZES[cycle(at, SIZES.len())];
                s.config.save();
                s.config.button_size
            };
            if let Some(ui) = st.borrow().ui.upgrade() {
                ui.global::<Ui>().set_button(size);
            }
        }
        "volume-max" => {
            const MAX: [f32; 4] = [1.0, 1.5, 2.0, 3.0];
            let (max, vol) = {
                let mut s = st.borrow_mut();
                let at = MAX.iter().position(|m| (*m - s.config.volume_max).abs() < 0.01).unwrap_or(0);
                s.config.volume_max = MAX[cycle(at, MAX.len())];
                s.config.save();
                (s.config.volume_max, s.audio.as_ref().map(|a| a.volume()))
            };
            with_app(st, |a| a.set_volume_max(max));
            // Back under the new top, if it was above it.
            if let Some(v) = vol.filter(|v| *v > max) {
                with_app(st, |a| a.invoke_set_volume(v));
            }
        }
        "talk-speed" => {
            let mut s = st.borrow_mut();
            let at = rymplayer::talk_place::SPEEDS.iter().position(|v| (*v - s.config.talk_speed).abs() < 0.01).unwrap_or(0);
            s.config.talk_speed = rymplayer::talk_place::SPEEDS[cycle(at, rymplayer::talk_place::SPEEDS.len())];
            s.config.save();
            let talk = s.audio.as_ref().and_then(|a| a.duration()).is_some_and(rymplayer::talk_place::is_long);
            if talk && let Some(a) = &s.audio {
                a.set_speed(s.config.talk_speed);
            }
        }
        "liked-limit" => {
            const COUNTS: [usize; 6] = [1_000, 5_000, 10_000, 25_000, 50_000, 100_000];
            let mut s = st.borrow_mut();
            let at = COUNTS.iter().position(|n| *n == s.config.liked_limit).unwrap_or(4);
            s.config.liked_limit = COUNTS[cycle(at, COUNTS.len())];
            s.config.save();
        }
        "cache" => {
            const SIZES: [u32; 7] = [0, 1, 2, 5, 10, 20, 50];
            let (limit, keep) = {
                let mut s = st.borrow_mut();
                let at = SIZES.iter().position(|g| *g == s.config.cache_limit_gb).unwrap_or(3);
                s.config.cache_limit_gb = SIZES[cycle(at, SIZES.len())];
                s.config.save();
                (s.config.cache_limit_gb, s.q.now().map(|t| t.video_id.clone()).unwrap_or_default())
            };
            trim_cache(limit, keep);
        }
        "connections" => {
            let mut s = st.borrow_mut();
            s.config.download_connections = (s.config.download_connections as i32 + step).clamp(1, 16) as u8;
            stream::download_parallel(s.config.download_connections, s.config.download_piece_mb);
            s.config.save();
        }
        "discovery" => {
            let mut s = st.borrow_mut();
            s.config.discovery = (s.config.discovery as i32 + step).clamp(0, 5) as u8;
            rymplayer::ram_points::set_discovery(s.config.discovery);
            s.config.save();
        }
        "only-kind" => {
            let names: Vec<&str> = std::iter::once("").chain(rymplayer::ram_points::Kind::ALL.iter().map(|k| k.name())).collect();
            let mut s = st.borrow_mut();
            let at = names.iter().position(|n| *n == s.config.only_kind).unwrap_or(0);
            s.config.only_kind = names[cycle(at, names.len())].to_string();
            s.config.save();
            drop(s);
            // For you is made again for it (it kept the old page, every kind, for half an hour): a
            // moment after the last click, so going through the kinds asks once.
            KIND_CLICK.with(|c| c.set(c.get() + 1));
            let click = KIND_CLICK.with(std::cell::Cell::get);
            let st = st.clone();
            slint::Timer::single_shot(Duration::from_millis(1200), move || {
                if KIND_CLICK.with(std::cell::Cell::get) == click {
                    refresh_home(&st);
                }
            });
        }
        _ => {
            let mut s = st.borrow_mut();
            let c = &mut s.config;
            match id {
                "crossfade" => c.crossfade = (c.crossfade as i32 + step).clamp(0, 12) as u8,
                "lyrics-size" => c.lyrics_font = (c.lyrics_font as i32 + step).clamp(14, 48) as u8,
                "eq" => c.eq_preset = cycle(c.eq_preset, rymplayer::fx::PRESETS.len()),
                "mode" => {
                    let names: Vec<&str> = rymplayer::fx::MODES.iter().map(|m| m.0).collect();
                    let at = names.iter().position(|n| *n == c.mode_name()).unwrap_or(0);
                    c.set_mode(names[cycle(at, names.len())]);
                }
                _ => {}
            }
            rymplayer::fx::set(s.config.fx());
            if let Some(a) = &s.audio {
                a.set_speed(s.config.speed);
            }
            // The EQ changed by hand: it's this output device's from now on.
            if id == "eq" {
                let s = &mut *s;
                s.device_eq.changed(&mut s.config);
            }
            s.config.save();
            let speed_row = id == "mode";
            let size = s.config.lyrics_font as i32;
            if speed_row {
                drop(s);
                show_speed(st);
                fill_settings(st);
                return;
            }
            if let Some(ui) = s.ui.upgrade() {
                ui.global::<App>().set_lyrics_size(size);
            }
        }
    }
    fill_settings(st);
}

pub(super) fn set_text(st: &Shared, id: &str, text: &str) {
    let text = text.trim().to_string();
    // "Correct it": the AI reads the words, known artists come up more or less.
    if id == "ai-taste-fix" {
        if text.is_empty() {
            return;
        }
        let Some(s) = rymplayer::ai::settings() else {
            st.borrow_mut().taste_text = tr("Pick an AI and paste its key first").into();
            fill_settings(st);
            return;
        };
        st.borrow_mut().taste_text = tr("Asking…").into();
        fill_settings(st);
        post(async move { Ev::AiTaste(rymplayer::ai::fix_taste(&s, &text).await.unwrap_or_else(|e| e.to_string())) });
        return;
    }
    // RyM huB: the code from the bot's /link, traded for the member's key.
    if id == "hub-code" {
        if !text.is_empty() {
            post(async move { Ev::HubLinked(rymplayer::discord::link_hub(text).await) });
        }
        return;
    }
    // AutoEq: the headphones looked up, and their correction becomes the custom EQ.
    if id == "autoeq" {
        if text.is_empty() {
            st.borrow_mut().config.autoeq_name.clear();
            st.borrow().config.save();
            return;
        }
        toast(st, tr("Looking in AutoEq…"));
        post(async move {
            let found = async {
                let h = rymplayer::autoeq::search(&text, 1).await?.into_iter().next().ok_or_else(|| anyhow::anyhow!(tr("No headphones by that name in AutoEq")))?;
                let gains = rymplayer::autoeq::bands(&h).await?;
                anyhow::Ok((h.name, gains))
            };
            Ev::AutoEq(found.await)
        });
        return;
    }
    let mut s = st.borrow_mut();
    let c = &mut s.config;
    match id {
        "alarm-time" => {
            // "7:5" or "07:05": kept as HH:MM.
            let mut parts = text.split(':').map(|p| p.trim().parse::<u32>().ok());
            if let (Some(Some(h)), Some(Some(m))) = (parts.next(), parts.next())
                && h < 24
                && m < 60
            {
                c.alarm_time = format!("{h:02}:{m:02}");
                c.alarm_rang.clear();
            }
        }
        "discord-id" => c.discord_app_id = text,
        "hub-name" => c.hub_name = text.trim().chars().take(32).collect(),
        "lastfm-key" => c.lastfm_key = text,
        // Sealed apart, never in config.json; the dots shown for a saved key leave it as it is.
        "ai-key" if text.chars().all(|ch| ch == '•') && !text.is_empty() => {}
        "ai-key" => {
            let _ = rymplayer::secret::write_named(rymplayer::ai::KEY_NAME, &text);
            rymplayer::ai::forget_picks();
        }
        "ai-model-typed" => c.ai_model = text.trim().to_string(),
        "ai-base" => c.ai_base = text.trim().to_string(),
        "lastfm-secret" => c.lastfm_secret = text,
        "ram-reset-date" => {
            if text.is_empty() {
                c.ram_reset_date.clear();
            } else if let Some(d) = rymplayer::ram_points::reset_date(&text) {
                c.ram_reset_date = d;
            } else {
                drop(s);
                toast(st, tr("Write the date like 2026-12-31"));
                fill_settings(st);
                return;
            }
        }
        "local-folders" => c.local_folders = text.split(';').map(|f| f.trim().trim_matches('"').to_string()).filter(|f| !f.is_empty()).collect(),
        _ => return,
    }
    s.config.save();
}

/// Windows 11's glass behind the window (0 off, 1 Mica, 2 Acrylic, 3 clear): DWM draws it, and the window's
/// backgrounds go see-through so it shows. Elsewhere it does nothing.
/// Liquid Glass and Windows' glass as set: the theme's glass surfaces, and on Windows the
/// Acrylic backdrop under full Liquid Glass (when Windows' own glass setting is off). Where Windows
/// can't (before Windows 11, transparency effects off), the blurred cover stands in.
pub(super) fn apply_glass(st: &Shared) {
    let (liquid, k, kind, see) = {
        let s = st.borrow();
        let liquid = s.config.liquid_glass.min(2);
        let kind = if liquid == 2 && s.config.window_glass == 0 { 2 } else { s.config.window_glass };
        // "Use less RAM" draws on the processor, which Windows shows without its alpha (black).
        let kind = if cfg!(windows) && s.config.low_ram { 0 } else { kind };
        (liquid, s.config.glass_strength.clamp(0.3, 1.0), kind, s.config.see_amount.clamp(0.0, 1.0))
    };
    let Some(ui) = st.borrow().ui.upgrade() else { return };
    let theme = ui.global::<Theme>();
    theme.set_liquid(liquid as i32);
    theme.set_liquid_k(k);
    theme.set_see_amount(see);
    // 100% see-through: no Mica or Acrylic either (they blur and tint), the desktop as it is.
    window_glass(&ui, if kind > 0 && see >= 1.0 { 3 } else { kind });
    // Clear under 100%: our own capture of what's behind, blurred as set (Background blur).
    #[cfg(windows)]
    {
        let blur = st.borrow().config.desktop_blur.clamp(0.0, 24.0);
        desktop::follow(&ui, kind == 3 && see < 1.0 && blur > 0.0 && SEE_THROUGH.with(|s| s.get()), blur);
    }
}

/// Windows' "Transparency effects" (Settings > Personalization > Colors); on when unset.
#[cfg(windows)]
fn transparency_on() -> bool {
    use windows_sys::Win32::System::Registry::{HKEY_CURRENT_USER, RRF_RT_REG_DWORD, RegGetValueW};
    let wide = |s: &str| s.encode_utf16().chain([0]).collect::<Vec<u16>>();
    let (key, name) = (wide(r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize"), wide("EnableTransparency"));
    let (mut v, mut len) = (1u32, 4u32);
    // SAFETY: NUL-ended strings, and a 4-byte value whose size is passed with it.
    let hr = unsafe { RegGetValueW(HKEY_CURRENT_USER, key.as_ptr(), name.as_ptr(), RRF_RT_REG_DWORD, std::ptr::null_mut(), (&mut v as *mut u32).cast(), &mut len) };
    hr != 0 || v != 0
}

pub(super) fn window_glass(ui: &AppWindow, kind: u8) {
    #[cfg(windows)]
    {
        use slint::winit_030::WinitWindowAccessor;
        use slint::winit_030::winit::raw_window_handle::{HasWindowHandle, RawWindowHandle};
        #[link(name = "dwmapi")]
        unsafe extern "system" {
            fn DwmSetWindowAttribute(hwnd: isize, attr: u32, value: *const i32, size: u32) -> i32;
            fn DwmExtendFrameIntoClientArea(hwnd: isize, margins: *const [i32; 4]) -> i32;
        }
        ui.window().with_winit_window(|w| {
            if let Ok(h) = w.window_handle()
                && let RawWindowHandle::Win32(h) = h.as_raw()
            {
                let hwnd = h.hwnd.get();
                // DWMWA_SYSTEMBACKDROP_TYPE: 1 none, 2 Mica, 3 Acrylic. Kind 3: see-through, no backdrop.
                let backdrop: i32 = match kind {
                    1 => 2,
                    2 => 3,
                    _ => 1,
                };
                let margins = if kind > 0 { [-1; 4] } else { [0; 4] };
                // SAFETY: the window's own handle, and values that outlive the calls.
                let (extended, set) = unsafe { (DwmExtendFrameIntoClientArea(hwnd, &margins), DwmSetWindowAttribute(hwnd, 38, &backdrop, 4)) };
                // With "Transparency effects" off, Windows takes the backdrop but paints it solid.
                // Clear needs no backdrop attribute (Windows 10 has none): the transparent window is enough.
                let took = kind == 3 || (set == 0 && transparency_on());
                log(&format!("windows glass {kind}: extend {extended:#x}, backdrop {set:#x}"));
                // Windows didn't take it (before Windows 11): the window stays solid, the blurred
                // cover stands in.
                if !took && kind > 0 {
                    let none = [0i32; 4];
                    // SAFETY: as above.
                    unsafe { DwmExtendFrameIntoClientArea(hwnd, &none) };
                }
                SEE_THROUGH.with(|s| s.set(took && kind > 0));
            }
        });
        ui.global::<App>().set_see_through(SEE_THROUGH.with(|s| s.get()) && kind > 0);
    }
    // Linux: the backgrounds go see-through and the desktop shows behind the window (with a
    // compositor: KDE, GNOME and the others draw what's behind it).
    #[cfg(not(windows))]
    ui.global::<App>().set_see_through(kind > 0);
    // KDE blurs what shows behind it: on Wayland through KWin's blur protocol (winit), on X11
    // through the window's _KDE_NET_WM_BLUR_BEHIND_REGION (set by xprop; elsewhere it's ignored).
    #[cfg(target_os = "linux")]
    {
        use slint::winit_030::WinitWindowAccessor;
        use slint::winit_030::winit::raw_window_handle::{HasWindowHandle, RawWindowHandle};
        let on = kind > 0;
        ui.window().with_winit_window(|w| {
            w.set_blur(on);
            let id = match w.window_handle().map(|h| h.as_raw()) {
                Ok(RawWindowHandle::Xlib(h)) => Some(h.window as u64),
                Ok(RawWindowHandle::Xcb(h)) => Some(h.window.get() as u64),
                _ => None,
            };
            if let Some(id) = id {
                let prop = "_KDE_NET_WM_BLUR_BEHIND_REGION";
                let id = format!("{id:#x}");
                let mut c = std::process::Command::new("xprop");
                c.args(["-id", &id]);
                if on {
                    c.args(["-f", prop, "32c", "-set", prop, "0"]);
                } else {
                    c.args(["-remove", prop]);
                }
                c.stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null());
                // Waited for off the window's thread (no xprop installed: nothing happens).
                std::thread::spawn(move || {
                    let _ = c.status();
                });
            }
        });
    }
}

/// One clock for every animation (rain and ash, Liquid Aurora's drift, the record): it moves at
/// the chosen frame rate only while something animates, the song plays, the window is in front
/// and shown, and there's no battery saver or low battery. Otherwise it stops: 0 frames.
pub(super) fn animations(st: &Shared) {
    let (playing, wants, smooth, cap, perf) = {
        let mut s = st.borrow_mut();
        if s.saving_at.is_none_or(|at| at.elapsed() > Duration::from_secs(30)) {
            s.saving_at = Some(Instant::now());
            s.saving = rymplayer::power::saving();
        }
        let playing = s.audio.as_ref().is_some_and(Audio::is_playing);
        let window = s.ui.upgrade();
        let wants = window.as_ref().is_some_and(|ui| {
            let t = ui.global::<Theme>();
            t.get_falling() || t.get_aurora() || t.get_vinyl() || t.get_heartbeat() || t.get_vu()
        });
        // Rain and ash, the needles and the record need every frame; Liquid Aurora and the
        // heartbeat drift slowly (a cycle takes seconds), so alone they get 30 frames a second.
        let smooth = window.as_ref().is_some_and(|ui| {
            let t = ui.global::<Theme>();
            t.get_falling() || t.get_vinyl() || t.get_vu()
        });
        (playing, wants && !unseen(window.as_ref()) && !s.config.less_motion, smooth, s.config.fps_cap, s.config.perf_badge)
    };
    let covered = unseen(st.borrow().ui.upgrade().as_ref());
    let saving = st.borrow().saving;
    // Not in front but still showing (another window has the focus): it keeps moving; minimized,
    // covered or in the tray: it stops.
    let run = playing && wants && !saving;
    let cap = if smooth { cap } else if cap == 0 { 30 } else { cap.min(30) };
    let every = run.then(|| Duration::from_micros(if cap == 0 { 4_000 } else { 1_000_000 / cap as u64 }));
    if st.borrow().clock_every != every {
        let mut s = st.borrow_mut();
        s.clock_every = every;
        s.last_frame = None;
        match every {
            Some(d) => {
                let st2 = st.clone();
                s.clock_timer.start(slint::TimerMode::Repeated, d, move || clock_tick(&st2));
            }
            None => {
                s.clock_timer.stop();
                // The rain stops with the clock: none left hanging.
                s.rain_size = (0.0, 0.0);
                if let Some(ui) = s.ui.upgrade() {
                    ui.global::<App>().set_drops(SharedString::new());
                }
            }
        }
    }
    // The badge, once a second.
    with_app(st, |a| a.set_perf_on(perf));
    if perf && st.borrow().perf_at.elapsed() >= Duration::from_secs(1) {
        let text = {
            let mut s = st.borrow_mut();
            let secs = s.perf_at.elapsed().as_secs_f32();
            let fps = s.frames as f32 / secs;
            s.frames = 0;
            s.perf_at = Instant::now();
            let why = if !playing {
                tr("paused")
            } else if covered {
                tr("window hidden")
            } else if !wants {
                tr("nothing moves in these colors")
            } else if saving {
                tr("battery saver")
            } else {
                ""
            };
            let frames = if run { format!("{fps:.0} FPS · {:.1} ms", s.frame_ms) } else { format!("0 FPS · {why}") };
            format!("{frames} · {:.0} MB", rymplayer::power::ram_mb())
        };
        with_app(st, |a| a.set_perf_text(text.into()));
    }
}

/// At most this many rain or ash particles (drops first, the rest free for splashes).
pub(super) const RAIN_POOL: usize = 120;

/// One frame of rain or ash: drops fall (faster with the bass); in RyM Wide one that reaches the
/// player bar's top bursts into 2–3 droplets that bounce (higher with the bass), land and slide
/// off its ends. Writes every particle into one path for the window to draw at once.
pub(super) fn rain_step(s: &mut State, ash: bool, size: (f32, f32), bar_top: Option<f32>, dt: f32) {
    let (w, h) = size;
    let mut seed = rymplayer::player_core::frame_seed(s.rain_time);
    let mut rand = move || {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        (seed >> 11) as f32 / (1u64 << 53) as f32
    };
    let drops = if ash { 50 } else { 75 };
    let fall = if ash { h * 0.06 } else { h * 0.9 };
    if s.rain_size != size {
        s.rain_size = size;
        for i in 0..RAIN_POOL {
            let p = &mut s.rain[i * 5..i * 5 + 5];
            if i < drops {
                p.copy_from_slice(&[rand() * w, rand() * h, if ash { 0.0 } else { -0.04 * fall }, fall * (0.8 + rand() * 0.4), -1.0]);
            } else {
                p[4] = 0.0;
            }
        }
    }
    s.rain_time += dt;
    let t = s.rain_time;
    let b = s.bass_now.clamp(0.0, 1.0);
    for i in 0..RAIN_POOL {
        let o = i * 5;
        let life = s.rain[o + 4];
        if life == 0.0 {
            continue;
        }
        let y0 = s.rain[o + 1];
        if life < 0.0 {
            // Rain: a wind that turns slowly (left, straight, right) and each drop a little its own
            // way, so it doesn't all lean one side; ash drifts from side to side.
            let vx = if ash {
                (t * 0.8 + i as f32).sin() * 12.0 + rymplayer::player_core::wind(t) * w * 0.02
            } else {
                let v = (rymplayer::player_core::wind(t) + rymplayer::player_core::lean(i)) * fall;
                s.rain[o + 2] = v;
                v
            };
            s.rain[o] += vx * dt;
            s.rain[o + 1] += s.rain[o + 3] * (1.0 + b * if ash { 0.5 } else { 0.8 }) * dt;
            let (x, y) = (s.rain[o], s.rain[o + 1]);
            let hit = bar_top.is_some_and(|top| y0 < top && y >= top);
            if hit {
                let top = bar_top.unwrap_or(h);
                let want = 2 + (rand() * 2.0) as usize;
                let mut made = 0;
                for j in 0..RAIN_POOL {
                    if made == want {
                        break;
                    }
                    let q = j * 5;
                    if s.rain[q + 4] != 0.0 {
                        continue;
                    }
                    let side = if rand() < 0.5 { 1.0 } else { -1.0 };
                    s.rain[q..q + 5].copy_from_slice(&[x, top - 1.0, side * (20.0 + rand() * 50.0), -(25.0 + rand() * 35.0) * (1.0 + b * 1.5), 1.6]);
                    made += 1;
                }
            }
            if hit || y > h {
                // Across the whole width and a little past it (a slanted fall leaves no empty edge).
                s.rain[o] = rand() * w * 1.2 - w * 0.1;
                s.rain[o + 1] = -rand() * h * 0.15;
            }
        } else {
            s.rain[o + 3] += 470.0 * dt;
            s.rain[o] += s.rain[o + 2] * dt;
            s.rain[o + 1] += s.rain[o + 3] * dt;
            if let Some(top) = bar_top
                && s.rain[o + 3] > 0.0
                && y0 <= top
                && s.rain[o + 1] >= top
            {
                s.rain[o + 1] = top - 1.0;
                s.rain[o + 3] = 0.0;
                s.rain[o + 2] *= 1.01;
            }
            s.rain[o + 4] = life - dt;
            if s.rain[o + 4] <= 0.0 || s.rain[o + 1] > h || s.rain[o] < 0.0 || s.rain[o] > w {
                s.rain[o + 4] = 0.0;
            }
        }
    }
    // The path: a streak per raindrop, a dot (a tiny round-capped line) per ash flake and droplet.
    use std::fmt::Write as _;
    let mut path = std::mem::take(&mut s.rain_path);
    path.clear();
    for i in 0..RAIN_POOL {
        let o = i * 5;
        let life = s.rain[o + 4];
        if life == 0.0 {
            continue;
        }
        let (x, y) = (s.rain[o], s.rain[o + 1]);
        if life < 0.0 && !ash {
            let _ = write!(path, "M{x:.1} {y:.1}L{:.1} {:.1}", x - s.rain[o + 2] * 0.015, y - 14.0);
        } else {
            let _ = write!(path, "M{x:.1} {y:.1}L{x:.1} {:.1}", y + 0.1);
        }
    }
    s.rain_path = path;
}

pub(super) fn clock_tick(st: &Shared) {
    // Rain or ash, when the colors have it.
    let falling = {
        let s = st.borrow();
        current_colors(&s.config).filter(|t| t.fall() > 0.0).map(|t| t.style == rymplayer::themes::Style::Ash)
    };
    // The window first, its borrow let go: held through the block, the state's borrow below
    // panicked ("RefCell already borrowed") on every frame of rain or ash.
    let window = st.borrow().ui.upgrade();
    if let (Some(ash), Some(ui)) = (falling, window.as_ref()) {
        let win = ui.window();
        let scale = win.scale_factor().max(0.1);
        let size = (win.size().width as f32 / scale, win.size().height as f32 / scale);
        let k = ui.global::<Ui>().get_k();
        let wide = ui.global::<Theme>().get_wide() && ui.global::<App>().get_page() != 0;
        let bar_top = wide.then_some(size.1 - 80.0 * k);
        let text = {
            let mut s = st.borrow_mut();
            let dt = s.last_frame.map_or(0.0, |l| l.elapsed().as_secs_f32().min(0.05));
            rain_step(&mut s, ash, size, bar_top, dt);
            SharedString::from(s.rain_path.as_str())
        };
        ui.global::<App>().set_drops_ash(ash);
        ui.global::<App>().set_drops(text);
    } else if let Some(ui) = window.as_ref()
        && !ui.global::<App>().get_drops().is_empty()
    {
        // Colors without rain or ash: the last frame's drops went on standing still over the window.
        ui.global::<App>().set_drops(SharedString::new());
        let mut s = st.borrow_mut();
        s.rain_path.clear();
        s.rain_size = (0.0, 0.0);
    }
    // The pulse and the needles ease toward the sound (quick for the needles, slow for the heartbeat).
    let window = st.borrow().ui.upgrade();
    if let Some(ui) = window {
        let mut s = st.borrow_mut();
        let dt = s.last_frame.map_or(0.0, |l| l.elapsed().as_secs_f32().min(0.1));
        let theme = ui.global::<Theme>();
        let ease = |shown: f32, to: f32, secs: f32| shown + (to - shown) * (1.0 - (-dt / secs).exp());
        let slow = if theme.get_heartbeat() { 0.22 } else { 0.05 };
        let e = ease(s.energy, s.energy_to, slow);
        if (e - s.energy).abs() > 0.001 {
            s.energy = e;
            theme.set_energy(e);
        }
        if theme.get_vu() {
            let vu = (ease(s.vu.0, s.vu_to.0, 0.03), ease(s.vu.1, s.vu_to.1, 0.03));
            if vu != s.vu {
                s.vu = vu;
                theme.set_vu_l(vu.0);
                theme.set_vu_r(vu.1);
            }
        }
    }
    let ms = {
        let mut s = st.borrow_mut();
        let now = Instant::now();
        if let Some(last) = s.last_frame {
            let took = now.duration_since(last).as_secs_f32() * 1000.0;
            s.frame_ms = if s.frame_ms == 0.0 { took } else { s.frame_ms * 0.9 + took * 0.1 };
        }
        s.last_frame = Some(now);
        s.frames += 1;
        // Wraps every ~2.3 hours (a float keeps whole milliseconds that far).
        (s.clock_start.elapsed().as_millis() % 8_388_608) as f32
    };
    with_app(st, |a| a.set_clock(ms));
}

/// The weekly reset is turned on only after its warning.
pub(super) fn ask_weekly_reset(st: &Shared) {
    st.borrow_mut().confirm_for = "ram-weekly".into();
    with_app(st, |a| {
        a.set_confirm_title(tr("Turn on the weekly reset?").into());
        a.set_confirm_text(tr("Every 7 days, all the points RyM learned from what you play go back to 0, and the suggestions start learning again from scratch. Your likes, playlists and history stay. You can still reset by hand or pick a date instead.").into());
        a.set_confirm_yes(tr("Turn on").into());
        a.set_confirm_open(true);
    });
}

/// Last month's recap, once when a new month starts (on the first start that month).
pub(super) fn month_recap(st: &Shared) {
    let Some(r) = rymplayer::stats::last_month() else { return };
    let seen = rymplayer::data_dir().join("recap-seen");
    if std::fs::read_to_string(&seen).ok().as_deref() == Some(r.month.as_str()) {
        return;
    }
    let _ = std::fs::write(&seen, &r.month);
    const MONTHS: [&str; 12] = ["January", "February", "March", "April", "May", "June", "July", "August", "September", "October", "November", "December"];
    let (year, m) = r.month.split_once('-').unwrap_or_default();
    let name = m.parse::<usize>().ok().and_then(|m| MONTHS.get(m.wrapping_sub(1))).map_or(String::new(), |n| format!("{} {year}", tr(n)));
    let artists = r.top_artists.iter().map(|(a, h)| format!("{a} ({h:.1})")).collect::<Vec<_>>().join(", ");
    let mut text = format!("{:.1} {}", r.hours, tr("hours listened"));
    if !artists.is_empty() {
        text = format!("{text}\n{}: {artists}", tr("Top artists"));
    }
    st.borrow_mut().confirm_for = "month-recap".into();
    with_app(st, |a| {
        a.set_confirm_title(format!("{} · {name}", tr("Last month in RyM")).into());
        a.set_confirm_text(text.into());
        a.set_confirm_yes(tr("See your stats").into());
        a.set_confirm_no(tr("Close").into());
        a.set_confirm_open(true);
    });
}

pub(super) fn confirm_done(st: &Shared, yes: bool) {
    with_app(st, |a| {
        a.set_confirm_open(false);
        a.set_confirm_no("".into());
    });
    let what = std::mem::take(&mut st.borrow_mut().confirm_for);
    if yes && what == "month-recap" {
        with_app(st, |a| a.invoke_go(6));
        return;
    }
    if yes && what == "ram-weekly" {
        let mut s = st.borrow_mut();
        s.config.ram_weekly_reset = true;
        // The first reset comes a week from now.
        s.config.ram_last_reset = rymplayer::updates::now();
        s.config.save();
    }
    fill_settings(st);
}

/// The reset the user scheduled (a day, or every week), when it's due; looked at once a minute.
pub(super) fn scheduled_reset(st: &Shared) {
    let due = {
        let mut s = st.borrow_mut();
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
        let mut s = st.borrow_mut();
        s.config.ram_last_reset = rymplayer::updates::now();
        if due == rymplayer::ram_points::Due::Date {
            s.config.ram_reset_date.clear();
        }
        s.config.save();
    }
    toast(st, if due == rymplayer::ram_points::Due::Date { tr("Points reset: the day you picked came") } else { tr("Points reset: a week passed") });
    fill_settings(st);
}

/// The RaM points row's words: songs with points, and the top artists.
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

pub(super) fn press(st: &Shared, id: &str) {
    if let Some(action) = id.strip_prefix("key:") {
        if let Some(a) = rymplayer::shortcuts::ACTIONS.iter().find(|a| a.id == action) {
            st.borrow_mut().key_for = Some(a.id);
            toast(st, &format!("{}: {}", tr_any(a.name), tr("Press the new key (Esc: leave it)")));
            fill_settings(st);
        }
        return;
    }
    match id {
        "app-icon-file" => {
            let title = tr("App icon").to_string();
            std::thread::spawn(move || send(Ev::IconPicked(rfd::FileDialog::new().set_title(title).add_filter("Pictures", &["png", "jpg", "jpeg", "ico", "bmp", "webp"]).pick_file())));
        }
        "keys-reset" => {
            {
                let mut s = st.borrow_mut();
                s.config.shortcuts.clear();
                s.key_for = None;
                s.config.save();
            }
            toast(st, tr("Shortcuts are back to how they came"));
            fill_settings(st);
        }
        "focus" => toggle_focus(st),
        "hub-unlink" => {
            let key = std::mem::take(&mut st.borrow_mut().config.hub_key);
            st.borrow().config.save();
            if !key.is_empty() {
                post(async move {
                    let _ = rymplayer::discord::unlink_hub(key).await;
                    Ev::Done
                });
            }
            toast(st, tr("Unlinked from RyM huB"));
            fill_settings(st);
        }
        "home-play-all" => home_play_all(st),
        "join-discord" => {
            let _ = rymplayer::updates::open_link(rymplayer::updates::DISCORD);
        }
        "open-github" => {
            let _ = rymplayer::updates::open_link(rymplayer::updates::GITHUB);
        }
        "link-address" => {
            let ip = rymplayer::link::lan_ipv4().map(|ip| ip.to_string());
            match ip.map(|ip| arboard::Clipboard::new().and_then(|mut c| c.set_text(ip))) {
                Some(Ok(())) => toast(st, tr("Address copied")),
                _ => toast(st, tr("Not on a network")),
            }
        }
        "mix-tastes" => {
            let phone = st.borrow().last_phone.clone();
            match phone {
                Some((ip, port, key)) => {
                    toast(st, tr("Mixing your tastes…"));
                    post(async move { Ev::Blended(rymplayer::link::fetch_top(ip, port, &key).await) });
                }
                None => toast(st, tr("No phone heard yet (same Wi-Fi and account, RyM open on it)")),
            }
        }
        "ram-reset-all" => {
            let sure = st.borrow().reset_asked.is_some_and(|at| at.elapsed() < Duration::from_secs(5));
            if sure {
                st.borrow_mut().reset_asked = None;
                rymplayer::ram_points::reset_all();
                toast(st, tr("All points are back to 0"));
                fill_settings(st);
            } else {
                st.borrow_mut().reset_asked = Some(Instant::now());
                toast(st, tr("Press again to reset all points"));
            }
        }
        // The system's folder window, off the window's thread (it waits for the user).
        "sign-in" => sign_in(st),
        "sign-out" => {
            sign_out(st);
            fill_settings(st);
        }
        "switch-account" => {
            sign_out(st);
            sign_in(st);
        }
        "local-add" => {
            let title = tr("Pick a music folder");
            std::thread::spawn(move || send(Ev::FolderPicked(rfd::FileDialog::new().set_title(title).pick_folder())));
        }
        "theme-export" => export_colors(st),
        "theme-import" => ask_text(st, "theme", tr("Import colors"), tr("A .json theme file (its path), or the JSON itself")),
        "ram-export" => {
            let dir = directories::UserDirs::new().and_then(|u| u.download_dir().map(|d| d.to_path_buf())).unwrap_or_else(rymplayer::data_dir);
            let file = dir.join(format!("RyM RaM points {}.txt", rymplayer::ram_points::today()));
            match std::fs::write(&file, rymplayer::ram_points::export_scores()) {
                Ok(()) => toast(st, &format!("{} {}", tr("Points saved to"), file.display())),
                Err(e) => toast(st, &e.to_string()),
            }
        }
        "ram-import" => {
            let title = tr("Add points from a file");
            std::thread::spawn(move || send(Ev::PointsFile(rfd::FileDialog::new().set_title(title).add_filter("RaM points", &["txt"]).pick_file())));
        }
        "ram-reset-neg" => {
            rymplayer::ram_points::reset_negative();
            toast(st, tr("Negative points are back to 0"));
            fill_settings(st);
        }
        "link-dl" => ask_text(st, "link", tr("Download from a link"), tr("Paste a link from YouTube or any site")),
        "link-audio" => ask_text(st, "link-audio", tr("Sound only from a link"), tr("Paste a link from YouTube or any site")),
        "check" => check_updates(st, true),
        "innertube" => fill_settings(st),
        "bgutil" => {
            st.borrow_mut().bgutil_text = tr("Installing… (git, npm; a minute or two)").into();
            fill_settings(st);
            post(async move { Ev::Bgutil(rymplayer::bgutil::install().await.unwrap_or_else(|e| e.to_string())) });
        }
        "ai-test" => {
            let Some(s) = rymplayer::ai::settings() else {
                st.borrow_mut().ai_text = tr("Pick an AI and paste its key first").into();
                fill_settings(st);
                return;
            };
            st.borrow_mut().ai_text = tr("Asking…").into();
            fill_settings(st);
            post(async move { Ev::AiTested(rymplayer::ai::test(&s).await.unwrap_or_else(|e| e.to_string())) });
        }
        "ai-best" => {
            let Some(s) = rymplayer::ai::settings() else {
                st.borrow_mut().ai_text = tr("Pick an AI and paste its key first").into();
                fill_settings(st);
                return;
            };
            st.borrow_mut().ai_text = tr("Testing the models… (a minute or two)").into();
            fill_settings(st);
            post(async move {
                Ev::AiTested(match rymplayer::ai::analyze(&s).await {
                    Ok(trials) => rymplayer::ai::analysis_text(&trials),
                    Err(e) => e.to_string(),
                })
            });
        }
        "ai-taste" => {
            let Some(s) = rymplayer::ai::settings() else {
                st.borrow_mut().taste_text = tr("Pick an AI and paste its key first").into();
                fill_settings(st);
                return;
            };
            st.borrow_mut().taste_text = tr("Asking…").into();
            fill_settings(st);
            post(async move { Ev::AiTaste(rymplayer::ai::describe_taste(&s).await.unwrap_or_else(|e| e.to_string())) });
        }
        "parsers" => {
            let nightly = st.borrow().config.ytdlp_nightly;
            st.borrow_mut().parsers_text = tr("Updating…").into();
            fill_settings(st);
            post(async move { Ev::Parsers(rymplayer::ytmusicapi::update_parsers(nightly).await) });
        }
        "cache-clear" => {
            let keep = st.borrow().q.now().map(|t| t.video_id.clone()).unwrap_or_default();
            post(async move {
                let freed = tokio::task::spawn_blocking(move || stream::clear_cache(&keep)).await.unwrap_or(0);
                Ev::CacheCleared(freed)
            });
        }
        "ytdlp" => {
            let nightly = st.borrow().config.ytdlp_nightly;
            st.borrow_mut().ytdlp_text = tr("Updating…").into();
            fill_settings(st);
            post(async move { Ev::YtDlp(rymplayer::ytdlp::update(nightly).await) });
        }
        "lastfm" => {
            let (key, secret, session, token) = {
                let s = st.borrow();
                (s.config.lastfm_key.clone(), s.config.lastfm_secret.clone(), s.config.lastfm_session.clone(), s.lastfm_token.clone())
            };
            if !session.is_empty() {
                let mut s = st.borrow_mut();
                s.config.lastfm_session.clear();
                s.config.lastfm_user.clear();
                s.config.save();
                drop(s);
                fill_settings(st);
            } else if key.is_empty() || secret.is_empty() {
                toast(st, tr("Put your Last.fm API key and secret first (last.fm/api)"));
            } else if let Some(token) = token {
                post(async move { Ev::LastFmSession(rymplayer::lastfm::finish(&key, &secret, &token).await) });
            } else {
                post(async move { Ev::LastFmToken(rymplayer::lastfm::start(&key, &secret).await) });
            }
        }
        _ => {}
    }
}

/// The speed button's pick: a speed (sound at its own pitch), or Nightcore / Slowed.
pub(super) fn set_speed(st: &Shared, id: &str) {
    {
        let mut s = st.borrow_mut();
        match id {
            "nightcore" => s.config.set_mode("Nightcore"),
            "slowed" => s.config.set_mode("Slowed"),
            other => {
                s.config.set_mode("Normal");
                let v = other.parse::<f32>().unwrap_or(1.0).clamp(0.5, 2.0);
                // During a long talk the button sets the talks' own speed; the songs keep theirs.
                if s.audio.as_ref().and_then(|a| a.duration()).is_some_and(rymplayer::talk_place::is_long) {
                    s.config.talk_speed = v;
                } else {
                    s.config.speed = v;
                }
            }
        }
        rymplayer::fx::set(s.config.fx());
        let talk = s.audio.as_ref().and_then(|a| a.duration()).is_some_and(rymplayer::talk_place::is_long);
        if let Some(a) = &s.audio {
            a.set_speed(if talk { s.config.talk_speed } else { s.config.speed });
        }
        s.config.save();
    }
    show_speed(st);
    fill_settings(st);
}

/// What the speed button shows.
pub(super) fn show_speed(st: &Shared) {
    let text = {
        let c = &st.borrow().config;
        match c.mode_name() {
            "Nightcore" => "Nightcore".to_string(),
            "Slowed" => "Slowed".to_string(),
            _ => format!("{}×", (c.speed * 100.0).round() / 100.0),
        }
    };
    with_app(st, |a| a.set_speed_text(text.into()));
    // The record turns at 33⅓ a minute (200° a second) times the speed.
    let speed = st.borrow().config.speed;
    if let Some(ui) = st.borrow().ui.upgrade() {
        ui.global::<Theme>().set_spin_rate(200.0 * speed);
    }
}

/// The color theme picked in the settings (None: the layout's own colors).
pub(super) fn current_colors(c: &Config) -> Option<rymplayer::themes::Theme> {
    match c.palette.as_str() {
        "" => None,
        "Custom" => c.custom_theme.clone(),
        name => rymplayer::themes::preset(name),
    }
}

/// A theme as the window's colors.
pub(super) fn pal_of(t: &rymplayer::themes::Theme) -> Pal {
    let c = |hex: &str| {
        let (r, g, b, a) = rymplayer::themes::rgba(hex).unwrap_or((128, 128, 128, 255));
        slint::Color::from_argb_u8(a, r, g, b)
    };
    Pal {
        dark: t.dark,
        bg: c(&t.bg),
        raised: c(&t.raised),
        text: c(&t.text),
        dim: c(&t.dim),
        icon: c(&t.icon),
        accent: c(&t.accent),
        accent2: c(&t.accent2),
        bar: c(&t.bar),
        border: c(&t.border),
        round: t.round,
        glow: t.glow,
        cover_border: t.cover_border,
        glass: t.glass,
        dot_clock: t.dot_clock,
        vu: t.vu,
        fall: t.fall(),
        vignette: t.vignette,
        heartbeat: t.heartbeat,
        cut: t.cut,
        pattern: t.tile().map(to_image).unwrap_or_default(),
    }
}

pub(super) fn paint(theme: &Theme, colors: Option<&rymplayer::themes::Theme>) {
    theme.set_custom(colors.is_some());
    if let Some(t) = colors {
        theme.set_p(pal_of(t));
    }
}

/// Settings > Colors: a built-in theme by name, "Custom", or "" (the layout's own).
pub(super) fn set_colors(st: &Shared, name: &str) {
    let colors = {
        let mut s = st.borrow_mut();
        s.config.palette = name.to_string();
        s.config.save();
        current_colors(&s.config)
    };
    if let Some(ui) = st.borrow().ui.upgrade() {
        paint(&ui.global::<Theme>(), colors.as_ref());
    }
    // Rain or ash start (or stop) now, not at the next tick.
    animations(st);
    toast(st, if name.is_empty() { tr("The layout's own") } else { name });
    fill_settings(st);
}

/// The colors shown now, as a .json file in Downloads.
pub(super) fn export_colors(st: &Shared) {
    let theme = current_colors(&st.borrow().config).unwrap_or_else(|| rymplayer::themes::Theme { name: "RyM".into(), ..Default::default() });
    let dir = directories::UserDirs::new().and_then(|u| u.download_dir().map(|d| d.to_path_buf())).unwrap_or_else(rymplayer::data_dir);
    let file = dir.join(format!("RyM theme - {}.json", theme.name.replace(['/', '\\', ':'], "-")));
    match std::fs::write(&file, theme.to_json()) {
        Ok(()) => toast(st, &format!("{} {}", tr("Saved to"), file.display())),
        Err(e) => toast(st, &e.to_string()),
    }
}

/// A theme from a .json file (its path) or the JSON itself: it becomes "Custom" and is shown.
pub(super) fn import_colors(st: &Shared, text: &str) {
    let text = text.trim();
    let json = if text.starts_with('{') { Ok(text.to_string()) } else { std::fs::read_to_string(text.trim_matches('"')).map_err(|e| e.to_string()) };
    match json.and_then(|j| rymplayer::themes::Theme::from_json(&j)) {
        Ok(t) => {
            st.borrow_mut().config.custom_theme = Some(t);
            set_colors(st, "Custom");
        }
        Err(e) => toast(st, &format!("{}: {e}", tr("Import colors"))),
    }
}

/// Picks layout `slot` of [`THEMES`].
pub(super) fn set_theme(st: &Shared, slot: usize) {
    let (name, index) = THEMES[slot.min(THEMES.len() - 1)];
    {
        let mut s = st.borrow_mut();
        s.config.gui_theme = index;
        s.config.save();
        if let Some(ui) = s.ui.upgrade() {
            ui.global::<Theme>().set_index(index as i32);
        }
    }
    toast(st, name);
    fill_settings(st);
}

/// The app's size (the layout times `z`, 50% to 150%), kept for the next start.
pub(super) fn set_zoom(st: &Shared, z: f32) {
    let z = ((z * 20.0).round() / 20.0).clamp(0.5, 1.5);
    let mut s = st.borrow_mut();
    s.config.ui_zoom = z;
    s.config.save();
    if let Some(ui) = s.ui.upgrade() {
        ui.global::<Ui>().set_zoom(z);
    }
}
