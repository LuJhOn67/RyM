//! Discord Rich Presence: the playing song (title, artist, cover, time left) shown on the user's
//! Discord profile, through the Discord app running on this computer (its local IPC socket).
//! Needs an application id from Discord's developer portal (Settings: Discord). A thread of its
//! own talks to Discord, so a missing or closed Discord never holds up the app.
//! Two buttons go with it (others see them on the profile): "Play this song", which opens it in
//! RyM (RyM's play page on GitHub Pages opens `rym://`, with YouTube Music and "Get RyM" for
//! those without it; Discord takes only web links on buttons), and where to get RyM.

use std::sync::mpsc::{Sender, channel};
use std::sync::{Mutex, OnceLock};

use discord_rich_presence::activity::{Activity, ActivityType, Assets, Button, StatusDisplayType, Timestamps};

/// Where the "Get RyM" button goes.
const GET_RYM: &str = "https://github.com/LuJhOn67/RyM/releases/latest";
/// RyM's play page: it opens the song in RyM (see docs/play/index.html).
const PLAY_PAGE: &str = "https://lujhon67.github.io/RyM/play/";

/// "Play this song": RyM's play page for the song, with its name (kept short: Discord allows 512
/// characters a button link).
/// Where RyM huB's "now playing" relay is: read from RyM's site, so it can move without an update.
const HUB_INFO: &str = "https://lujhon67.github.io/RyM/hub.json";

fn http() -> &'static reqwest::Client {
    static C: std::sync::OnceLock<reqwest::Client> = std::sync::OnceLock::new();
    C.get_or_init(|| reqwest::Client::builder().timeout(std::time::Duration::from_secs(8)).build().expect("http client"))
}

/// The relay's address (looked up once a run; None while RyM huB has none).
async fn hub_address() -> Option<String> {
    static KNOWN: std::sync::OnceLock<tokio::sync::Mutex<Option<Option<String>>>> = std::sync::OnceLock::new();
    let mut known = KNOWN.get_or_init(Default::default).lock().await;
    if known.is_none() {
        let found = async { http().get(HUB_INFO).send().await.ok()?.json::<serde_json::Value>().await.ok() }.await;
        let address = found.and_then(|v| v["now_playing"].as_str().map(str::to_string)).filter(|a| a.starts_with("https://"));
        *known = Some(address);
    }
    known.clone().flatten()
}

/// RyM huB: the song played to the relay. `share`: posted in the now-playing room (with `name`, if
/// set); `key` (from linking, see [`link_hub`]): it earns the member listening XP.
pub async fn share_now_playing(video_id: String, name: String, key: String, share: bool) -> anyhow::Result<()> {
    let Some(address) = hub_address().await else { return Ok(()) };
    let body = serde_json::json!({ "video_id": video_id, "name": name.trim(), "key": key, "share": share });
    http().post(address).json(&body).send().await?;
    Ok(())
}

/// Unlinks RyM from its RyM huB member: the key goes on the relay too (the member's XP stays).
pub async fn unlink_hub(key: String) -> anyhow::Result<()> {
    let Some(address) = hub_address().await else { return Ok(()) };
    let at = address.trim_end_matches("/np").to_string() + "/unlink";
    http().post(at).json(&serde_json::json!({ "key": key })).send().await?;
    Ok(())
}

/// Links RyM to a RyM huB member: the code from the bot's /link, traded for the member's key.
pub async fn link_hub(code: String) -> anyhow::Result<String> {
    let address = hub_address().await.ok_or_else(|| anyhow::anyhow!("RyM huB isn't set up yet"))?;
    let at = address.trim_end_matches("/np").to_string() + "/link";
    let r: serde_json::Value = http().post(at).json(&serde_json::json!({ "code": code.trim() })).send().await?.json().await?;
    r["key"].as_str().map(str::to_string).ok_or_else(|| anyhow::anyhow!(r["text"].as_str().unwrap_or("no key").to_string()))
}

fn play_link(video_id: &str, title: &str, artist: &str) -> String {
    let name: String = format!("{title} - {artist}").chars().take(120).collect();
    url::Url::parse_with_params(PLAY_PAGE, &[("v", video_id), ("t", name.as_str())]).map(String::from).unwrap_or_else(|_| format!("{PLAY_PAGE}?v={video_id}"))
}
use discord_rich_presence::{DiscordIpc, DiscordIpcClient};

/// What Discord should show.
#[derive(Debug, Clone, PartialEq)]
pub enum Show {
    /// A song: its id, title, artist, cover link, seconds played, its length (0 = unknown); paused or not.
    Song { video_id: String, title: String, artist: String, cover: Option<String>, at: f32, length: f32, paused: bool },
    Nothing,
    /// Turned off: the connection is closed.
    Off,
}

/// The thread that talks to Discord: its application id, and where to send what to show.
type Talker = Mutex<Option<(String, Sender<Show>)>>;

fn sender() -> &'static Talker {
    static S: OnceLock<Talker> = OnceLock::new();
    S.get_or_init(|| Mutex::new(None))
}

