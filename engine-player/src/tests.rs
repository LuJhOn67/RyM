
    #[test]
    fn stale_page_replies_do_not_match_new_requests_or_contexts() {
        use super::{Page, SearchOrigin, Shelf};
        let position = || SearchOrigin { search: 7, page: Page::Songs, shelf: Shelf::Home,
            title: Some("old".into()), playlists: 0, ticket: 2, kb_row: None, queue: vec![1] };
        let origin = position();
        assert!(super::page_reply_matches(Some(&origin), &position()));
        assert!(!super::page_reply_matches(None, &position()));
        assert!(!super::page_reply_matches(Some(&origin), &SearchOrigin { search: 8, ..position() }));
        assert!(!super::page_reply_matches(Some(&origin), &SearchOrigin { page: Page::Queue, ..position() }));
        assert!(super::page_reply_matches(Some(&origin), &SearchOrigin { ticket: 3, ..position() }));
        assert!(super::page_reply_matches(Some(&origin), &SearchOrigin { queue: vec![2], ..position() }));
    }
    #[test]
    fn inserting_suggested_song_preserves_current_and_queued_tracks() {
        let song = |id: &str| super::Track {
            video_id: id.into(), title: String::new(), artist: String::new(),
            album: String::new(), duration: String::new(), thumb: None,
            album_id: None, artist_id: None, link: None,
        };
        let mut tracks = vec![song("a"), song("b"), song("c")];
        let mut current = 1;
        let mut queue = vec![2, 0];
        let mut selected = Some(2);
        super::insert_first_preserving_selection(&mut tracks, &mut current, &mut queue, &mut selected, song("new"));
        assert_eq!(tracks[current].video_id, "b");
        assert_eq!(tracks[queue[0]].video_id, "c");
        assert_eq!(tracks[queue[1]].video_id, "a");
        assert_eq!(tracks[selected.unwrap()].video_id, "c");
    }
    #[test]
    fn thumb_retries_expire_at_the_deadline() {
        let now = std::time::Instant::now();
        let deadline = now + std::time::Duration::from_secs(30);
        let mut retries = std::collections::HashMap::from([("id".to_string(), deadline)]);
        let mut asked = std::collections::HashSet::from(["id".to_string()]);
        assert!(!super::expire_thumb_retries(&mut retries, &mut asked, now));
        assert!(asked.contains("id"));
        assert!(super::expire_thumb_retries(&mut retries, &mut asked, deadline));
        assert!(asked.is_empty());
        assert!(retries.is_empty());
    }
    #[test]
    fn album_thumbnails_with_empty_ids_have_separate_keys() {
        let track = |url: &str| super::Track {
            video_id: String::new(), title: String::new(), artist: String::new(),
            album: String::new(), duration: String::new(), thumb: Some(url.into()),
            album_id: None, artist_id: None, link: None,
        };
        assert_ne!(super::thumb_key(&track("one")), super::thumb_key(&track("two")));
    }
    #[test]
    fn concurrent_cover_cache_writes_stay_whole() {
        let dir = std::env::temp_dir().join(format!("rym-cache-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("cover.jpg");
        std::thread::scope(|scope| {
            for n in 0..8u8 {
                let path = &path;
                scope.spawn(move || {
                    for _ in 0..10 {
                        super::write_cover_cache(path, &vec![n; 4096]).unwrap();
                    }
                });
            }
        });
        let data = std::fs::read(&path).unwrap();
        assert_eq!(data.len(), 4096);
        assert!(data.iter().all(|&byte| byte == data[0]));
        std::fs::remove_dir_all(dir).unwrap();
    }
    #[test]
    fn cover_cache_reads_image_format_from_content() {
        use std::io::Cursor;
        let path = std::env::temp_dir().join(format!("rym-cover-test-{}.jpg", std::process::id()));
        let img = image::DynamicImage::new_rgba8(2, 2);
        let mut bytes = Cursor::new(Vec::new());
        img.write_to(&mut bytes, image::ImageFormat::Png).unwrap();
        std::fs::write(&path, bytes.into_inner()).unwrap();
        let result = super::read_cover_image(&path);
        std::fs::remove_file(path).unwrap();
        assert_eq!(result.unwrap().width(), 2);
    }
    #[test]
    fn cover_fetch_reuses_a_connection() {
        use std::io::{BufRead, BufReader, Write};
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap();
        let server = std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            stream.set_read_timeout(Some(std::time::Duration::from_secs(5))).unwrap();
            let mut reader = BufReader::new(stream.try_clone().unwrap());
            for _ in 0..2 {
                loop {
                    let mut line = String::new();
                    assert!(reader.read_line(&mut line).unwrap() > 0);
                    if line == "\r\n" { break; }
                }
                stream.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 3\r\n\r\nabc").unwrap();
            }
        });
        tokio::runtime::Runtime::new().unwrap().block_on(async {
            let url = format!("http://{address}/cover");
            assert_eq!(super::fetch_cover(&url).await.as_deref(), Some(&b"abc"[..]));
            assert_eq!(super::fetch_cover(&url).await.as_deref(), Some(&b"abc"[..]));
        });
        server.join().unwrap();
    }
    #[test]
    fn cover_fetch_rejects_http_errors() {
        use std::io::{Read, Write};
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap();
        let server = std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let mut request = [0; 4096];
            stream.read(&mut request).unwrap();
            stream.write_all(b"HTTP/1.1 404 Not Found\r\nContent-Length: 3\r\nConnection: close\r\n\r\nerr").unwrap();
        });
        let result = tokio::runtime::Runtime::new().unwrap().block_on(super::fetch_cover(&format!("http://{address}/cover")));
        server.join().unwrap();
        assert!(result.is_none());
    }

    #[test]
    fn cover_fetch_limits_known_and_streamed_sizes() {
        use std::io::{Read, Write};
        for (header, body, expected) in [
            ("Content-Length: 5\r\n", "hello", true),
            ("Content-Length: 6\r\n", "", false),
            ("Transfer-Encoding: chunked\r\n", "6\r\nabcdef\r\n0\r\n\r\n", false),
        ] {
            let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
            let address = listener.local_addr().unwrap();
            let server = std::thread::spawn(move || {
                let (mut stream, _) = listener.accept().unwrap();
                let mut request = [0; 4096];
                let _ = stream.read(&mut request);
                let _ = write!(stream, "HTTP/1.1 200 OK\r\n{header}Connection: close\r\n\r\n{body}");
            });
            let result = tokio::runtime::Runtime::new().unwrap().block_on(super::fetch_cover_limited(&format!("http://{address}/cover"), 5));
            server.join().unwrap();
            assert_eq!(result.is_some(), expected);
            if expected { assert_eq!(result.as_deref(), Some(&b"hello"[..])); }
        }
    }

