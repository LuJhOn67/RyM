//! RyM on the phone, as the Slint app does it: telling it what plays here, its remote, moving the
//! music over, Mix Tastes and this computer's address. The protocol is the library's `link`.

use super::*;
use rymplayer::link::{self, Announce};
use rymplayer::player_core::PeerWatch;
use std::net::{IpAddr, Ipv4Addr};
use std::sync::{Arc, Mutex};

#[derive(Default)]
pub(super) struct Phone {
    /// What the library's server answers phones from.
    link: Arc<Mutex<link::Playing>>,
    peers: PeerWatch,
    /// The phone of this account heard last: for likes and Mix Tastes.
    heard: Option<(IpAddr, u16, String)>,
    /// The phone's note waiting for "Play it here" ("take over by itself" off).
    ask: Option<(IpAddr, Announce)>,
    /// The notes' port is taken: RyM is open too.
    deaf: bool,
    /// This computer's address, looked up at most every 10 seconds.
    address: Option<(Instant, Option<Ipv4Addr>)>,
}

impl Phone {
    /// Signed out or switching: nothing is answered for the old account any more.
    pub(super) fn forget(&mut self) {
        if let Ok(mut p) = self.link.lock() {
            p.account = None;
        }
        (self.heard, self.ask) = (None, None);
    }

    fn account(&self) -> Option<String> {
        self.link.lock().ok().and_then(|p| p.account.clone())
    }

    /// Something was chosen here: the phone's music may move here again.
    pub(super) fn played_here(&mut self) {
        self.peers.played_here();
    }
}

/// The queue a phone can play (this computer's files aren't it), and the playing song's place in it.
fn for_phone(songs: &[Track], current: usize) -> (Vec<&Track>, usize) {
    if songs.get(current).is_some_and(|t| rymplayer::local::is_local(&t.video_id)) {
        return (Vec::new(), 0);
    }
    let (before, after) = songs.split_at(current.min(songs.len()));
    let online = |t: &&Track| !rymplayer::local::is_local(&t.video_id);
    let mut kept: Vec<&Track> = before.iter().rev().filter(online).take(100).collect();
    kept.reverse();
    let at = kept.len();
    kept.extend(after.iter().filter(online).take(401));
    if kept.len() == at {
        return (songs.iter().filter(online).take(401).collect(), 0);
    }
    (kept, at)
}

/// A phone's note is only a claim: its songs' covers are fetched from the music sites and nowhere else.
fn picture_is_safe(url: &str) -> bool {
    let Some(rest) = url.strip_prefix("https://") else { return false };
    let host = rest.split(['/', '?', '#']).next().unwrap_or_default();
    host.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'.' || b == b'-')
        && ["ytimg.com", "googleusercontent.com", "ggpht.com", "sndcdn.com"]
            .iter()
            .any(|site| host.strip_suffix(site).is_some_and(|sub| sub.is_empty() || sub.ends_with('.')))
}

fn from_phone(mut songs: Vec<Track>) -> Vec<Track> {
    for t in &mut songs {
        t.thumb = t.thumb.take().filter(|url| picture_is_safe(url));
    }
    songs
}

/// What a remote's word does here.
#[derive(Debug, PartialEq)]
enum Act {
    Toggle,
    Next,
    Prev,
    Seek(f32),
    Volume(f32),
    Nothing,
}

fn act(what: &str, value: f32, playing: bool) -> Act {
    match what {
        "toggle" => Act::Toggle,
        "play" if !playing => Act::Toggle,
        "pause" if playing => Act::Toggle,
        "next" => Act::Next,
        "prev" => Act::Prev,
        "seek" => Act::Seek(value.max(0.0)),
        "volume" => Act::Volume(value.clamp(0.0, 1.0)),
        _ => Act::Nothing,
    }
}

impl App {
    /// Listens for phones and answers them, on the library's own threads.
    pub(super) fn start_phone(&mut self) {
        let send = {
            let (tx, wake) = (self.tx.clone(), self.wake.clone());
            move |got: Got| {
                let _ = tx.send(got);
                if let Some(w) = &wake {
                    let _ = w.send_event(UserEvent::Wake);
                }
            }
        };
        let (heard, pause, control) = (send.clone(), send.clone(), send);
        // Only phones: this computer's own notes come back to it every second.
        self.phone.deaf = !link::listen(move |note, ip| {
            if note.kind == "phone" {
                heard(Got::Peer(note, ip));
            }
        });
        if let Ok(mut p) = self.phone.link.lock() {
            p.enabled = self.config.link_announce;
        }
        let device = std::env::var("COMPUTERNAME").unwrap_or_else(|_| "PC".into());
        link::announce(device, self.phone.link.clone(), move || pause(Got::LinkPause), move |what, value| control(Got::Remote(what, value)));
        self.phone_key();
    }

