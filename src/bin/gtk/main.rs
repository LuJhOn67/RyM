#![windows_subsystem = "windows"]
//! The GTK 4 window app, laid out like the iced one: an icon rail on the left, the page in the
//! middle (home shelves of cards, song lists with covers, library, history, settings), lyrics
//! that slide in on the right, and a slim player bar with the cover at the bottom. Same themes
//! as the iced app (shared `gui_theme` setting).
//! Build: `cargo build --release --features gtk-ui --bin RymPlayer-GTK`.

use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet};
use std::future::Future;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::mpsc::{self, Receiver, Sender};
use std::time::{Duration, Instant};

use gtk::prelude::*;
use gtk::{Align, Application, ApplicationWindow, Button, CssProvider, HeaderBar, Label, Orientation, Scale, gdk, glib};
use rymplayer::i18n::{count, iso, tr};
use rymplayer::api::{self, Api, LIKED_ID, Link, Playlist, Track};
use rymplayer::audio::Audio;
use rymplayer::player_core as core;

mod fx_view;
use rymplayer::config::{Config, Source};
use rymplayer::likes::{Likes, SYNC_EVERY};
use rymplayer::lyrics::Lyrics;
use rymplayer::{feed, fmt_time, login, page_cache, parse_duration, stream, vlc};

mod helpers;
mod window;
mod navigation;
mod pages;
mod updates;
mod plugins;
mod likes;
mod playback;
mod results;
use helpers::*;
use window::*;
use navigation::*;
use pages::*;
use updates::*;
use plugins::*;
use likes::*;
use playback::*;
use results::*;

const APP_ID: &str = "com.rymplayer.Gtk";
/// Cover sizes requested from Google (pixels; drawn at about half for sharp HiDPI).
const ROW_PX: u32 = 104;
const CARD_PX: u32 = 160;
const ART_PX: u32 = 300;
/// The big cover on the playing song's page.
const BIG_PX: u32 = 720;

/// Hybrid laptops (a built-in GPU and a fast one): asks the NVIDIA and AMD drivers to run this
/// program on the fast graphics card. The drivers read these from the .exe's exports
/// (build.rs exports them).
#[cfg(windows)]
#[allow(non_upper_case_globals)]
#[unsafe(no_mangle)]
#[used]
pub static NvOptimusEnablement: u32 = 1;
#[cfg(windows)]
#[allow(non_upper_case_globals)]
#[unsafe(no_mangle)]
#[used]
pub static AmdPowerXpressRequestHighPerformance: u32 = 1;

// ---------------------------------------------------------------- themes

/// The iced app's palettes, as CSS colors (same order, so `gui_theme` means the same theme).
struct Theme {
    name: &'static str,
    bg: &'static str,
    surface: &'static str,
    bar: &'static str,
    hover: &'static str,
    selected: &'static str,
    text: &'static str,
    dim: &'static str,
    accent: &'static str,
    pill_bg: &'static str,
    pill_text: &'static str,
    input: &'static str,
    divider: &'static str,
    menu: &'static str,
}

const fn light(name: &'static str, accent: &'static str, bg: &'static str, selected: &'static str) -> Theme {
    Theme {
        name,
        bg,
        surface: "#ffffff",
        bar: "#ffffff",
        hover: "rgba(0,0,0,0.045)",
        selected,
        text: "#282c34",
        dim: "#808691",
        accent,
        pill_bg: accent,
        pill_text: "#ffffff",
        input: "rgba(0,20,60,0.06)",
        divider: "rgba(0,0,0,0.07)",
        menu: "#ffffff",
    }
}

const THEMES: [Theme; 7] = [
    light("Sky", "#4285c4", "#ecf2f8", "rgba(66,133,196,0.13)"),
    light("Mint", "#38a675", "#ecf6f0", "rgba(56,166,117,0.13)"),
    light("Sakura", "#de5e8c", "#faf0f4", "rgba(222,94,140,0.12)"),
    Theme {
        name: "Midnight",
        bg: "#0e1219",
        surface: "#141a23",
        bar: "#11161e",
        hover: "rgba(255,255,255,0.06)",
        selected: "rgba(90,160,255,0.16)",
        text: "#e6ecf4",
        dim: "#8c98aa",
        accent: "#60a6ff",
        pill_bg: "#60a6ff",
        pill_text: "#0a0e14",
        input: "rgba(255,255,255,0.07)",
        divider: "rgba(255,255,255,0.07)",
        menu: "#1e2632",
    },
    Theme {
        name: "Red night",
        bg: "#030303",
        surface: "#0f0e0d",
        bar: "#212121",
        hover: "rgba(255,255,255,0.10)",
        selected: "rgba(255,255,255,0.16)",
        text: "#ffffff",
        dim: "#aaaaaa",
        accent: "#ff0000",
        pill_bg: "#ffffff",
        pill_text: "#030303",
        input: "rgba(255,255,255,0.10)",
        divider: "rgba(255,255,255,0.10)",
        menu: "#3a3431",
    },
    Theme {
        name: "Green night",
        bg: "#000000",
        surface: "#121212",
        bar: "#000000",
        hover: "#1f1f1f",
        selected: "#2a2a2a",
        text: "#ffffff",
        dim: "#b3b3b3",
        accent: "#1ed760",
        pill_bg: "#1ed760",
        pill_text: "#000000",
        input: "#242424",
        divider: "#282828",
        menu: "#282828",
    },
    Theme {
        name: "RyM YTM",
        bg: "#030303",
        surface: "#030303",
        bar: "#212121",
        hover: "rgba(255,255,255,0.10)",
        selected: "rgba(255,255,255,0.14)",
        text: "#ffffff",
        dim: "#aaaaaa",
        accent: "#ff3048",
        pill_bg: "#ffffff",
        pill_text: "#030303",
        input: "rgba(255,255,255,0.10)",
        divider: "rgba(255,255,255,0.10)",
        menu: "#212121",
    },
];

/// The "RyM YTM" theme, which also has its own layout: a side menu with the playlists, big cover
/// shelves, the playing song's own page (its cover zooms in, lyrics and Up next beside it), the
/// progress line across the top of the bar, and colors from the playing song's cover.
const YTM: usize = 6;

fn ytm_layout(theme: usize) -> bool {
    theme % THEMES.len() == YTM
}