#[test]
fn less_motion_makes_springs_jump() {
    super::CALM.set(true);
    let mut s = super::Spring::default();
    s.step(1.0, 0.016);
    assert!(s.x == 1.0 && !s.moving(1.0), "still at {}", s.x);
    s.step_smooth(3.0, 0.016);
    assert!(s.x == 3.0 && !s.moving(3.0), "still at {}", s.x);
    super::CALM.set(false);
}

use super::lyric_frac;
use rymplayer::api::Track;

#[test]
fn lyric_line_time_becomes_a_clamped_seek_position() {
    assert_eq!(lyric_frac(30.0, 0.0, 120.0), 0.25);
    // A shifted lyric (offset +2 s) is sung 2 s later than its stamp, so seeking subtracts it.
    assert_eq!(lyric_frac(32.0, 2.0, 120.0), 0.25);
    assert_eq!(lyric_frac(500.0, 0.0, 120.0), 1.0);
    assert_eq!(lyric_frac(1.0, 5.0, 120.0), 0.0);
    // An unknown length (0) must not divide by zero.
    assert!(lyric_frac(10.0, 0.0, 0.0).is_finite());
}

#[test]
fn cover_fly_arcs_upward_and_lands_on_target() {
    let from = [100.0, 120.0, 160.0, 160.0];
    let to = [420.0, 640.0, 44.0, 44.0];
    let (r0, rad0, a0) = super::eval_cover_fly(from, to, 16.0, 10.0, 0.0, 1.0);
    assert_eq!(r0, from);
    assert_eq!(rad0, 16.0);
    assert_eq!(a0, 1.0);
    // Mid-flight lifts slightly above the straight line between `from` and `to`.
    let (rm, _, am) = super::eval_cover_fly(from, to, 16.0, 10.0, 0.5, 1.0);
    assert!(rm[1] < (from[1] + to[1]) * 0.5 - 10.0);
    assert_eq!(am, 1.0);
    // At completion, reaches exact target geometry and fades cleanly to 0.
    let (r1, rad1, a1) = super::eval_cover_fly(from, to, 16.0, 10.0, 1.0, 1.0);
    assert_eq!(r1, to);
    assert_eq!(rad1, 10.0);
    assert_eq!(a1, 0.0);
}