/// Shows `what` on Discord for the application `app_id` (empty id: nothing happens).
pub fn show(app_id: &str, what: Show) {
    let Ok(mut s) = sender().lock() else { return };
    if app_id.trim().is_empty() {
        if let Some((_, tx)) = s.take() {
            let _ = tx.send(Show::Off);
        }
        return;
    }
    if s.as_ref().is_none_or(|(id, _)| id != app_id) {
        if let Some((_, tx)) = s.take() {
            let _ = tx.send(Show::Off);
        }
        let (tx, rx) = channel::<Show>();
        let id = app_id.trim().to_string();
        std::thread::spawn(move || run(id, rx));
        *s = Some((app_id.to_string(), tx));
    }
    if let Some((_, tx)) = s.as_ref() {
        let _ = tx.send(what);
    }
}

/// Talks to Discord: connects when there's something to show (again after Discord restarts).
fn run(app_id: String, rx: std::sync::mpsc::Receiver<Show>) {
    let mut client: Option<DiscordIpcClient> = None;
    while let Ok(mut what) = rx.recv() {
        // Only the latest wish matters.
        while let Ok(newer) = rx.try_recv() {
            what = newer;
        }
        if what == Show::Off {
            if let Some(mut c) = client.take() {
                let _ = c.close();
            }
            return;
        }
        if client.is_none() {
            let mut c = DiscordIpcClient::new(&app_id);
            if c.connect().is_err() {
                continue;
            }
            client = Some(c);
        }
        let Some(c) = client.as_mut() else { continue };
        let sent = match &what {
            Show::Song { video_id, title, artist, cover, at, length, paused } => {
                let now = crate::updates::now() as i64;
                let mut assets = Assets::new().large_text(title.as_str());
                if let Some(url) = cover {
                    assets = assets.large_image(url.as_str());
                }
                let mut a = Activity::new()
                    .activity_type(ActivityType::Listening)
                    .status_display_type(StatusDisplayType::Details)
                    .details(title.as_str())
                    .state(artist.as_str())
                    .assets(assets);
                let song_link = crate::is_youtube(video_id).then(|| play_link(video_id, title, artist));
                let mut buttons = Vec::new();
                if let Some(link) = &song_link {
                    buttons.push(Button::new("Play this song", link.as_str()));
                }
                buttons.push(Button::new("Get RyM", GET_RYM));
                a = a.buttons(buttons);
                if !paused {
                    let start = now - *at as i64;
                    let mut ts = Timestamps::new().start(start);
                    if *length > 0.0 {
                        ts = ts.end(start + *length as i64);
                    }
                    a = a.timestamps(ts);
                }
                c.set_activity(a)
            }
            _ => c.clear_activity(),
        };
        // Discord closed: connect again next time.
        if sent.is_err() {
            client = None;
        }
    }
}

#[cfg(test)]
mod play_link_tests {
    #[test]
    fn opens_rym_through_the_play_page() {
        let l = super::play_link("dQw4w9WgXcQ", "Never Gonna Give You Up", "Rick Astley & Co");
        assert!(l.starts_with("https://lujhon67.github.io/RyM/play/?v=dQw4w9WgXcQ&t="), "{l}");
        assert!(l.contains("Rick+Astley+%26+Co") || l.contains("Rick%20Astley%20%26%20Co"), "{l}");
        assert!(super::play_link("aaaaaaaaaaa", &"x".repeat(900), "y").len() < 512);
    }
}

#[cfg(test)]
mod live {
    /// Sends a song to the Discord running here for 5 seconds and says what Discord answered:
    /// `cargo test --lib discord::live -- --ignored --nocapture`.
    #[test]
    #[ignore]
    fn discord_takes_the_song() {
        use discord_rich_presence::{DiscordIpc, DiscordIpcClient};
        let mut c = DiscordIpcClient::new(crate::config::DISCORD_APP_ID);
        println!("connect: {:?}", c.connect());
        // The last song played, as the app sends it.
        let t = crate::recent::tracks().into_iter().find(|t| crate::is_youtube(&t.video_id) && t.thumb.is_some()).unwrap();
        let cover = crate::api::thumb_sized(t.thumb.as_ref().unwrap(), 512);
        println!("cover ({} chars): {cover}", cover.len());
        let link = super::play_link(&t.video_id, &t.title, &t.artist);
        let now = crate::updates::now() as i64;
        let a = super::Activity::new()
            .activity_type(super::ActivityType::Listening)
            .status_display_type(super::StatusDisplayType::Details)
            .details(t.title.as_str())
            .state(t.artist.as_str())
            .assets(super::Assets::new().large_text(t.title.as_str()).large_image(cover.as_str()))
            .buttons(vec![super::Button::new("Play this song", link.as_str()), super::Button::new("Get RyM", super::GET_RYM)])
            .timestamps(super::Timestamps::new().start(now - 30).end(now + 150));
        println!("set: {:?}", c.set_activity(a));
        println!("answer: {:?}", c.recv());
        std::thread::sleep(std::time::Duration::from_secs(5));
        println!("clear: {:?}", c.clear_activity());
        let _ = c.close();
    }
}