    /// The account's key, which says which phone is this person's.
    pub(super) fn phone_key(&self) {
        let c = &self.config;
        if !(c.link_announce || c.cross_ears) || self.phone.account().is_some() || !rymplayer::secret::has_cookie() {
            return;
        }
        self.ask_account(async {
            Got::LinkKey(
                async {
                    let api = signed().await?;
                    let account = api.clone().account().await?;
                    link::secret_key(api, &account.handle).await
                }
                .await,
            )
        });
    }

    pub(super) fn link_key(&mut self, key: anyhow::Result<String>) {
        match key {
            Ok(key) => {
                if let Ok(mut p) = self.phone.link.lock() {
                    p.account = Some(key);
                }
            }
            Err(e) => eprintln!("link key: {e}"),
        }
    }

    /// What `/state` and the notes tell the phones; called each time the loop goes to sleep.
    pub(super) fn tell_phones(&mut self) {
        if !self.config.link_announce {
            if let Ok(mut p) = self.phone.link.lock() {
                p.enabled = false;
                p.playing = false;
            }
            return;
        }
        let loaded = !self.loading && self.audio.as_ref().is_some_and(|a| a.is_loaded());
        let local = self.tracks.get(self.song).is_some_and(|t| rymplayer::local::is_local(&t.video_id));
        let length = self.length();
        let volume = self.audio.as_ref().map_or(0.8, |a| a.volume()).min(1.0);
        let (kept, current) = for_phone(&self.tracks, self.song);
        let Ok(mut p) = self.phone.link.lock() else { return };
        if !p.songs.iter().map(|t| &t.video_id).eq(kept.iter().map(|t| &t.video_id)) {
            p.songs = kept.into_iter().cloned().collect();
        }
        p.current = current;
        p.playing = self.playing && loaded && !local;
        // Asked from the player itself: `at` is only as fresh as the last frame.
        p.position = self.audio.as_ref().filter(|_| loaded).map_or(self.at, |a| a.position());
        p.since = Some(Instant::now());
        p.duration = length;
        p.volume = volume;
        p.remote = self.config.remote_control;
        // The settings may have changed elsewhere (RyM's window writes the same file).
        p.enabled = self.config.link_announce;
    }

    /// A phone's note: points synced, and its music moved (or offered) here.
    pub(super) fn heard_peer(&mut self, note: Announce, ip: IpAddr) {
        // A note arrived, so the port is ours after all (RyM closed while it was being tried).
        self.phone.deaf = false;
        if !(self.config.link_announce || self.config.cross_ears) {
            return;
        }
        let Some(key) = self.phone.account().filter(|k| link::same_account(&note.account, k)) else { return };
        let port = note.port;
        self.phone.heard = Some((ip, port, key.clone()));
        let k = key.clone();
        // RaM points and where long talks stopped; the library spaces these out itself.
        self.rt.spawn(async move {
            let _ = link::sync_points(ip, port, &k).await;
            let _ = link::sync_talks(ip, port, &k).await;
        });
        let idle = !self.loading && !self.audio.as_ref().is_some_and(|a| a.is_playing());
        if !self.phone.peers.wants(&note, Some(&key), idle, self.config.cross_ears) {
            return;
        }
        if self.config.link_auto {
            self.take_over(ip, note);
        } else {
            self.phone.ask = Some((ip, note));
        }
    }

    fn take_over(&self, ip: IpAddr, note: Announce) {
        let Some(key) = self.phone.account() else { return };
        self.ask_account(async move { Got::TookOver(note.device, link::take_over(ip, note.port, &key).await) });
    }

    pub(super) fn took_over(&mut self, device: String, state: anyhow::Result<link::State>) {
        match state {
            Ok(state) => {
                self.play_from(from_phone(state.songs.into_iter().map(Track::from).collect()), state.current);
                // The phone's second, used once the song opens.
                self.resume_at = state.position;
                self.toast(format!("{} {device}", self.tr("صارت تشتغل هنا، من", "Playing here, moved from")));
            }
            Err(e) => eprintln!("seamless music: {e}"),
        }
    }