#[test]
fn a_colour_theme_keeps_the_glass_solid_and_expressive_shows_the_desktop() {
    use super::{EXPRESSIVE, STYLES, sees_desktop};
    assert_eq!(STYLES, ["liquid glass", "expressive"]);
    assert!(sees_desktop(true, 0, false), "plain glass");
    assert!(!sees_desktop(true, 0, true), "a theme paints it");
    assert!(sees_desktop(true, EXPRESSIVE, true), "a theme only gives Expressive its colour");
    assert!(!sees_desktop(false, EXPRESSIVE, false), "switched off");
}

#[test]
fn the_window_keeps_drawing_only_while_there_is_rain_to_see() {
    use super::{EXPRESSIVE, rains};
    assert!(rains(true, 0, 0.5, false));
    assert!(!rains(false, 0, 0.5, true), "switched off");
    assert!(!rains(true, EXPRESSIVE, 0.5, true), "no glass, no drops");
    assert!(!rains(true, 0, 0.0, false), "no rain coming, none left");
    assert!(rains(true, 0, 0.0, true), "the last drops still have to dry");
}

#[test]
fn rain_on_its_own_draws_no_faster_than_it_needs() {
    use super::frame_gap;
    use std::time::Duration;
    let (fast, slow) = (Duration::from_secs(1) / 240, Duration::from_secs(1) / 30);
    assert_eq!(frame_gap(fast, false, true, 0), fast, "anything else moving keeps the screen's own rate");
    assert_eq!(frame_gap(fast, false, false, 0), fast);
    // A whole number of refreshes, so the drops move evenly.
    for (hz, fps) in [(60, 60), (75, 75), (90, 90), (120, 60), (144, 72), (180, 90), (240, 120)] {
        let screen = Duration::from_secs(1) / hz;
        let gap = frame_gap(screen, true, true, 0);
        assert_eq!(gap, screen * (hz / fps), "{hz} Hz");
    }
    assert_eq!(frame_gap(fast, true, false, 0), Duration::from_secs(1) / 30, "another window is in front");
    assert_eq!(frame_gap(slow, true, true, 0), slow, "never faster than the screen");
}

#[test]
fn an_artists_numbers_are_the_users_own() {
    use super::artist_numbers;
    use rymplayer::{api::Track, recent::Played};
    let t = |artist: &str| Track { video_id: artist.into(), title: String::new(), artist: artist.into(), album: String::new(), duration: String::new(), thumb: None, album_id: None, artist_id: None, link: None };
    let liked = [t("Fairuz"), t("Fairuz, Ziad Rahbani"), t("Amr Diab")];
    let played = [Played { track: t("Fairuz & Ziad"), plays: 3, last: 0 }, Played { track: t("Amr Diab"), plays: 5, last: 0 }];
    // Named as RyM's stats name them: the first of "A, B" and of "A & B".
    assert_eq!(artist_numbers("Fairuz", &liked, &played), (2, 3));
    assert_eq!(artist_numbers("Fairuz, Ziad Rahbani", &liked, &played), (2, 3));
    assert_eq!(artist_numbers("Nobody", &liked, &played), (0, 0));
}

#[test]
fn a_chosen_frame_limit_is_kept() {
    use super::{fps_choices, fps_step, frame_gap};
    assert_eq!((fps_step(30, 5.0), fps_step(0, 25.0), fps_step(60, 35.0)), (0, 30, 35), "down past 30 is auto again");
    use std::time::Duration;
    let at = |hz: u32| Duration::from_secs(1) / hz;
    assert_eq!(frame_gap(at(240), false, true, 60), at(60));
    assert_eq!(frame_gap(at(240), true, true, 120), at(120), "a chosen number wins over the rain's own halving");
    assert_eq!(frame_gap(at(60), false, true, 144), at(60), "never faster than the screen");
    assert_eq!(frame_gap(at(180), true, false, 90), at(30), "rain behind another window stays at 30");
    // What Settings offers: auto, then the screen's rate over 2, 3... down to 30, so each moves evenly.
    assert_eq!(fps_choices(180), [0.0, 30.0, 36.0, 45.0, 60.0, 90.0]);
    assert_eq!(fps_choices(60), [0.0, 30.0]);
    assert_eq!(fps_choices(144), [0.0, 36.0, 48.0, 72.0]);
}

