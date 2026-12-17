//! The layout's check.

use super::*;

/// Draws the window with sample songs into a PNG with the software renderer (no window).
pub(super) fn render_sample(out: &str, page: i32, theme_index: i32) {
    use slint::platform::software_renderer::{MinimalSoftwareWindow, PremultipliedRgbaColor, RepaintBufferType};
    // A clock of its own, so animations can be stepped through (a second between frames).
    static CLOCK: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    struct Headless(Rc<MinimalSoftwareWindow>);
    impl slint::platform::Platform for Headless {
        fn create_window_adapter(&self) -> Result<Rc<dyn slint::platform::WindowAdapter>, slint::PlatformError> {
            Ok(self.0.clone())
        }
        fn duration_since_start(&self) -> Duration {
            Duration::from_millis(CLOCK.load(std::sync::atomic::Ordering::Relaxed))
        }
    }
    // RYM_RENDER_SIZE=1636x896: another window size.
    let (w, h) = std::env::var("RYM_RENDER_SIZE").ok().and_then(|v| v.split_once('x').and_then(|(a, b)| Some((a.parse().ok()?, b.parse().ok()?)))).unwrap_or((1600u32, 1024u32));
    let window = MinimalSoftwareWindow::new(RepaintBufferType::NewBuffer);
    let _ = slint::platform::set_platform(Box::new(Headless(window.clone())));
    let ui = AppWindow::new().expect("window");
    let app = ui.global::<App>();
    ui.global::<Theme>().set_index(theme_index);
    // RyM Expressive: the sample cover's purple as its seed.
    // Extra words after the page: a color theme's name, "vinyl", "aurora", "light".
    let extras: Vec<String> = std::env::args().skip_while(|a| a != "--render").skip(4).collect();
    expressive_colors(&ui.global::<Theme>(), slint::Color::from_rgb_u8(0x8e, 0x44, 0xad), extras.iter().any(|e| e == "light"));
    // "arabic": the Arabic words and the layout turned around.
    let arabic = extras.iter().any(|e| e == "arabic");
    if arabic {
        rymplayer::i18n::set_arabic(true);
        ui.global::<Ui>().set_rtl(true);
    }
    windows_font(&ui);
    let preset = extras.iter().find_map(|e| rymplayer::themes::preset(e));
    paint(&ui.global::<Theme>(), preset.as_ref());
    ui.global::<Theme>().set_vinyl(extras.iter().any(|e| e == "vinyl"));
    ui.global::<Theme>().set_aurora(extras.iter().any(|e| e == "aurora"));
    // "titlebar": Linux's own title bar (glass with Liquid Glass).
    app.set_own_titlebar(extras.iter().any(|e| e == "titlebar"));
    // "compact": RyM Side's library with icons only.
    app.set_side_compact(extras.iter().any(|e| e == "compact"));
    // "liquid1" / "liquid2": Liquid Glass on the panels / everywhere.
    // "seethrough": Windows' glass took (the window's backgrounds go see-through).
    app.set_see_through(extras.iter().any(|e| e == "seethrough"));
    ui.global::<Theme>().set_liquid(if extras.iter().any(|e| e == "liquid2") { 2 } else if extras.iter().any(|e| e == "liquid1") { 1 } else { 0 });
    // "toast": the notice with its Undo button.
    if extras.iter().any(|e| e == "toast") {
        if arabic {
            // A Latin title with brackets inside an Arabic sentence, set apart.
            app.set_toast(format!("{}: {}", tr("Added to queue"), iso("Numb (Live) - Linkin Park")).into());
            app.set_toast_action(tr("Undo").into());
        } else {
            app.set_toast("Removed from the queue: Paper Moons".into());
            app.set_toast_action("Undo".into());
        }
    }
    ui.global::<Theme>().set_energy(0.6);
    ui.global::<Theme>().set_vu_l(0.62);
    ui.global::<Theme>().set_vu_r(0.55);
    app.on_tr(|s| tr_any(&s).into());
    if let Ok(img) = image::load_from_memory(APP_ICONS[0].2) {
        let img = img.resize_to_fill(128, 128, image::imageops::FilterType::Lanczos3).to_rgba8();
        app.set_app_icon(slint::Image::from_rgba8(slint::SharedPixelBuffer::clone_from_slice(img.as_raw(), img.width(), img.height())));
    }
    // Sample cover art: a diagonal gradient from the color to a shifted one, a soft sun, two hills.
    let art = |r: u8, g: u8, b: u8| -> Pixels {
        let n = 256u32;
        let (r2, g2, b2) = (b.saturating_add(40), r / 2 + 30, g.saturating_add(70));
        let mut px = Vec::with_capacity((n * n * 4) as usize);
        for y in 0..n {
            for x in 0..n {
                let (fx, fy) = (x as f32 / n as f32, y as f32 / n as f32);
                let t = (fx + fy) / 2.0;
                let mix = |a: u8, c: u8| a as f32 + (c as f32 - a as f32) * t;
                let (mut cr, mut cg, mut cb) = (mix(r, r2), mix(g, g2), mix(b, b2));
                let d = ((fx - 0.68).powi(2) + (fy - 0.34).powi(2)).sqrt();
                let sun = (1.0 - d / 0.2).clamp(0.0, 1.0);
                cr += (255.0 - cr) * sun * 0.75;
                cg += (235.0 - cg) * sun * 0.75;
                cb += (205.0 - cb) * sun * 0.6;
                let (near, far) = (0.84 + 0.05 * (fx * 4.0 + 1.3).cos(), 0.72 + 0.06 * (fx * 6.0).sin());
                // Soft edges (a pixel and a half), not stairs.
                let edge = |line: f32| ((fy - line) * n as f32 / 1.5).clamp(0.0, 1.0);
                let shade = 1.0 - 0.4 * edge(far) - 0.25 * edge(near);
                px.extend_from_slice(&[(cr * shade).clamp(0.0, 255.0) as u8, (cg * shade).clamp(0.0, 255.0) as u8, (cb * shade).clamp(0.0, 255.0) as u8, 255]);
            }
        }
        (n, n, px)
    };
    let swatch = |r: u8, g: u8, b: u8| to_image(art(r, g, b));
    app.set_has_song(true);
    app.set_title("Golden Hour".into());
    app.set_artist("Nora Vale, feat. Kian".into());
    let mut cover = art(70, 60, 170);
    if preset.as_ref().is_some_and(|t| t.muted) {
        rymplayer::themes::mute(&mut cover.2);
    }
    let lights = rymplayer::themes::cover_colors(&cover.2, 4);
    let color = |c: (u8, u8, u8)| slint::Color::from_rgb_u8(c.0, c.1, c.2);
    if let [l1, l2, l3, l4] = lights[..] {
        let theme = ui.global::<Theme>();
        theme.set_a1(color(l1));
        theme.set_a2(color(l2));
        theme.set_a3(color(l3));
        theme.set_a4(color(l4));
        theme.set_cover_color(color(l1));
    }
    let soft = image::RgbaImage::from_raw(cover.0, cover.1, cover.2.clone()).map(|img| image::imageops::blur(&image::imageops::resize(&img, 96, 96, image::imageops::FilterType::Triangle), 7.0));
    app.set_backdrop(soft.map(|s| to_image((s.width(), s.height(), s.into_raw()))).unwrap_or_default());
    app.set_cover(to_image(cover));
    app.set_liked(true);
    app.set_playing(true);
    app.set_duration(205.0);
    app.set_position(62.0);
    app.set_pos_text("1:02".into());
    app.set_len_text("3:25".into());
    app.set_volume(0.5);
    app.set_wave(ModelRc::from(Rc::new(VecModel::from(wave_for("seasons")))));
    app.set_artist_name("Nora Vale".into());
    let song = |t: &str, a: &str, c: Image| Song { key: "q:1".into(), title: t.into(), artist: a.into(), cover: c, liked: false, playing: false, video: false, why: SharedString::new() };
    app.set_queue(ModelRc::from(Rc::new(VecModel::from(vec![
        song("Paper Moons", "The Lanterns", swatch(40, 90, 120)),
        song("Neon Rain", "Kairo", swatch(200, 20, 30)),
        song("Slow Tide", "Mira Sol", swatch(120, 120, 120)),
        song("ليل بغداد", "فرقة النخيل", swatch(60, 110, 70)),
    ]))));
    // Page 5: a long list (300 songs), of which the window makes only the first 80.
    let long: Vec<Song> = (0..300).map(|i| song(&format!("Song {}", i + 1), "Lumen", swatch((i * 37 % 200) as u8 + 30, 60, 120))).collect();
    app.set_list_title("Liked songs".into());
    app.set_list_view(ModelRc::from(Rc::new(VecModel::from(long[..LIST_WINDOW].to_vec()))));
    app.set_list(ModelRc::from(Rc::new(VecModel::from(long))));
    let card = |t: &str, a: &str, c: Image| Card { key: "s:0".into(), title: t.into(), sub: a.into(), cover: c };
    let cards = vec![
        card("Afterglow", "Lumen", swatch(30, 30, 30)),
        card("Quiet Streets", "Ana Rey", swatch(110, 100, 90)),
        card("Skyline", "Orbit 9", swatch(70, 90, 160)),
        card("Driftwood", "Sana", swatch(90, 50, 50)),
    ];
    app.set_similar(ModelRc::from(Rc::new(VecModel::from(cards.clone()))));
    app.set_same_artist(ModelRc::from(Rc::new(VecModel::from(cards))));
    app.set_page(page);
    app.set_settings(ModelRc::from(Rc::new(VecModel::from(vec![
        Setting { id: "".into(), kind: 4, title: "Look".into(), about: "".into(), on: false, value: "".into() },
        Setting { id: "theme".into(), kind: 1, title: "Theme".into(), about: "".into(), on: false, value: "RyM Dusk".into() },
        Setting { id: "automix".into(), kind: 0, title: "Smart Automix".into(), about: "Songs blend like a DJ mix".into(), on: true, value: "".into() },
        Setting { id: "alarm-time".into(), kind: 2, title: "Time".into(), about: "Like 07:30".into(), on: false, value: "07:30".into() },
        Setting { id: "ytdlp".into(), kind: 3, title: "Update yt-dlp".into(), about: "".into(), on: false, value: "Update".into() },
    ]))));
    app.set_kinds(ModelRc::from(Rc::new(VecModel::from(vec![
        Bar { label: "Songs".into(), value: 0.7, text: "70%".into() },
        Bar { label: "Husseini".into(), value: 0.3, text: "30%".into() },
    ]))));
    app.set_suggestions(ModelRc::from(Rc::new(VecModel::from(vec![
        Suggest { text: "lo-fi night".into(), history: true },
        Suggest { text: "قصائد حسينية".into(), history: false },
    ]))));
    app.set_query("ta".into());
    let shelf_cards = Rc::new(VecModel::from(vec![card("Afterglow", "Lumen", swatch(30, 30, 30)), card("Skyline", "Orbit 9", swatch(70, 90, 160))]));
    app.set_home(ModelRc::from(Rc::new(VecModel::from(vec![Shelf { title: "For you".into(), cards: ModelRc::from(shelf_cards.clone()) }, Shelf { title: "حسيني لك".into(), cards: ModelRc::from(shelf_cards) }]))));
    // RyM Expressive's Home top: sample pills and a week.
    app.set_jump(ModelRc::from(Rc::new(VecModel::from((0..9).map(|i| { let mut c = if i % 2 == 0 { card("Afterglow", "Lumen", swatch(30, 30, 30)) } else { card("Skyline", "Orbit 9", swatch(70, 90, 160)) }; c.key = format!("j:{i}").into(); c }).collect::<Vec<Card>>()))));
    app.set_week_bars(ModelRc::from(Rc::new(VecModel::from(vec![0.3f32, 0.55, 0.2, 0.8, 0.45, 0.1, 1.0]))));
    app.set_week_days(ModelRc::from(Rc::new(VecModel::from(["W", "T", "F", "S", "S", "M", "T"].map(SharedString::from).to_vec()))));
    app.set_week_total("5 h 54 min".into());
    app.set_week_plays("131".into());
    app.set_week_avg("50 min".into());
    app.set_week_top("Golden Hour".into());
    app.set_week_top_sub("Nora Vale · 12 plays".into());
    app.set_show_lyrics(page == 9);
    app.set_close_ask(page == 7);
    // Page 8: the lyrics stage.
    app.set_stage(page == 8);
    app.set_line_progress(0.5);
    app.set_sources(ModelRc::from(Rc::new(VecModel::from(vec![SharedString::from("LRCLIB"), SharedString::from("NetEase"), SharedString::from("YouTube Music")]))));
    app.set_source_at(1);
    // The Translation button, on (the sample lines have their translation).
    app.set_lyrics_translatable(true);
    app.set_translate_on(true);
    app.set_lyrics(ModelRc::from(Rc::new(VecModel::from(vec![
        LyricLine { rtl: false, text: "夜に駆ける".into(), tr: "Racing into the night".into(), ro: "Yoru ni kakeru".into(), state: 2, ..Default::default() },
        LyricLine { rtl: false, text: "沈むように溶けてゆくように".into(), tr: "As if sinking, as if melting".into(), ro: "Shizumu yō ni tokete yuku yō ni".into(), state: 1, sung: "沈むように".into(), left: "溶けてゆくように".into(), picked: true },
        LyricLine { rtl: false, text: "二人だけの空が広がる夜に".into(), tr: "".into(), ro: "".into(), state: 0, ..Default::default() },
        LyricLine { rtl: true, text: "يا حسين يا مظلوم".into(), tr: "".into(), ro: "".into(), state: 0, ..Default::default() },
    ]))));
    // "desk": the desktop widget alone, over a night-sky wallpaper.
    if extras.iter().any(|e| e == "desk") {
        let d = DeskWindow::new().expect("widget");
        d.set_song("Golden Hour".into());
        d.set_artist("Nora Vale".into());
        d.set_cover(to_image(art(70, 60, 170)));
        d.set_playing(true);
        let song = |t: &str, a: &str, c: Image| Song { key: "q:1".into(), title: t.into(), artist: a.into(), cover: c, liked: false, playing: false, video: false, why: SharedString::new() };
        d.set_next(ModelRc::from(Rc::new(VecModel::from(vec![
            song("Paper Moons", "The Lanterns", swatch(40, 90, 120)),
            song("Neon Rain", "Kairo", swatch(200, 20, 30)),
            song("Slow Tide", "Mira Sol", swatch(120, 120, 120)),
            song("ليل بغداد", "فرقة النخيل", swatch(60, 110, 70)),
        ]))));
        d.show().expect("show");
        // "desk cd": the CD-only look (220 px).
        let cd = extras.iter().any(|e| e == "cd");
        d.set_cd_only(cd);
        let (dw, dh) = if cd { (312u32, 312u32) } else { (530u32, 330u32) };
        window.set_size(slint::PhysicalSize::new(dw, dh));
        let mut buf = vec![PremultipliedRgbaColor::default(); (dw * dh) as usize];
        for _ in 0..3 {
            CLOCK.fetch_add(1000, std::sync::atomic::Ordering::Relaxed);
            slint::platform::update_timers_and_animations();
            window.request_redraw();
            window.draw_if_needed(|r| {
                r.render(&mut buf, dw as usize);
            });
        }
        let mut img = image::RgbaImage::new(dw, dh);
        for (i, p) in buf.iter().enumerate() {
            let (x, y) = (i as u32 % dw, i as u32 / dw);
            // The wallpaper: a dark blue night, the widget drawn over it (premultiplied colors).
            let (br, bg, bb) = (8.0 + y as f32 * 0.05, 12.0 + y as f32 * 0.04, 28.0 + y as f32 * 0.08);
            let a = 1.0 - p.alpha as f32 / 255.0;
            img.put_pixel(x, y, image::Rgba([(p.red as f32 + br * a) as u8, (p.green as f32 + bg * a) as u8, (p.blue as f32 + bb * a) as u8, 255]));
        }
        img.save(out).expect("png");
        println!("saved {out}");
        return;
    }
    ui.show().expect("show");
    window.set_size(slint::PhysicalSize::new(w, h));
    let mut buf = vec![PremultipliedRgbaColor::default(); (w * h) as usize];
    // Twice: the first frame lays out, the second has the scale in place.
    for _ in 0..3 {
        CLOCK.fetch_add(1000, std::sync::atomic::Ordering::Relaxed);
        slint::platform::update_timers_and_animations();
        window.request_redraw();
        window.draw_if_needed(|r| {
            r.render(&mut buf, w as usize);
        });
    }
    // Its own alpha: a see-through window shows what it lets through.
    let mut img = image::RgbaImage::new(w, h);
    for (i, p) in buf.iter().enumerate() {
        img.put_pixel(i as u32 % w, i as u32 / w, image::Rgba([p.red, p.green, p.blue, p.alpha]));
    }
    img.save(out).expect("png");
    println!("saved {out}");
}