    /// The phone took the music from here.
    pub(super) fn phone_took_music(&mut self) {
        // No taking it back for a while (until something is chosen here).
        self.phone.peers.phone_took();
        if self.playing {
            self.toggle();
            self.toast(self.tr("التلفون أخذ الأغاني", "Your phone took the music"));
        }
    }

    pub(super) fn remote(&mut self, what: &str, value: f32) {
        // A like made on the phone comes this way too, remote or not.
        if let Some(vid) = what.strip_prefix("like:") {
            return self.liked_elsewhere(vid, value > 0.5);
        }
        if !self.config.remote_control {
            return;
        }
        match act(what, value, self.playing) {
            Act::Toggle => self.toggle(),
            Act::Next => self.next(),
            Act::Prev => self.skip(-1),
            Act::Seek(secs) => {
                let length = self.length();
                if length > 0.0 {
                    self.seek_to(secs / length);
                }
            }
            Act::Volume(v) => {
                if let Some(a) = &self.audio {
                    a.set_volume(v);
                }
            }
            Act::Nothing => {}
        }
    }

    fn liked_elsewhere(&mut self, vid: &str, on: bool) {
        self.likes.set(vid, on);
        if !on {
            self.liked_tracks.retain(|t| t.video_id != vid);
        } else if !self.liked_tracks.iter().any(|t| t.video_id == vid)
            && let Some(t) = self.tracks.iter().find(|t| t.video_id == vid)
        {
            self.liked_tracks.insert(0, t.clone());
        }
        rymplayer::likes::save(&self.liked_tracks, &self.likes);
    }

    /// A like made here, told to the phone so its heart follows at once.
    pub(super) fn tell_like(&self, vid: &str, on: bool) {
        if !(self.config.link_announce || self.config.cross_ears) {
            return;
        }
        let Some((ip, port, key)) = self.phone.heard.clone() else { return };
        let vid = vid.to_string();
        self.rt.spawn(async move {
            let _ = link::send_like(ip, port, &key, &vid, on).await;
        });
    }

    fn mix_tastes(&mut self) {
        let Some((ip, port, key)) = self.phone.heard.clone() else {
            let msg = self.tr("بعد ما سمعت تلفون (نفس الواي فاي والحساب، وريم مفتوح عليه)", "No phone heard yet (same Wi-Fi and account, RyM open on it)");
            return self.toast(msg);
        };
        let msg = self.tr("أخلط أذواقكم…", "Mixing your tastes…");
        self.toast(msg);
        self.ask_account(async move { Got::Blended(link::fetch_top(ip, port, &key).await) });
    }

    pub(super) fn blended(&mut self, theirs: anyhow::Result<Vec<Track>>) {
        match theirs {
            Ok(theirs) => {
                let mixed = link::blend(rymplayer::ram_points::top_tracks(25), from_phone(theirs));
                if mixed.is_empty() {
                    let msg = self.tr("ماكو أغاني مفضلة بعد بأي جهاز", "No top songs yet on either device");
                    return self.toast(msg);
                }
                self.toast(format!("{}: {}", self.tr("خلط الأذواق", "Mix Tastes"), mixed.len()));
                self.play_from(mixed, 0);
            }
            Err(e) => self.toast(e.to_string()),
        }
    }

    /// "Take over by itself" off: the phone's song, and whether to play it here.
    pub(super) fn peer_card(&mut self, ui: &mut ui::Ui, fonts: &mut FontSystem, sw: f32, sh: f32, k: f32) {
        let Some((ip, note)) = &self.phone.ask else { return };
        if self.playing {
            self.phone.ask = None;
            return;
        }
        ui.layer = ui::OVER;
        let who = format!("{} {}", self.tr("يشتغل على", "Playing on"), note.device);
        let song = format!("{} — {}", note.title, note.artist);
        let labels = [self.tr("شغلها هنا", "Play it here"), self.tr("لا", "No")];
        let w = (ui.measure(fonts, &who, 15.0)[0].max(ui.measure(fonts, &song, 14.0)[0]) + 32.0 * k).max(320.0 * k).min(sw - 16.0 * k);
        let r = [(sw - w) / 2.0, (sh - 320.0 * k).max(0.0), w, 114.0 * k];
        ui.claim(r);
        ui.rect(r, 16.0 * k, [0.08, 0.08, 0.11, 0.94]);
        ui.border(r, 16.0 * k, 1.0 * k, [1.0, 1.0, 1.0, 0.2]);
        ui.text(fonts, &who, r[0] + 16.0 * k, r[1] + 14.0 * k, 15.0, [1.0; 4], w - 32.0 * k);
        ui.text(fonts, &song, r[0] + 16.0 * k, r[1] + 40.0 * k, 14.0, [1.0, 1.0, 1.0, 0.7], w - 32.0 * k);
        match super::extras::button_row(ui, fonts, r[0] + 16.0 * k, r[1] + 70.0 * k, k, &labels) {
            Some(0) => {
                let (ip, note) = (*ip, note.clone());
                self.phone.ask = None;
                self.take_over(ip, note);
            }
            Some(_) => self.phone.ask = None,
            None => {}
        }
    }