#[test]
fn late_wake_ups_do_not_add_up() {
    use super::pace;
    use std::time::{Duration, Instant};
    let (gap, late) = (Duration::from_micros(11_111), Duration::from_micros(500));
    let start = Instant::now();
    let mut slot = start;
    for _ in 0..100 {
        slot = pace(slot, slot + gap + late, gap);
    }
    assert_eq!(slot - start, gap * 100, "a frame counts from when it was due, not from when it woke");
    // After a stall the next frame counts from now: no burst to catch up.
    assert_eq!(pace(slot, slot + gap * 30, gap), slot + gap * 30);
    // Drawn early (a resize): from now too, or the count would run ahead of the clock.
    assert_eq!(pace(slot, slot + gap / 4, gap), slot + gap / 4);
}

#[test]
fn a_new_list_comes_in_one_row_after_another() {
    use super::entrance;
    assert_eq!(entrance(0.0, 0), 0.0);
    assert!(entrance(0.1, 0) > entrance(0.1, 3), "the later row must lag");
    assert_eq!(entrance(0.3, 0), 1.0);
    // Over for every row once the window stops redrawing for it, however long the list.
    assert_eq!(entrance(super::ENTRANCE, 500), 1.0);
}

#[test]
fn smooth_approach_settles_without_overshoot() {
    let mut x = 0.0;
    for _ in 0..90 {
        super::smooth_approach(&mut x, 120.0, 18.0, 1.0 / 60.0);
        assert!(x <= 120.0, "overshot target: {x}");
    }
    assert_eq!(x, 120.0);
    assert!(!super::smooth_approach(&mut x, 120.0, 18.0, 1.0 / 60.0));
}

#[test]
fn smooth_spring_never_overshoots_target() {
    for dt in [1.0 / 60.0, 1.0 / 30.0] {
        let mut s = super::Spring { x: 1.0, v: 0.0 };
        for _ in 0..120 {
            s.step_smooth(0.0, dt);
            assert!(s.x >= -0.001, "overshot target to {} at dt={dt}", s.x);
        }
        assert!(s.x.abs() < 0.01, "did not settle: {}", s.x);
    }
}

#[test]
fn average_favours_vivid_cover_colour_over_dark_borders() {
    let mut img = image::RgbaImage::new(16, 16);
    for (x, _, p) in img.enumerate_pixels_mut() {
        *p = if x < 8 { image::Rgba([240, 60, 160, 255]) } else { image::Rgba([10, 10, 10, 255]) };
    }
    let c = super::average(&img);
    // Vivid pink should dominate over the black half.
    assert!(c[0] > 200 && c[2] > 130 && c[1] < 80, "got {c:?}");
}

#[test]
fn an_older_session_save_never_writes_over_a_newer_one() {
    let old = super::next_session_ticket();
    let new = super::next_session_ticket();
    let mut wrote = Vec::new();
    // The newer save runs first (threads can do that); the older one must then be dropped.
    assert!(super::write_if_newest(new, || wrote.push("new")));
    assert!(!super::write_if_newest(old, || wrote.push("old")));
    assert_eq!(wrote, ["new"]);
}

fn track(id: &str) -> Track {
    Track {
        video_id: id.into(),
        title: id.into(),
        artist: "a".into(),
        album: String::new(),
        duration: "3:00".into(),
        thumb: None,
        album_id: None,
        artist_id: None,
        link: None,
    }
}

#[test]
fn reads_theme_lines() {
    let got: Vec<_> = super::theme_values("\u{feff}style = \"solid\"\n# a comment\nstyle = \"frosted\" # after\nblur=12\nwindow_width = 1280\nwindow_height = 800\nlight_mode = true\nrain_on = true\nnonsense\n").collect();
    assert_eq!(got, [("style", "solid"), ("style", "frosted"), ("blur", "12"), ("window_width", "1280"), ("window_height", "800"), ("light_mode", "true"), ("rain_on", "true")]);
}

#[test]
fn cache_key_distinguishes_non_ascii_artists() {
    let a = super::cache_key("artist:فيروز");
    let b = super::cache_key("artist:أصالة");
    assert_ne!(a, b);
    assert_eq!(a.len(), 16);
}