const YTM_STYLE: &str = r#"
headerbar.ytm-head { background: @bg@; min-height: 60px; border-bottom: 1px solid @divider@; }
.logo { font-size: 21px; font-weight: 800; color: @text@; }
.logo-dot { background: @accent@; color: #ffffff; border-radius: 999px; min-width: 26px; min-height: 26px; font-size: 11px; }
.ytm .search { background: rgba(255,255,255,0.10); border: 1px solid rgba(255,255,255,0.14); border-radius: 8px; min-height: 40px; }
.side-nav { background: @bg@; padding: 8px; border-right: 1px solid @divider@; }
.side-nav button.nav { background: transparent; border: none; box-shadow: none; border-radius: 8px; padding: 11px 16px; color: @text@; }
.side-nav button.nav:hover { background: @hover@; }
.side-nav button.nav.active { background: @selected@; }
.nav-label { font-size: 15px; }
.side-nav button.pl { background: transparent; border: none; box-shadow: none; border-radius: 8px; padding: 8px 16px; color: @text@; }
.side-nav button.pl:hover { background: @hover@; }
.nav-line { background: @divider@; margin: 10px 16px; }
.ytm .page { background: @bg@; border-radius: 0; }
.ytm .heading { font-size: 30px; }
.ytm .shelf { font-size: 26px; font-weight: 800; margin-top: 22px; }
button.big-card { background: transparent; border: none; box-shadow: none; border-radius: 8px; padding: 0 0 6px 0; color: @text@; }
button.big-card:hover { background: @hover@; }
.ytm stackswitcher button { border-radius: 0; padding: 12px 10px; color: @dim@; font-size: 13px; }
.ytm stackswitcher button:checked { background: transparent; color: @text@; box-shadow: inset 0 -2px @text@; }
.ytm .bar { border-top: none; padding: 0 0 8px 0; }
scale.ytm-progress { padding: 0; margin: 0 0 6px 0; }
scale.ytm-progress trough { min-height: 3px; border-radius: 0; }
scale.ytm-progress highlight { border-radius: 0; }
scale.ytm-progress slider { min-width: 0; min-height: 0; margin: -3px; opacity: 0; transition: all 150ms ease; }
scale.ytm-progress:hover slider { min-width: 13px; min-height: 13px; margin: -6px; opacity: 1; background: @accent@; }
.ytm button.play { background: transparent; color: @text@; min-width: 46px; min-height: 46px; }
.ytm button.play:hover { background: @hover@; }
.ytm .qrow { border-radius: 0; padding: 8px; border-bottom: 1px solid @divider@; }
.ytm .qrow.now { background: @hover@; }
.ytm .qrow.now .title { color: @text@; }
"#;

const STYLE: &str = r#"
window, .rym { background: @bg@; color: @text@; }
/* No shadow around the window: on Windows its room is drawn black, a dark frame around the app. */
window.csd, window.csd:backdrop, window.solid-csd { box-shadow: none; margin: 0; border-radius: 0; outline: none; }
.avatar { border-radius: 999px; }
window.overlay-win, .overlay-win { background: rgba(14,14,18,0.72); border-radius: 16px; }
window.mini-win { border-radius: 14px; border: 1px solid @divider@; }
.overlay-now { color: #ffffff; font-size: 22px; font-weight: 800; }
.overlay-next { color: rgba(255,255,255,0.6); font-size: 15px; font-weight: 600; }
button.src { background: @input@; color: @dim@; border: none; box-shadow: none; border-radius: 14px; padding: 2px 12px; min-height: 0; font-size: 12px; font-weight: 700; }
button.src.on { background: @text@; color: @bg@; }
button.src:disabled { opacity: 0.35; }
button.recent { background: transparent; border: none; box-shadow: none; border-radius: 10px; padding: 6px; color: @text@; }
button.recent:hover { background: @input@; }
menubutton.account > button { background: transparent; border: none; box-shadow: none; border-radius: 999px; padding: 3px; min-height: 0; min-width: 0; }
headerbar { background: @bg@; color: @text@; border: none; box-shadow: none; min-height: 46px; }
headerbar button { color: @text@; }
.rail { background: @bg@; padding: 8px 6px; }
.rail button { background: transparent; border: none; box-shadow: none; border-radius: 12px; padding: 8px 4px; min-width: 64px; color: @dim@; }
.rail button:hover { background: @hover@; color: @text@; }
.rail button.active { background: @selected@; color: @accent@; }
.rail-label { font-size: 11px; }
.page { background: @surface@; border-radius: 14px 0 0 0; }
.search { background: @input@; color: @text@; border: none; border-radius: 20px; min-height: 36px; padding: 0 12px; box-shadow: none; }
.heading { font-size: 22px; font-weight: 800; color: @text@; }
.shelf { font-size: 17px; font-weight: 700; color: @text@; margin-top: 6px; }
.dim { color: @dim@; }
.small { font-size: 12px; }
.title { font-weight: 600; color: @text@; }
button.flat-row { background: transparent; border: none; box-shadow: none; border-radius: 8px; padding: 6px 10px; color: @text@; }
button.flat-row:hover { background: @hover@; }
button.flat-row.playing { background: @selected@; }
button.flat-row.playing .title { color: @accent@; }
button.card { background: transparent; border: none; box-shadow: none; border-radius: 10px; padding: 8px; color: @text@; }
button.card:hover { background: @hover@; }
.cover { border-radius: 6px; background: @input@; }
.cover-big { border-radius: 10px; background: @input@; }
.tile { border-radius: 6px; background: @accent@; color: #ffffff; }
button.pill { background: @pill_bg@; color: @pill_text@; border: none; box-shadow: none; border-radius: 18px; padding: 6px 18px; font-weight: 700; }
button.pill:hover { opacity: 0.9; }
button.ghost { background: @input@; color: @text@; border: none; box-shadow: none; border-radius: 18px; padding: 6px 16px; }
button.icon { background: transparent; border: none; box-shadow: none; border-radius: 20px; padding: 6px; color: @text@; min-width: 32px; min-height: 32px; }
button.icon:hover { background: @hover@; }
button.icon.dim { color: @dim@; }
button.heart { color: @dim@; font-size: 16px; }
button.heart.on { color: @accent@; }
button.play { background: @text@; color: @surface@; border-radius: 22px; min-width: 40px; min-height: 40px; }
button.play:hover { background: @accent@; }
.bar { background: @bar@; border-top: 1px solid @divider@; padding: 8px 14px; }
.lyrics { border-radius: 14px; margin: 10px; padding: 26px 28px; }
.lyric { font-size: 25px; font-weight: 800; padding: 7px 0; transition: color 300ms ease; }
.lyric-tr { font-size: 15px; font-weight: 600; opacity: 0.8; }
.qrow { border-radius: 10px; padding: 6px 8px; transition: background-color 180ms ease, box-shadow 200ms ease, padding 200ms ease; }
.qrow:hover { background: @hover@; }
.qrow.now { background: @selected@; }
.qrow.now .title { color: @accent@; }
.qrow.past { opacity: 0.55; }
.qrow.lifted { background: @menu@; padding: 10px 12px; box-shadow: 0 8px 22px rgba(0,0,0,0.45); }
.qrow.drop-here { box-shadow: inset 0 3px @accent@; }
stackswitcher button { background: transparent; border: none; box-shadow: none; color: @dim@; font-weight: 700; }
stackswitcher button:checked { color: @text@; background: @input@; }
.store-card { background: @input@; border-radius: 12px; padding: 14px 16px; }
.toast { background: @menu@; color: @text@; border-radius: 10px; padding: 10px 16px; margin: 14px; box-shadow: 0 4px 16px rgba(0,0,0,0.3); }
popover > contents { background: @menu@; color: @text@; border-radius: 10px; padding: 6px; }
popover button { background: transparent; border: none; box-shadow: none; color: @text@; padding: 8px 12px; border-radius: 6px; }
popover button:hover { background: @hover@; }
scale trough { background: @divider@; min-height: 4px; border-radius: 3px; }
scale highlight { background: @accent@; border-radius: 3px; }
scale slider { background: @text@; min-width: 12px; min-height: 12px; margin: -4px; border: none; box-shadow: none; }
dropdown button { background: @input@; color: @text@; border: none; box-shadow: none; border-radius: 8px; }
scrollbar slider { background: @dim@; border-radius: 8px; min-width: 6px; }
.np-view { background: @bg@; }
.np-art { border-radius: 6px; box-shadow: 0 20px 60px rgba(0,0,0,0.55); }
.np-art.zoom { animation: np-zoom 450ms cubic-bezier(0.2, 0.8, 0.2, 1); }
@keyframes np-zoom { from { transform: scale(0.8); opacity: 0.3; } to { transform: scale(1); opacity: 1; } }
.page-in { animation: page-in 320ms cubic-bezier(0.22, 1, 0.36, 1); }
@keyframes page-in { from { opacity: 0; transform: translateY(14px); } to { opacity: 1; transform: none; } }
button.np-back { background: rgba(0,0,0,0.35); color: #ffffff; border-radius: 22px; min-width: 40px; min-height: 40px; }
button.np-back:hover { background: rgba(0,0,0,0.55); }
.now-icon { background: rgba(0,0,0,0.55); color: #ffffff; border-radius: 6px; }
"#;

fn css(theme: usize) -> String {
    let t = &THEMES[theme % THEMES.len()];
    let style = if ytm_layout(theme) { format!("{STYLE}{YTM_STYLE}") } else { STYLE.to_string() };
    style
        .replace("@bg@", t.bg)
        .replace("@surface@", t.surface)
        .replace("@bar@", t.bar)
        .replace("@hover@", t.hover)
        .replace("@selected@", t.selected)
        .replace("@text@", t.text)
        .replace("@dim@", t.dim)
        .replace("@accent@", t.accent)
        .replace("@pill_bg@", t.pill_bg)
        .replace("@pill_text@", t.pill_text)
        .replace("@input@", t.input)
        .replace("@divider@", t.divider)
        .replace("@menu@", t.menu)
}

/// The lyrics panel in the playing song's cover color: lines to come dark, the sung line white,
/// sung lines soft white (see rymplayer::colors). It also lights the song's page (and, in the
/// RyM YTM layout, the top of the pages).
fn lyrics_css(bg: (u8, u8, u8), ytm: bool) -> String {
    let [sung, _, next] = rymplayer::colors::lyric_colors(bg);
    let c = |(r, g, b): (u8, u8, u8)| format!("rgb({r},{g},{b})");
    let mut css = format!(
        ".lyrics {{ background: {}; }} .lyric {{ color: {}; }} .lyric.sung {{ color: {}; }} .lyric.now {{ color: #ffffff; }} .lyrics-note {{ color: {}; font-weight: 600; }}",
        c(bg),
        c(next),
        c(sung),
        c(sung)
    );
    // The cover's color through the player: the progress bar, the play button, and a wash on
    // the bar, each easing into the next song's.
    if bg != rymplayer::colors::PLAIN {
        let accent = rymplayer::colors::mix(bg, (255, 255, 255), 0.35);
        let wash = rymplayer::colors::mix(bg, (12, 12, 16), 0.82);
        css.push_str(&format!(
            " scale.progress highlight {{ background: {a}; transition: background 800ms ease; }} .bar {{ background: {w}; transition: background 800ms ease; }} .overlay-win {{ background: rgba({r},{g},{b},0.72); }}",
            a = c(accent),
            w = c(wash),
            r = wash.0,
            g = wash.1,
            b = wash.2
        ));
        let glow = rymplayer::colors::mix(bg, (3, 3, 3), 0.45);
        let edge = rymplayer::colors::mix(bg, (3, 3, 3), 0.9);
        css.push_str(&format!(
            " .np-view {{ background-image: radial-gradient(circle at 32% 48%, {g} 0%, {e} 72%); }} .page-glow {{ background-image: linear-gradient(180deg, rgba({r},{gr},{b},0.32) 0px, rgba(3,3,3,0) 460px); }}",
            g = c(glow),
            e = c(edge),
            r = bg.0,
            gr = bg.1,
            b = bg.2
        ));
        if !ytm {
            css.push_str(&format!(" button.play {{ background: {}; transition: background 800ms ease; }}", c(accent)));
        }
    }
    css
}

thread_local! {
    /// The "Update parsers" row's status line, while the settings page shows.
    static PARSERS_LABEL: RefCell<Option<glib::WeakRef<Label>>> = const { RefCell::new(None) };
    /// Settings rows whose text a background job sets (`Ev::SettingText`): yt-dlp, bgutil.
    static SETTING_TEXT: RefCell<Vec<(&'static str, glib::WeakRef<Label>)>> = const { RefCell::new(Vec::new()) };
}

/// Settings > Network & Parsers: which engine finds songs (with the rollback to the built-in
/// one), and "Update parsers" (yt-dlp and ytmusicapi to their newest, saved answers cleared).
fn network_settings(ui: &Shared, page: &gtk::Box, config: &Config) {
    use rymplayer::ytmusicapi::Engine;
    page.append(&label(tr("Network & Parsers"), &["shelf"]));
    let names: Vec<&str> = (0..3).map(|i| tr(Engine::from_index(i).label())).collect();
    let engine = gtk::DropDown::from_strings(&names);
    engine.set_selected(config.music_engine.min(2) as u32);
    {
        let ui = ui.clone();
        engine.connect_selected_notify(move |d| {
            let mut s = ui.borrow_mut();
            s.config.music_engine = d.selected().min(2) as u8;
            rymplayer::ytmusicapi::use_engine(Engine::from_index(s.config.music_engine));
            s.config.save();
        });
    }
    page.append(&setting_row(tr("Song finder"), tr("Search, radio and mixes; the built-in one is the rollback if a YouTube change breaks ytmusicapi"), &engine));
    let status = rymplayer::ytmusicapi::last_failure().map_or_else(|| tr("yt-dlp and ytmusicapi to their newest, saved answers cleared").to_string(), |why| format!("{}: {why}", tr("Last fallback")));
    let about = label(&status, &["dim", "small"]);
    about.set_wrap(true);
    let update = Button::with_label(tr("Update"));
    update.add_css_class("pill");
    update.set_valign(Align::Center);
    {
        let (ui, about) = (ui.clone(), about.clone());
        update.connect_clicked(move |_| {
            about.set_text(tr("Updating…"));
            let nightly = ui.borrow().config.ytdlp_nightly;
            post(&ui, async move { Ev::Parsers(rymplayer::ytmusicapi::update_parsers(nightly).await) });
        });
    }
    PARSERS_LABEL.with(|l| *l.borrow_mut() = Some(about.downgrade()));
    let row = gtk::Box::new(Orientation::Horizontal, 12);
    let text = gtk::Box::new(Orientation::Vertical, 2);
    text.set_hexpand(true);
    text.append(&label(tr("Update parsers"), &["title"]));
    text.append(&about);
    row.append(&text);
    row.append(&update);
    page.append(&row);

    // YouTube's ways: how each way of asking YouTube did.
    let ways = |r: String| if r.is_empty() { tr("How each way of asking YouTube did (after a few songs)").to_string() } else { r };
    let (row, about) = text_button_row(tr("YouTube's ways"), &ways(rymplayer::innertube::report()), tr("Refresh"));
    row.1.connect_clicked(move |_| about.set_text(&ways(rymplayer::innertube::report())));
    page.append(&row.0);
    // The PO Token helper (bgutil): installed with git and npm.
    let (row, about) = text_button_row(tr("PO Token helper (bgutil)"), &rymplayer::bgutil::status(), if rymplayer::bgutil::installed() { tr("Update") } else { tr("Install") });
    keep_setting_text("bgutil", &about);
    {
        let ui = ui.clone();
        row.1.connect_clicked(move |_| {
            about.set_text(tr("Installing… (git, npm; a minute or two)"));
            post(&ui, async { Ev::SettingText("bgutil", rymplayer::bgutil::install().await.unwrap_or_else(|e| e.to_string())) });
        });
    }
    page.append(&row.0);

    page.append(&label("yt-dlp", &["shelf"]));
    page.append(&setting_row(tr("Update by itself"), tr("Once a week, when RyM opens"), &switch(config.ytdlp_auto_update, ui, |c, on| c.ytdlp_auto_update = on)));
    page.append(&setting_row(tr("Nightly builds"), tr("The newest yt-dlp every day (fixes come sooner)"), &switch(config.ytdlp_nightly, ui, |c, on| c.ytdlp_nightly = on)));
    let (row, about) = text_button_row(tr("Update yt-dlp"), "…", tr("Update"));
    keep_setting_text("ytdlp", &about);
    post(ui, async { Ev::SettingText("ytdlp", rymplayer::ytdlp::status().await) });
    {
        let ui = ui.clone();
        row.1.connect_clicked(move |_| {
            about.set_text(tr("Updating…"));
            let nightly = ui.borrow().config.ytdlp_nightly;
            post(&ui, async move {
                let r = rymplayer::ytdlp::update(nightly).await.unwrap_or_else(|e| e.to_string());
                Ev::SettingText("ytdlp", format!("{r} · {}", rymplayer::ytdlp::status().await))
            });
        });
    }
    page.append(&row.0);
}

/// A settings row with its title, a line of text under it and a button: (the row, the button), and the text.
fn text_button_row(title: &str, text: &str, button: &str) -> ((gtk::Box, Button), Label) {
    let about = label(text, &["dim", "small"]);
    about.set_wrap(true);
    let b = Button::with_label(button);
    b.add_css_class("pill");
    b.set_valign(Align::Center);
    let row = gtk::Box::new(Orientation::Horizontal, 12);
    let words = gtk::Box::new(Orientation::Vertical, 2);
    words.set_hexpand(true);
    words.append(&label(title, &["title"]));
    words.append(&about);
    row.append(&words);
    row.append(&b);
    ((row, b), about)
}

fn keep_setting_text(key: &'static str, l: &Label) {
    SETTING_TEXT.with(|t| {
        let mut t = t.borrow_mut();
        t.retain(|(k, _)| *k != key);
        t.push((key, l.downgrade()));
    });
}

/// yt-dlp updated once a week when RyM opens (when "Update by itself" is on).
fn ytdlp_upkeep(ui: &Shared) {
    let now = rymplayer::updates::now();
    let nightly = {
        let mut s = ui.borrow_mut();
        if !s.config.ytdlp_auto_update || !rymplayer::ytdlp::update_due(s.config.ytdlp_updated_at, now) {
            return;
        }
        s.config.ytdlp_updated_at = now;
        s.config.save();
        s.config.ytdlp_nightly
    };
    post(ui, async move {
        let r = rymplayer::ytdlp::update(nightly).await;
        log(&format!("yt-dlp weekly update: {}", r.as_ref().map_or_else(|e| e.to_string(), |t| t.clone())));
        Ev::Done
    });
}

thread_local! {
    static LYRICS_FONT: std::cell::OnceCell<CssProvider> = const { std::cell::OnceCell::new() };
}

thread_local! {
    static BUTTON_SIZE: std::cell::OnceCell<CssProvider> = const { std::cell::OnceCell::new() };
}

/// Settings > Button size: the buttons and their icons bigger (1, 1.2 or 1.4).
fn apply_button_size(k: f32) {
    BUTTON_SIZE.with(|cell| {
        let provider = cell.get_or_init(|| {
            let p = CssProvider::new();
            if let Some(display) = gdk::Display::default() {
                gtk::style_context_add_provider_for_display(&display, &p, gtk::STYLE_PROVIDER_PRIORITY_APPLICATION + 3);
            }
            p
        });
        let k = k.clamp(1.0, 1.4);
        let css = if k <= 1.01 { String::new() } else { format!("button {{ min-height: {}px; min-width: {}px; }} button image {{ -gtk-icon-size: {}px; }}", (34.0 * k) as u32, (34.0 * k) as u32, (16.0 * k) as u32) };
        provider.load_from_string(&css);
    });
}

/// The lyrics' size (Settings), on its own style layer so it changes at once.
fn apply_lyrics_font(px: u8) {
    LYRICS_FONT.with(|cell| {
        let provider = cell.get_or_init(|| {
            let p = CssProvider::new();
            if let Some(display) = gdk::Display::default() {
                gtk::style_context_add_provider_for_display(&display, &p, gtk::STYLE_PROVIDER_PRIORITY_APPLICATION + 2);
            }
            p
        });
        let px = px.clamp(14, 48) as u32;
        provider.load_from_string(&format!(".lyric {{ font-size: {px}px; }} .lyric-tr {{ font-size: {}px; }}", (px * 3 / 5).max(11)));
    });
}

/// A color theme (Settings > Colors, or a .json file) over the layout: its colors in the CSS,
/// its corners, and its pattern behind the window.
fn colors_css(theme: usize, t: &rymplayer::themes::Theme) -> String {
    let c = |hex: &str| {
        let (r, g, b, a) = rymplayer::themes::rgba(hex).unwrap_or((128, 128, 128, 255));
        format!("rgba({r},{g},{b},{:.3})", a as f32 / 255.0)
    };
    let soft = |hex: &str, alpha: f32| {
        let (r, g, b, _) = rymplayer::themes::rgba(hex).unwrap_or((128, 128, 128, 255));
        format!("rgba({r},{g},{b},{alpha})")
    };
    let style = if ytm_layout(theme) { format!("{STYLE}{YTM_STYLE}") } else { STYLE.to_string() };
    let mut css = style
        .replace("@bg@", &c(&t.bg))
        .replace("@surface@", &c(&t.raised))
        .replace("@bar@", &c(&t.raised))
        .replace("@hover@", &soft(&t.text, 0.07))
        .replace("@selected@", &soft(&t.accent, 0.22))
        .replace("@text@", &c(&t.text))
        .replace("@dim@", &c(&t.dim))
        .replace("@accent@", &c(&t.accent))
        .replace("@pill_bg@", &c(&t.accent))
        .replace("@pill_text@", &c(&t.bg))
        .replace("@input@", &soft(&t.text, 0.08))
        .replace("@divider@", &c(&t.border))
        .replace("@menu@", &c(&t.raised));
    if t.dot_clock {
        css.push_str(" .clock { font-family: \"Doto\"; font-weight: 800; font-size: 1.15em; }");
    }
    if t.glow {
        css.push_str(&format!(" .np-art {{ box-shadow: 0 0 34px {}; }}", soft(&t.accent, 0.55)));
    }
    if t.muted {
        css.push_str(" .np-art { filter: grayscale(85%); }");
    }
    if t.cover_border {
        css.push_str(&format!(" .np-art {{ border: 2px solid {}; }}", c(&t.accent)));
    }
    // Corners: sharp themes square everything off.
    if t.round < 0.5 {
        let px = (t.round * 12.0).round();
        css.push_str(&format!(" button, entry, .card, .tile, popover > contents, .pill, image, picture {{ border-radius: {px}px; }}"));
    }
    // The pattern, as a picture repeated behind the window, and the darkened edges (Remorse).
    let mut layers = Vec::new();
    if let Some((w, h, px)) = t.tile() {
        let file = rymplayer::data_dir().join("theme-pattern.png");
        if image::RgbaImage::from_raw(w, h, px).is_some_and(|img| img.save(&file).is_ok()) {
            let url = file.to_string_lossy().replace('\\', "/");
            layers.push((format!("url(\"file://{url}\")"), "repeat"));
        }
    }
    if t.vignette {
        layers.push(("radial-gradient(circle, rgba(0,0,0,0) 40%, rgba(0,0,0,0.66) 100%)".to_string(), "no-repeat"));
    }
    if !layers.is_empty() {
        let images: Vec<&str> = layers.iter().map(|(i, _)| i.as_str()).collect();
        let repeats: Vec<&str> = layers.iter().map(|(_, r)| *r).collect();
        css.push_str(&format!(" window.background {{ background-image: {}; background-repeat: {}; }}", images.join(", "), repeats.join(", ")));
    }
    css
}

/// The color theme picked in the settings (None: the layout's own colors).
fn current_colors(c: &Config) -> Option<rymplayer::themes::Theme> {
    match c.palette.as_str() {
        "" => None,
        "Custom" => c.custom_theme.clone(),
        name => rymplayer::themes::preset(name),
    }
}

/// The record or the cover, Liquid Aurora, and the meters, as the settings and colors say.
fn apply_extras(s: &Ui) {
    let colors = current_colors(&s.config);
    s.w.art_stack.set_visible_child_name(if s.config.vinyl { "vinyl" } else { "cover" });
    s.w.aurora.set_visible(s.config.aurora);
    s.w.meters.set_visible(colors.as_ref().is_some_and(|t| t.vu));
    let bg = colors.as_ref().and_then(|t| rymplayer::themes::rgba(&t.bg)).map_or((0.07, 0.07, 0.08), |(r, g, b, _)| (r as f64 / 255.0, g as f64 / 255.0, b as f64 / 255.0));
    s.w.live.bg.set(bg);
    s.w.live.dark.set(colors.as_ref().is_none_or(|t| t.dark));
}

fn apply_theme(provider: &CssProvider, theme: usize, colors: Option<&rymplayer::themes::Theme>) {
    let mut css = match colors {
        Some(t) => colors_css(theme, t),
        None => css(theme),
    };
    // Liquid Glass (set in RyM Slint's settings, the same config): frosted see-through bars and
    // menus with a lit rim; with a compositor the window shows what's behind, else the theme's own
    // background stays under the glass.
    let c = rymplayer::config::Config::load();
    css.push_str(&liquid_css(c.liquid_glass.min(2), c.glass_strength.clamp(0.3, 1.0)));
    // Arabic: fonts made for it first, so its letters join cleanly (Pango takes each letter from
    // the first of these the computer has).
    if c.arabic {
        css.push_str(&format!(" window, popover {{ font-family: {}; }}", rymplayer::i18n::ARABIC_FONTS.iter().map(|f| format!("\"{f}\"")).collect::<Vec<_>>().join(", ") + ", sans-serif"));
    }
    provider.load_from_string(&css);
}

/// Liquid Glass's CSS: 0 none; 1 the bars, the header and the menus; 2 the cards and tiles too.
fn liquid_css(mode: u8, k: f32) -> String {
    if mode == 0 {
        return String::new();
    }
    let fill = 0.16 + k * 0.30;
    let rim = "linear-gradient(135deg, rgba(255,255,255,0.45), rgba(255,255,255,0.08) 38%, rgba(255,255,255,0) 62%, rgba(0,0,0,0.4))";
    let glass = format!(
        "background-color: rgba(20,20,28,{fill:.2}); background-image: linear-gradient(160deg, rgba(255,255,255,0.15), rgba(255,255,255,0.03) 30%, rgba(255,255,255,0) 48%);          border: 1px solid transparent; border-image: {rim} 1; box-shadow: inset 0 1px rgba(255,255,255,0.18), 0 8px 24px rgba(0,0,0,0.35);"
    );
    let mut out = format!(" window.background {{ background-color: rgba(10,10,14,{:.2}); }} .bar, headerbar, popover > contents, .overlay-win {{ {glass} }}", 0.55 + (1.0 - k) * 0.35);
    if mode == 2 {
        out.push_str(&format!(" button.card, .tile, .pill {{ {glass} }} button.card:hover, .tile:hover {{ background-color: rgba(255,255,255,{:.2}); }}", fill * 0.6));
    }
    out
}

// ---------------------------------------------------------------- state

#[derive(Clone, Copy)]
enum AuthMode {
    Saved,
    Guest,
    NewLogin,
}

#[derive(Clone, PartialEq)]
enum Page {
    Home,
    Liked,
    Library,
    History,
    Settings,
    /// Plugin store.
    Plugins,
    /// "Your recap": listening stats.
    Recap,
    /// A playlist, album, mix, radio or search results.
    Songs(String),
}

/// When the sleep timer stops the music.
#[derive(Clone, Copy, PartialEq)]
enum Sleep {
    At(Instant),
    EndOfSong,
}

enum Ev {
    Auth(AuthMode, anyhow::Result<Api>),
    /// "Play in RyM": a link handed over by another copy (see `open_incoming`).
    Incoming(String),
    /// The songs of a link from outside, to play now (picked by hand).
    Handed(anyhow::Result<Vec<Track>>),
    /// The signed-in Google account, then its picture's bytes.
    Account(anyhow::Result<rymplayer::api::Account>),
    /// The account's RyM Link key (its private playlist).
    LinkKey(anyhow::Result<String>),
    Avatar(String, anyhow::Result<Vec<u8>>),
    Home(anyhow::Result<feed::Refreshed>),
    /// A page's songs; the number is the page it was asked for (older answers are dropped).
    Tracks(u64, anyhow::Result<Vec<Track>>),
    /// A list's first part and where it goes on.
    Paged(u64, anyhow::Result<rymplayer::api::Paged>),
    /// The next part of the open page.
    More(u64, anyhow::Result<rymplayer::api::Paged>),
    Playlists(anyhow::Result<Vec<Playlist>>),
    Liked(anyhow::Result<Vec<Track>>),
    /// A cover's pixels (width, height, RGBA), decoded off the window's thread.
    Cover(String, Option<(u32, u32, Vec<u8>)>),
    /// The song to play: from the cache, or still arriving (it plays while it downloads).
    Fetched(u64, anyhow::Result<stream::Playable>),
    /// The song's direct link for VLC.
    InVlc(u64, anyhow::Result<(String, Vec<(String, String)>)>),
    Lyrics(String, Option<Lyrics>),
    /// The lyrics panel's color, from the song's cover.
    LyricsBg(String, (u8, u8, u8)),
    Rated(String, bool, anyhow::Result<()>),
    Radio(anyhow::Result<Vec<Track>>),
    /// Three skips in a row: a new direction's seed and its radio (see `player_core::SkipStreak`).
    NewDirection(anyhow::Result<(Track, Vec<Track>)>),
    Downloaded(anyhow::Result<PathBuf>),
    /// "Go to artist" for a song without its artist's id: found by name.
    ArtistFound(String, anyhow::Result<Option<String>>),
    /// The liked songs batch download, after each song.
    Batch(stream::Batch),
    /// A newer RyM on GitHub (None: up to date); true when asked from the settings.
    Update(anyhow::Result<Option<rymplayer::updates::Release>>, bool),
    /// The plugin store's list.
    Store(anyhow::Result<Vec<rymplayer::plugins::Plugin>>),
    /// A video's picture and sound links, to watch it.
    VideoLinks(Track, anyhow::Result<(String, Option<String>)>),
    /// Every source's lyrics for a song (the source switcher).
    LyricsSources(String, Vec<Lyrics>),
    /// Up next saved as a playlist: what to say, and the library's playlists after it.
    Saved(String, anyhow::Result<Vec<Playlist>>),
    /// A media key, or the system's media controls (Windows' volume flyout, MPRIS on Linux).
    MediaKey(souvlaki::MediaControlEvent),
    /// English for the lyrics of a song (Japanese songs), lined up with their lines.
    Translated(String, String, Vec<String>),
    /// A song's Japanese lines in Latin letters (its id, the lyrics' source, one per line).
    Romaji(String, String, Vec<String>),
    /// SponsorBlock's non-music parts of a song (its id).
    Segments(String, rymplayer::sponsorblock::Segments),
    /// Search suggestions for what was typed (the account's search history first).
    Suggestions(String, anyhow::Result<Vec<rymplayer::api::Suggestion>>),
    /// The update downloaded and put in place: the program to start again.
    Installed(anyhow::Result<PathBuf>),
    /// RyM Link: a device's note on the Wi-Fi, and the music taken over from a phone.
    Peer(rymplayer::link::Announce, std::net::IpAddr),
    TookOver(String, anyhow::Result<rymplayer::link::State>),
    /// "Update parsers" finished: what happened.
    Parsers(String),
    /// A settings row's text, by its key (see `SETTING_TEXT`): what a button's work came to.
    SettingText(&'static str, String),
    /// RyM AI: the coming songs' order for the song (its id) that was playing when asked.
    AiOrder(String, anyhow::Result<Vec<String>>),
    /// Last.fm: the token and the page to allow RyM on; then the session and the user.
    LastFmToken(anyhow::Result<(String, String)>),
    LastFmSession(anyhow::Result<(String, String)>),
    /// RyM huB: the member's key for a /link code.
    HubLinked(anyhow::Result<String>),
    /// RyM Link: a phone took the music (pause here), or its remote asked for something.
    LinkPause,
    Remote(String, f32),
    /// Mix Tastes: the phone's top songs (RaM points).
    Blended(anyhow::Result<Vec<Track>>),
    /// The focus timer's calm music.
    FocusSongs(anyhow::Result<Vec<Track>>),
    Done,
}

/// Widgets the code changes after building them.
struct Widgets {
    window: ApplicationWindow,
    /// The volume slider (a song's own volume is put back on it when the song starts).
    volume: Scale,
    provider: CssProvider,
    /// The lyrics panel's colors, changed for each song.
    lyrics_provider: CssProvider,
    rail: Vec<(Page, Button)>,
    /// The pages, and the playing song's page over them (its big cover; lyrics and Up next beside it).
    stack: gtk::Stack,
    np_art: gtk::Picture,
    /// Theme extras: what they follow, the cover or the record, Liquid Aurora, the meters.
    live: Rc<fx_view::Live>,
    art_stack: gtk::Stack,
    aurora: gtk::DrawingArea,
    meters: gtk::DrawingArea,
    /// The RyM YTM layout, and its side menu's playlists.
    ytm: bool,
    nav_lists: gtk::Box,
    content: gtk::Box,
    scroll: gtk::ScrolledWindow,
    toast: gtk::Revealer,
    toast_text: Label,
    account: gtk::MenuButton,
    sign_in: Button,
    /// The search box, and the list of suggestions under it.
    search: gtk::Entry,
    suggest: gtk::Popover,
    suggest_box: gtk::Box,
    lyrics_box: gtk::Box,
    lyrics_scroll: gtk::ScrolledWindow,
    /// The side panel: lyrics or the queue ("Up next").
    side: gtk::Stack,
    queue_box: gtk::Box,
    /// The lyrics' source pills.
    pills: gtk::Box,
    bar_cover: gtk::Picture,
    bar_title: Label,
    bar_artist: Label,
    bar_heart: Button,
    play: Button,
    progress: Scale,
    pos: Label,
    len: Label,
}

struct Ui {
    /// Sleep timer: when it ends (or at the end of the playing song).
    sleep: Option<Sleep>,
    /// The next song starts while this one fades out (set for its play_at).
    crossfade_next: bool,
    /// Gapless: the next song (already downloaded) starts the instant this one ends.
    gapless_next: bool,
    /// The song (request) whose crossfade already started.
    crossfade_for: u64,
    /// Listening stats: when time was last added, and last written.
    listened_at: Instant,
    stats_written: Instant,
    /// What Discord was last told: song, playing, position, when.
    discord_sent: Option<(String, bool, f32, Instant)>,
    /// The floating lyrics window, and its two lines.
    overlay: Option<(gtk::Window, Label, Label)>,
    /// Songs started since memory was last cleaned up (every 5 it is).
    songs_since_cleanup: u32,
    volume: f32,
    /// The song left off last time and the second to go on from, until it plays.
    resume_at: Option<(String, f32)>,
    /// What the session file last got (song, second, volume, queue length): saved again only on a change.
    session_key: Option<(String, u32, u32, usize)>,
    /// The signed-in Google account (name, handle, picture link).
    account: Option<rymplayer::api::Account>,
    /// The lyrics / Up next panel was closed by hand (songs starting don't open it then).
    side_closed: bool,
    runtime: tokio::runtime::Runtime,
    tx: Sender<Ev>,
    rx: Receiver<Ev>,
    api: Option<Api>,
    config: Config,
    w: Widgets,

    page: Page,
    /// Bumped on every page change: answers for an older page are dropped.
    page_id: u64,
    home: Vec<Track>,
    home_loading: bool,
    /// The songs on a list page (playlist, liked, history, results).
    tracks: Vec<Track>,
    tracks_loading: bool,
    playlists: Vec<Playlist>,
    liked: Likes,
    liked_tracks: Vec<Track>,
    likes_synced: Instant,
    /// The liked songs: the whole list at the start and once a day, else the first page.
    likes_reading: rymplayer::likes::Reading,

    /// What plays: the songs, the playing one, and the ones added to play after it.
    q: rymplayer::queue::Queue,
    /// Songs played this session (Up next leaves them out).
    played: HashSet<String>,
    /// The song (request) whose end already moved the queue on, so it moves only once.
    ended_for: u64,
    /// Every source's lyrics for a song, once looked up (the source switcher).
    alt_lyrics: Option<(String, Vec<Lyrics>)>,
    /// A source pill pressed before the sources were in: shown once they are.
    wanted_source: Option<&'static str>,
    /// The song whose sources are being looked up.
    sources_for: Option<String>,
    /// Where the open page goes on (the home feed, or a list: search results, a playlist).
    home_more: Option<rymplayer::api::More>,
    list_more: Option<rymplayer::api::More>,
    loading_more: bool,
    /// Where the next part of the open page goes, and the spinner under it.
    more_box: Option<glib::WeakRef<gtk::Box>>,
    more_spinner: Option<glib::WeakRef<gtk::Spinner>>,
    /// A queue row was held for 2 s: it's lifted and can be dragged.
    armed: Option<usize>,
    held: bool,
    request_id: u64,
    /// The lyrics shown in romaji: for which song and source, and the lines.
    romaji: (String, Vec<String>),
    /// SponsorBlock, Last.fm and Seamless Music's rules (shared with RyM Slint and the terminal).
    non_music: core::NonMusic,
    scrobbler: core::Scrobbler,
    peers: core::PeerWatch,
    streak: core::SkipStreak,
    device_eq: core::DeviceEq,
    /// Headphones or Bluetooth connected with nothing playing: ask what to play.
    output_watch: core::OutputWatch,
    /// RyM AI: Up next is to be put in order (once the song played 25 s), and the songs it ordered.
    ai_order_due: bool,
    ai_ordered: HashSet<String>,
    /// RyM huB: the last song sent.
    hub_sent: String,
    /// Last.fm: the token waiting for "Finish connecting".
    lastfm_token: Option<String>,
    /// RyM Link: what this computer plays, told to the phones (see `link::announce`).
    link: std::sync::Arc<std::sync::Mutex<rymplayer::link::Playing>>,
    /// The phone heard last (its address, port and the account's key), for Mix Tastes.
    last_phone: Option<(std::net::IpAddr, u16, String)>,
    /// The focus timer (25 minutes of calm music, a 5-minute break softer).
    focus: core::Focus,
    loading: bool,
    radio_pending: bool,
    /// Liquid Aurora: the loudest bass lately; the theme extras last shown (vinyl, aurora, colors).
    bass_peak: f32,
    extras_key: Option<(bool, bool, String)>,
    /// When the scheduled points reset was last looked at.
    reset_checked: Option<Instant>,
    /// Word by word: the line filling, and how much (sung and left lengths) was last shown.
    word_fill: Option<(usize, usize, usize)>,
    /// Battery saver or a low battery, looked at every 30 s (animations stop then).
    saving: bool,
    saving_at: Option<Instant>,
    /// The next song was picked by hand (RaM points: its minus points go).
    user_pick: bool,
    /// A link from outside that came before the sign-in was ready: opened once it is.
    pending_link: Option<String>,
    audio: Option<Audio>,
    vlc: Option<std::process::Child>,
    lyrics: Option<Lyrics>,
    lyric_line: Option<usize>,

    covers: HashMap<String, gdk::Texture>,
    /// The covers in the order they came: past the newest 250, the oldest are let go (each one
    /// is a picture on the graphics card; kept forever they pile up over a long session).
    cover_order: std::collections::VecDeque<String>,
    waiting: HashMap<String, Vec<glib::WeakRef<gtk::Picture>>>,
    requested: HashSet<String>,
    /// Heart buttons on screen, by song, so likes synced from the phone show at once.
    hearts: Vec<(String, glib::WeakRef<Button>)>,
    /// Song rows on screen, by song, to mark the playing one.
    rows: Vec<(String, glib::WeakRef<Button>)>,
    toast_id: u64,
    /// The list page holds search results: a click plays the song, then a radio like it.
    from_search: bool,
    /// Liked songs batch download: how it's going, and the widgets that show it.
    batch: Option<stream::Batch>,
    batch_label: Option<glib::WeakRef<Label>>,
    batch_bar: Option<glib::WeakRef<gtk::ProgressBar>>,
    /// When Previous was last pressed: twice in a row goes back even mid-song.
    last_prev: Instant,
    /// The plugin store's list once loaded.
    store: Option<Vec<rymplayer::plugins::Plugin>>,
    /// What the player bar shows now, so the ticker only changes what changed.
    shown_playing: Option<bool>,
    shown_len: f32,
    shown_pos: Option<u32>,
    shown_slider: f32,
    /// When the playing song was asked for (for the log).
    play_asked: Instant,
    /// What the suggestions were last asked for, and the wait before asking (typing goes on).
    suggest_for: Option<String>,
    suggest_wait: Option<glib::SourceId>,
    /// Up next changed while it wasn't on screen: it's built when it shows.
    queue_dirty: bool,
    /// The mini player: its window, cover, names and play button; and the song it shows.
    mini: Option<(gtk::Window, gtk::Picture, Label, Label, Button)>,
    mini_for: Option<(String, bool)>,
    /// The system's media controls, and what they were last told (song, playing).
    media: Option<souvlaki::MediaControls>,
    media_sent: Option<(String, bool)>,
}

type Shared = Rc<RefCell<Ui>>;
/// Covers a page wants: the sized URL and the picture to put it in.
type Wants = Vec<(String, u32, gtk::Picture)>;

/// A cover cut to a centered square and scaled to `px`, as RGBA pixels. Runs off the main thread,
/// so decoding never holds up the window.
fn decode_cover(bytes: &[u8], px: u32) -> Option<(u32, u32, Vec<u8>)> {
    let img = image::load_from_memory(bytes).ok()?;
    let side = img.width().min(img.height());
    let square = img.crop_imm((img.width() - side) / 2, (img.height() - side) / 2, side, side);
    let sized = if side > px { square.resize_exact(px, px, image::imageops::FilterType::Triangle) } else { square };
    let rgba = sized.to_rgba8();
    Some((rgba.width(), rgba.height(), rgba.into_raw()))
}

/// Things that took too long on the window's thread, and which renderer GTK picked:
/// `rym-gtk.log` in the data folder, for finding stutters without screenshots.
fn log(line: &str) {
    use std::io::Write;
    let path = rymplayer::data_dir().join("rym-gtk.log");
    // Kept small: started over past 200 KB.
    let fresh = std::fs::metadata(&path).map(|m| m.len() > 200_000).unwrap_or(false);
    let file = std::fs::OpenOptions::new().create(true).append(!fresh).write(true).truncate(fresh).open(&path);
    if let Ok(mut f) = file {
        let secs = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
        let _ = writeln!(f, "{secs} {line}");
    }
}

/// When the program started (for the start-up times in rym-gtk.log).
static STARTED: std::sync::OnceLock<Instant> = std::sync::OnceLock::new();

fn since_start() -> u128 {
    STARTED.get().map_or(0, |t| t.elapsed().as_millis())
}

fn main() {
    STARTED.get_or_init(Instant::now);
    // Linux: the Japanese and dot-digit fonts that come with RyM.
    rymplayer::fonts::add_bundled();
    // The window app has no console: a crash's message and place go to rym-gtk.log.
    std::panic::set_hook(Box::new(|info| {
        let at = info.location().map(|l| format!("{}:{}", l.file(), l.line())).unwrap_or_default();
        let msg = info
            .payload()
            .downcast_ref::<&str>()
            .map(|s| s.to_string())
            .or_else(|| info.payload().downcast_ref::<String>().cloned())
            .unwrap_or_default();
        log(&format!("CRASH at {at}: {msg}"));
        rymplayer::crash::record("RyM GTK", &at, &msg);
    }));
    configure_gtk_runtime();
    // What the last update put aside goes now.
    rymplayer::updates::clean_old();
    // GTK's own warnings and errors (a lost graphics context, say) go to rym-gtk.log too: the
    // window app has no console to print them to.
    glib::log_set_writer_func(|level, fields| {
        if matches!(level, glib::LogLevel::Error | glib::LogLevel::Critical | glib::LogLevel::Warning) {
            let text = fields.iter().find(|f| f.key() == "MESSAGE").and_then(|f| f.value_str()).unwrap_or_default();
            let domain = fields.iter().find(|f| f.key() == "GLIB_DOMAIN").and_then(|f| f.value_str()).unwrap_or_default();
            log(&format!("{level:?} {domain}: {text}"));
        }
        glib::LogWriterOutput::Handled
    });
    if std::env::args().any(|arg| arg == "--login") {
        login::run();
    }
    // "Play in RyM": a link on the command line (a rym:// link from the browser too) goes to the
    // RyM already open, which plays it; this copy then quits.
    let args: Vec<String> = std::env::args().collect();
    let incoming = args.iter().skip(1).find(|a| rymplayer::links::is_incoming(a)).cloned();
    if let Some(link) = &incoming {
        if rymplayer::link::hand_over(link) {
            return;
        }
        let _ = INCOMING.set(link.clone());
    }
    // Each start is its own window (like the other apps), not a second window of the first.
    let app = Application::builder().application_id(APP_ID).flags(gtk::gio::ApplicationFlags::NON_UNIQUE).build();
    app.connect_activate(build);
    // GTK would take the link for a file to open (and refuse it): it's left out of what GTK reads.
    let gtk_args: Vec<String> = args.into_iter().filter(|a| Some(a) != incoming.as_ref()).collect();
    app.run_with_args(&gtk_args);
}

/// The link this copy was started with (and no other RyM took), opened once the window is up.
static INCOMING: std::sync::OnceLock<String> = std::sync::OnceLock::new();

/// Windows: a portable GTK runtime beside the program (its DLLs next to the .exe, its data in
/// `share` and `lib`) instead of a system install.
fn configure_gtk_runtime() {
    // Draw on the graphics card (OpenGL) unless the user picked a renderer themselves.
    // GTK on Windows draws with OpenGL only through DirectComposition, which it turns on when
    // asked (GDK_DEBUG=dcomp); without it, it falls back to drawing on the processor.
    #[cfg(windows)]
    {
        let debug = std::env::var("GDK_DEBUG").unwrap_or_default();
        // SAFETY: this runs before GTK or Tokio creates any threads.
        unsafe {
            if !debug.split(',').any(|f| f == "dcomp") {
                std::env::set_var("GDK_DEBUG", if debug.is_empty() { "dcomp".to_string() } else { format!("{debug},dcomp") });
            }
            if std::env::var_os("GSK_RENDERER").is_none() {
                std::env::set_var("GSK_RENDERER", "gl");
            }
        }
    }
    #[cfg(windows)]
    if let Some(root) = std::env::current_exe().ok().and_then(|path| path.parent().map(std::path::Path::to_path_buf))
        && root.join("share").join("glib-2.0").is_dir()
    {
        // SAFETY: this runs before GTK or Tokio creates any threads.
        unsafe {
            std::env::set_var("GTK_DATA_PREFIX", &root);
            std::env::set_var("GTK_EXE_PREFIX", &root);
            std::env::set_var("GSETTINGS_SCHEMA_DIR", root.join("share/glib-2.0/schemas"));
            std::env::set_var("XDG_DATA_DIRS", root.join("share"));
        }
    }
}