    pub(super) fn phone_rows(&mut self, ui: &mut ui::Ui, fonts: &mut FontSystem, x: f32, mut y: f32, k: f32) -> f32 {
        let head = self.tr("التلفون", "Phone");
        ui.text(fonts, head, x, y, 20.0, [1.0, 1.0, 1.0, 0.8], f32::MAX);
        y += 34.0 * k;
        if self.phone.address.is_none_or(|(at, _)| at.elapsed().as_secs() >= 10) {
            self.phone.address = Some((Instant::now(), link::lan_ipv4()));
        }
        let ip = self.phone.address.and_then(|a| a.1);
        let address = match ip {
            Some(ip) => format!("{}: {ip}", self.tr("انسخ عنوان هالحاسبة", "Copy this PC's address")),
            None => self.tr("ماكو شبكة", "Not on a network").to_string(),
        };
        let mix = self.tr("خلط الأذواق ويه التلفون", "Mix Tastes with the phone");
        match super::extras::button_row(ui, fonts, x, y, k, &[mix, &address]) {
            Some(0) => self.mix_tastes(),
            Some(1) => {
                if let Some(ip) = ip {
                    ui::copy_text(&ip.to_string());
                    let msg = self.tr("انتسخ العنوان", "Address copied");
                    self.toast(msg);
                }
            }
            _ => {}
        }
        y += 40.0 * k;
        type Switch = fn(&mut rymplayer::config::Config) -> &mut bool;
        let switches: [(&str, &str, Switch); 4] = [
            ("أغاني التلفون تنتقل هنا من يكون المشغل فاضي", "Move the phone's music here when idle", |c| &mut c.cross_ears),
            ("ينقلها وحده (طافي: يسألك أول)", "Take it over by itself (off: asks first)", |c| &mut c.link_auto),
            ("خبّر التلفون بالشغال هنا", "Tell the phone what plays here", |c| &mut c.link_announce),
            ("التحكم من التلفون", "Remote from the phone", |c| &mut c.remote_control),
        ];
        for (ar, en, field) in switches {
            let on = *field(&mut self.config);
            let state = if on { self.tr("شغال", "On") } else { self.tr("طافي", "Off") };
            let label = format!("{}: {state}", self.tr(ar, en));
            if super::extras::button_row(ui, fonts, x, y, k, &[&label]).is_some() {
                *field(&mut self.config) = !on;
                self.save_config();
                if !self.config.link_announce && let Ok(mut p) = self.phone.link.lock() {
                    p.enabled = false;
                    p.playing = false;
                }
                self.phone_key();
            }
            y += 40.0 * k;
        }
        if self.phone.deaf {
            let note = self.tr("ريم مفتوح هم: سدّه وافتح هذا المشغل من جديد حتى يسمع التلفون", "RyM is open too: close it and reopen this player to hear the phone");
            ui.text(fonts, note, x, y, 13.0, [1.0, 1.0, 1.0, 0.55], f32::MAX);
            y += 24.0 * k;
        }
        y + 8.0 * k
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn song(id: &str) -> Track {
        Track { video_id: id.into(), title: id.into(), artist: String::new(), album: String::new(), duration: String::new(), thumb: None, album_id: None, artist_id: None, link: None }
    }

    #[test]
    fn a_phone_gets_the_queue_without_this_computers_files() {
        let songs = [song("a"), song("file:C:/Music/x.mp3"), song("b"), song("c")];
        let (kept, current) = for_phone(&songs, 2);
        assert_eq!(kept.iter().map(|t| t.video_id.as_str()).collect::<Vec<_>>(), ["a", "b", "c"]);
        assert_eq!(current, 1);
        assert_eq!(for_phone(&[], 0).1, 0);
    }

    #[test]
    fn bounded_phone_queue_preserves_the_transmitted_window() {
        let songs: Vec<_> = (0..1500).map(|i| song(&if i % 7 == 0 {
            format!("file:/music/{i}.mp3")
        } else { format!("song{i}") })).collect();
        for current in [0, 1, 6, 7, 100, 750, 1499, 1500, 2000] {
            if songs.get(current).is_some_and(|t| rymplayer::local::is_local(&t.video_id)) {
                let (kept, index) = for_phone(&songs, current);
                assert!(kept.is_empty());
                assert_eq!(index, 0);
                continue;
            }
            let original: Vec<_> = songs.iter().enumerate().filter(|(_, t)| !rymplayer::local::is_local(&t.video_id)).collect();
            let at = original.iter().position(|(i, _)| *i >= current).unwrap_or(0);
            let start = at.saturating_sub(100);
            let end = (at + 401).min(original.len());
            let (bounded, index) = for_phone(&songs, current);
            let expected: Vec<_> = original[start..end].iter().map(|(_, t)| t.video_id.as_str()).collect();
            assert_eq!(bounded.iter().map(|t| t.video_id.as_str()).collect::<Vec<_>>(), expected, "current={current}");
            assert_eq!(index, at - start, "current={current}");
        }
        let local_only = vec![song("file:/music/a"), song("file:/music/b")];
        let (empty, index) = for_phone(&local_only, 1);
        assert!(empty.is_empty());
        assert_eq!(index, 0);
        let end_local = vec![song("a"), song("b"), song("file:/music/x")];
        let (kept, index) = for_phone(&end_local, 3);
        assert_eq!(kept.iter().map(|t| t.video_id.as_str()).collect::<Vec<_>>(), ["a", "b"]);
        assert_eq!(index, 0);
    }

    #[test]
    fn local_playback_announces_no_other_song() {
        let songs = [song("online-a"), song("file:/music/x"), song("online-b")];
        let (kept, current) = for_phone(&songs, 1);
        let playing = link::Playing { account: Some("key".into()), enabled: true,
            songs: kept.into_iter().cloned().collect(), current, playing: false, ..Default::default() };
        let note: serde_json::Value = serde_json::from_str(&playing.note("pc", 1).unwrap()).unwrap();
        assert!(note.get("video_id").is_none());
        assert_eq!(note["playing"], false);
        assert!(playing.state().is_none());
    }

    #[test]
    fn bounded_phone_queue_matches_serialized_state() {
        let songs: Vec<_> = (0..1200).map(|i| song(&format!("song{i}"))).collect();
        let (kept, current) = for_phone(&songs, 700);
        let playing = link::Playing { songs: kept.into_iter().cloned().collect(), current, ..Default::default() };
        let state: serde_json::Value = serde_json::from_str(&playing.state().unwrap()).unwrap();
        let listed = state["songs"].as_array().unwrap();
        assert_eq!(listed.len(), 501);
        assert_eq!(state["current"], 100);
        assert_eq!(listed[0]["video_id"], "song600");
        assert_eq!(listed[500]["video_id"], "song1100");
        assert!(link::Playing::default().state().is_none());
    }

    #[test]
    fn the_remotes_words_do_only_what_they_say() {
        assert_eq!(act("play", 0.0, true), Act::Nothing);
        assert_eq!(act("play", 0.0, false), Act::Toggle);
        assert_eq!(act("pause", 0.0, false), Act::Nothing);
        assert_eq!(act("pause", 0.0, true), Act::Toggle);
        assert_eq!(act("volume", 7.0, true), Act::Volume(1.0));
        assert_eq!(act("seek", -3.0, true), Act::Seek(0.0));
        assert_eq!(act("format c:", 0.0, true), Act::Nothing);
    }

    #[test]
    fn a_cover_from_a_phone_is_only_fetched_from_the_music_sites() {
        assert!(picture_is_safe("https://i.ytimg.com/vi/x/hq.jpg"));
        assert!(picture_is_safe("https://lh3.googleusercontent.com/a=w544"));
        assert!(picture_is_safe("https://i1.sndcdn.com/artworks.jpg"));
        for bad in ["http://i.ytimg.com/x", "https://192.168.1.1/admin", "https://ytimg.com.evil.example/x", "https://evilytimg.com/x", "file:///C:/x.png", "https://i.ytimg.com@192.168.1.1/x", "https://192.168.1.1\\@i.ytimg.com/x"] {
            assert!(!picture_is_safe(bad), "{bad}");
        }
    }
}