#[test]
fn grid_metrics_stay_valid_across_widths() {
    let (cols_narrow, cw_narrow, ch_narrow, _, _) = super::grid_metrics(300.0, 1.0);
    assert!(cols_narrow >= 2 && cw_narrow >= 120.0 && ch_narrow > cw_narrow);
    let (cols_wide, cw_wide, _, _, x0) = super::grid_metrics(1600.0, 1.0);
    assert_eq!(cols_wide, 6);
    assert!(cw_wide >= 120.0 && x0 >= 48.0);
}

#[test]
fn queued_songs_stay_queued_when_their_list_is_read_again() {
    let queued = vec![track("b"), track("gone")];
    let mut tracks = vec![track("c"), track("b"), track("d")];
    let queue = super::keep_queue(&mut tracks, queued);
    let ids: Vec<&str> = queue.iter().map(|&i| tracks[i].video_id.as_str()).collect();
    assert_eq!(ids, ["b", "gone"], "in their order, and one that left the list is still there to play");
    assert_eq!(tracks.len(), 4);
}

#[test]
fn keep_playing_preserves_current_track() {
    let mut tracks = vec![track("a"), track("b")];
    // Current track "b" is already in the new list at index 1.
    let idx = super::keep_playing(&mut tracks, 1, vec![track("c"), track("b"), track("d")]);
    assert_eq!(idx, 1);
    assert_eq!(tracks.len(), 3);

    // Current track "b" is missing from the new list: prepended at index 0.
    let idx = super::keep_playing(&mut tracks, 1, vec![track("x"), track("y")]);
    assert_eq!(idx, 0);
    assert_eq!(tracks[0].video_id, "b");
    assert_eq!(tracks.len(), 3);

    // Empty old list: starts at 0.
    let mut empty = Vec::new();
    let idx = super::keep_playing(&mut empty, 0, vec![track("z")]);
    assert_eq!(idx, 0);
    assert_eq!(empty[0].video_id, "z");
}

#[test]
fn settings_tabs_and_rows_are_clickable_nodes() {
    use super::{Page, Shelf, a11y::SETTING_BASE, build_a11y_tree};
    let items = vec![("Sound".to_string(), true), ("Automix DJ: Off".to_string(), false)];
    let build = |page| build_a11y_tree(page, Shelf::Recent, false, "", "", &[], false, None, &[], &[], &[], &items, 0, false);
    let tree = build(Page::Settings);
    for (i, (label, on)) in items.iter().enumerate() {
        let node = tree.nodes.iter().find(|(id, _)| id.0 == SETTING_BASE + i as u64).map(|(_, n)| n).expect("a node per item");
        assert_eq!((node.label(), node.is_selected()), (Some(label.as_str()), Some(*on)));
        assert!(node.supports_action(accesskit::Action::Click));
    }
    assert!(!build(Page::Songs).nodes.iter().any(|(id, _)| id.0 >= SETTING_BASE), "Settings only");
}

#[test]
fn a11y_tree_builds_valid_nodes() {
    let songs = vec!["فيروز · نسم علينا الهوى".to_string(), "كاظم الساهر · زيديني عشقاً".to_string()];
    let tree = super::build_a11y_tree(super::Page::Songs, super::Shelf::Recent, true, "فيروز", "فيروز · نسم علينا الهوى", &songs, false, Some(1), &[], &[], &[], &[], 0, true);
    assert_eq!(tree.focus, accesskit::NodeId(super::a11y::SONG_BASE + 1));
    assert!(tree.nodes.iter().any(|(id, n)| *id == super::a11y::ROOT && n.label() == Some("RyM Engine")));
    assert!(tree.nodes.iter().any(|(id, n)| *id == super::a11y::PLAY && n.label() == Some("إيقاف مؤقت")));
    assert!(tree.nodes.iter().any(|(id, n)| *id == super::a11y::SEARCH && n.value() == Some("فيروز")));

    let en = super::build_a11y_tree(super::Page::Songs, super::Shelf::Recent, false, "", "", &songs, false, None, &[], &[], &[], &[], 0, false);
    assert!(en.nodes.iter().any(|(id, n)| *id == super::a11y::PLAY && n.label() == Some("Play")));
    assert!(en.nodes.iter().any(|(id, n)| *id == super::a11y::SEARCH && n.label() == Some("Search YouTube Music")));
}

#[test]
fn a11y_tree_has_the_queue_and_the_settings() {
    let songs = vec!["a".to_string(), "b".to_string()];
    let queue = vec!["b".to_string()];
    let sliders = vec![("Blur".to_string(), 6.0, 0.0, 40.0)];
    #[cfg(target_os = "linux")]
    assert_eq!(super::hyprglass_config([24.0, 30.0, 0.08]), "hl.plugin.hyprglass.config({ blur_strength = 2.00, refraction_strength = 0.50, chromatic_aberration = 0.50 })");
    let build = |page| super::build_a11y_tree(page, super::Shelf::Recent, false, "", "", &songs, false, None, &queue, &sliders, &[], &[], 1, true);
    let has = |t: &accesskit::TreeUpdate, id: u64| t.nodes.iter().any(|(n, _)| *n == accesskit::NodeId(id));

    let q = build(super::Page::Queue);
    assert!(has(&q, super::a11y::QUEUE_BASE) && !has(&q, super::a11y::SONG_BASE) && !has(&q, super::a11y::SLIDER_BASE));

    let s = build(super::Page::Settings);
    let blur = s.nodes.iter().find(|(n, _)| *n == accesskit::NodeId(super::a11y::SLIDER_BASE)).map(|(_, n)| n).unwrap();
    assert_eq!((blur.numeric_value(), blur.max_numeric_value()), (Some(6.0), Some(40.0)));
    assert!(has(&s, super::a11y::STYLE_BASE + 1) && !has(&s, super::a11y::QUEUE_BASE) && !has(&s, super::a11y::SONG_BASE));

    let songs_page = build(super::Page::Songs);
    assert!(has(&songs_page, super::a11y::SONG_BASE + 1) && !has(&songs_page, super::a11y::SLIDER_BASE));
}

#[test]
fn the_javascript_row_says_what_was_chosen_and_what_ran() {
    let took = std::time::Duration::from_millis(220);
    assert_eq!(super::js_engine(false, false, None), "Built-in");
    assert_eq!(super::js_engine(false, true, Some(("Built-in", took))), "Node.js  ·  last: Built-in 0.22 s");
    assert_eq!(super::js_engine(true, false, Some(("Node.js", took))), "المدمج  ·  آخر مرة Node.js 0.22 ث");
}

#[test]
fn next_choice_cycles() {
    let list = [5.0, 10.0, 15.0, 30.0];
    assert_eq!(super::next_choice(5.0, &list), 10.0);
    assert_eq!(super::next_choice(30.0, &list), 5.0);
    assert_eq!(super::next_choice(7.0, &list), 10.0, "a value RyM's own app set (not in the list) goes to the next one up");
    assert_eq!(super::next_choice(99.0, &list), 5.0);
}

#[test]
fn pages_per_style() {
    assert_eq!(super::Page::pages(super::EXPRESSIVE).len(), 5);
    assert!(super::Page::pages(super::EXPRESSIVE)[0] == super::Page::Home);
    assert_eq!(super::Page::pages(0).len(), 4);
    assert!(super::Page::pages(0)[0] == super::Page::Home);
    assert!(!super::Page::pages(0).contains(&super::Page::Queue));
}

#[test]
fn the_queue_does_not_keep_the_tab_animating() {
    use super::{Page, Spring, tab_moving};
    // On the queue (not a tab) after the library tab: the capsule stays put, nothing to draw.
    let resting = Spring { x: 2.0, v: 0.0 };
    assert!(!tab_moving(0, Page::Queue, &resting));
    // Going to the home tab from there: it does slide.
    assert!(tab_moving(0, Page::Home, &resting));
    assert!(!tab_moving(0, Page::Songs, &resting));
}

#[test]
fn page_by_number_is_safe() {
    use super::{EXPRESSIVE, Page, page_by_number};
    assert!(page_by_number(EXPRESSIVE, 1) == Some(Page::Home));
    assert!(page_by_number(EXPRESSIVE, 5) == Some(Page::Settings));
    assert!(page_by_number(0, 5).is_none());
    assert!(page_by_number(0, 1) == Some(Page::Home));
    assert!(page_by_number(0, 3) == Some(Page::Songs));
    assert!(page_by_number(EXPRESSIVE, 0).is_none());
}

#[test]
fn home_cards_are_clickable_nodes() {
    use super::{EXPRESSIVE, Page, Shelf, a11y::HOME_BASE, build_a11y_tree};
    let cards = vec!["أغنية 1".to_string(), "فيروز".to_string()];
    let on_home = build_a11y_tree(Page::Home, Shelf::Recent, false, "", "", &[], false, None, &[], &[], &cards, &[], EXPRESSIVE, true);
    for (i, name) in cards.iter().enumerate() {
        let node = on_home.nodes.iter().find(|(id, _)| id.0 == HOME_BASE + i as u64).map(|(_, n)| n).expect("a node per card");
        assert_eq!(node.label(), Some(name.as_str()));
        assert!(node.supports_action(accesskit::Action::Click));
    }
    let on_songs = build_a11y_tree(Page::Songs, Shelf::Recent, false, "", "", &[], false, None, &[], &[], &cards, &[], EXPRESSIVE, true);
    assert!(!on_songs.nodes.iter().any(|(id, _)| id.0 >= HOME_BASE), "the cards belong to the Home page only");
}

#[test]
fn expressive_rows_fill_the_page() {
    use super::list_width;
    assert_eq!(list_width(true, 800.0, 1.0), 704.0, "48 of margin on each side");
    assert_eq!(list_width(false, 800.0, 1.0), 544.0, "the glass keeps its column");
    assert_eq!(list_width(true, 100.0, 1.0), 280.0, "still pressable in a sliver");
}

#[test]
fn the_side_list_shrinks_to_fit_above_the_search() {
    use super::side_step;
    assert_eq!(side_step(900.0, 11, 1.0), 48.0, "roomy: as designed");
    let step = side_step(400.0, 11, 1.0);
    assert!(step * 11.0 <= 400.0 && step >= 30.0, "{step}");
    assert_eq!(side_step(100.0, 11, 1.0), 30.0, "never too thin to press: the rest is clipped");
}

#[test]
fn a_song_from_a_card_joins_the_list_once() {
    let song = |id: &str| rymplayer::api::Track { video_id: id.into(), title: id.into(), artist: String::new(), album: String::new(), duration: String::new(), thumb: None, album_id: None, artist_id: None, link: None };
    let mut list = vec![song("a"), song("b")];
    assert_eq!(super::row_of(&mut list, song("b")), 1);
    assert_eq!(super::row_of(&mut list, song("c")), 2);
    assert_eq!(super::row_of(&mut list, song("c")), 2);
    assert_eq!(list.len(), 3);
}

#[test]
fn names_are_unique_in_the_tree() {
    let t = super::build_a11y_tree(super::Page::Home, super::Shelf::Recent, false, "", "", &[], false, None, &[], &[], &[], &[], super::EXPRESSIVE, true);
    assert_eq!(t.nodes.iter().filter(|(_, n)| n.role() == accesskit::Role::Tab).count(), 5);
    let (pages, shelves) = (super::a11y::PAGE_BASE..super::a11y::PAGE_BASE + 5, super::a11y::SHELF_BASE..super::a11y::SHELF_BASE + 6);
    let mut names: Vec<String> = t.nodes.iter().filter(|(id, _)| pages.contains(&id.0) || shelves.contains(&id.0)).filter_map(|(_, n)| n.label().map(str::to_string)).collect();
    let all = names.len();
    names.sort();
    names.dedup();
    assert_eq!(names.len(), all, "two tabs or shelves share a name");
}

#[test]
fn saving_the_config_keeps_what_the_other_app_changed() {
    let j = |s: &str| serde_json::from_str::<serde_json::Value>(s).unwrap();
    // This window changed `b`; RyM changed `a` and `c` since it was read.
    let merged = super::merge_config(&j(r#"{"a":1,"b":2,"c":3}"#), &j(r#"{"a":1,"b":9,"c":3}"#), j(r#"{"a":7,"b":2,"c":8}"#));
    assert_eq!(merged, j(r#"{"a":7,"b":9,"c":8}"#));
}

#[test]
fn local_songs_have_no_video() {
    // A file name with `&` must never reach a command line as a video link.
    let song = |id: &str| rymplayer::api::Track { video_id: id.into(), title: String::new(), artist: String::new(), album: String::new(), duration: String::new(), thumb: None, album_id: None, artist_id: None, link: None };
    assert!(!super::has_video(&song("file:C:\\Music\\x&calc&.mp3")));
    assert!(super::has_video(&song("lYBUbBu4W08")));
}

#[test]
fn the_networks_answer_goes_under_the_local_matches_and_plays_only_untouched() {
    use super::{LocalShown, add_online};
    let song = |id: &str| rymplayer::api::Track { video_id: id.into(), title: String::new(), artist: String::new(), album: String::new(), duration: String::new(), thumb: None, album_id: None, artist_id: None, link: None };
    let ids = |list: &[rymplayer::api::Track]| list.iter().map(|t| t.video_id.clone()).collect::<Vec<_>>();
    let mut list = vec![song("now"), song("file:a")];
    let shown = LocalShown { search: 1, page: super::Page::Songs, shelf: super::Shelf::Home, title: "t".into(), ids: ids(&list), rows: 2, ticket: 7, queue: Vec::new() };
    assert!(shown.listed(&list, Some("t")));
    assert!(!shown.listed(&list, None), "another view");
    assert!(!shown.listed(&list[..1], Some("t")), "another list");
    assert!(!shown.picked(7, None, &[]));
    assert!(shown.picked(8, None, &[]) && shown.picked(7, Some(1), &[]) && shown.picked(7, None, &[1]));
    // The first online song plays, never a local one; no row moves and none is listed twice.
    // The queue's rows go with the queue.
    list.push(song("queued"));
    assert!(shown.listed(&list, Some("t")), "adding to the queue doesn't replace the list");
    assert_eq!(add_online(&mut list, 2, vec![song("x"), song("now")], false), Some(2));
    assert_eq!(ids(&list), ["now", "file:a", "x"]);
    // Picked something meanwhile: nothing plays and nothing is taken out.
    assert_eq!(add_online(&mut list, 2, vec![song("y")], true), None);
    assert_eq!(ids(&list), ["now", "file:a", "x", "y"]);
}

#[test]
fn rejected_local_hits_invalidate_only_their_own_network_reply() {
    let mut current = 7;
    assert!(super::cancel_search(&mut current, 7));
    assert_ne!(current, 7);
    let next_search = current + 1;
    current = next_search;
    assert!(!super::cancel_search(&mut current, 7));
    assert_eq!(current, next_search);
}

#[test]
fn a_song_ending_doesnt_count_as_the_users_choice_for_a_waiting_search() {
    use super::{carried, Page, SearchOrigin, Shelf};
    let at = |ticket, queue: Vec<usize>| SearchOrigin { search: 1, page: Page::Songs, shelf: Shelf::Home, title: None, playlists: 0, ticket, kb_row: None, queue };
    // The song ended and the queue's first one opened: the search is still the user's.
    assert!(carried(at(7, vec![1]), &at(7, vec![1]), at(8, Vec::new())) == at(8, Vec::new()));
    // The user had picked another song before it ended: that stays their choice.
    assert!(carried(at(7, Vec::new()), &at(9, Vec::new()), at(10, Vec::new())) == at(7, Vec::new()));
}

#[test]
fn a_search_keeps_the_view_and_selection_from_before_the_reply() {
    use super::{Page, SearchOrigin, Shelf};
    let sheet = || SearchOrigin { search: 1, page: Page::Songs, shelf: Shelf::Home, title: None, playlists: 0, ticket: 7, kb_row: None, queue: Vec::new() };
    let origin = sheet();
    assert!(origin == sheet());
    assert!(origin != SearchOrigin { ticket: 8, ..sheet() });
    assert!(origin != SearchOrigin { queue: vec![1], ..sheet() });
    assert!(origin != SearchOrigin { kb_row: Some(1), ..sheet() });
    assert!(origin != SearchOrigin { page: Page::Queue, ..sheet() });
    assert!(origin != SearchOrigin { shelf: Shelf::Liked, ..sheet() });
}

#[test]
fn an_empty_list_has_no_next_song() {
    use super::song_after;
    assert_eq!(song_after(0, 1, 0), None);
    assert_eq!(song_after(0, -1, 3), Some(2));
    assert_eq!(song_after(2, 1, 3), Some(0));
}

#[test]
fn pick_next_respects_repeat_and_shuffle() {
    use super::{Repeat, pick_next_index};
    assert_eq!(pick_next_index(2, 3, false, Repeat::Off, 0), None);
    assert_eq!(pick_next_index(2, 3, false, Repeat::All, 0), Some(0));
    assert_eq!(pick_next_index(1, 3, false, Repeat::One, 0), Some(1));
    let shuf = pick_next_index(1, 5, true, Repeat::All, 42).unwrap();
    assert_ne!(shuf, 1);
    assert!(shuf < 5);
}
