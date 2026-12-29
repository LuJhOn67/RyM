//! The accounts RyM knows, from the same settings: Last.fm, Discord, RyM huB and the YouTube sign-in.

use super::*;

const LASTFM_KEY_FIELD: u64 = 47;
const LASTFM_SECRET_FIELD: u64 = 48;
const DISCORD_ID_FIELD: u64 = 49;
const HUB_NAME_FIELD: u64 = 50;
const HUB_CODE_FIELD: u64 = 51;
const SWITCH_ACCOUNT: u8 = 3;
pub(super) const SIGN_OUT: u8 = 4;

/// What the Last.fm button does next.
#[derive(PartialEq, Debug)]
enum Step {
    Disconnect,
    NeedKey,
    Start,
    Finish,
}

fn lastfm_step(session: &str, key: &str, secret: &str, waiting: bool) -> Step {
    match () {
        _ if !session.is_empty() => Step::Disconnect,
        _ if key.is_empty() || secret.is_empty() => Step::NeedKey,
        _ if waiting => Step::Finish,
        _ => Step::Start,
    }
}

/// RyM huB gets each YouTube song once, when sharing is on or the account is linked (listening XP).
fn should_share(share: bool, key: &str, id: &str, shared: &str) -> bool {
    (share || !key.is_empty()) && rymplayer::is_youtube(id) && id != shared
}

/// A reply asked for under an account that has since been left is dropped.
pub(super) fn current(got: Got, account: u32) -> Option<Got> {
    match got {
        Got::Account(asked, inner) => (asked == account).then_some(*inner),
        other => Some(other),
    }
}

#[derive(Default)]
pub(super) struct Accounts {
    /// Last.fm's token, between "Connect" and "Finish connecting".
    token: Option<String>,
    /// What is typed into the link code field.
    code: String,
    /// The song RyM huB has already heard about.
    shared: String,
}

impl App {
    /// Tells RyM huB about the song playing, as the Slint app does.
    pub(super) fn hub_share(&mut self) {
        let Some(t) = self.tracks.get(self.song).filter(|_| self.playing) else { return };
        let (share, key) = (self.config.hub_share, self.config.hub_key.clone());
        if !should_share(share, &key, &t.video_id, &self.accounts.shared) {
            return;
        }
        self.accounts.shared = t.video_id.clone();
        let (id, name) = (t.video_id.clone(), self.config.hub_name.clone());
        self.rt.spawn(async move {
            if let Err(e) = rymplayer::discord::share_now_playing(id, name, key, share).await {
                eprintln!("RyM huB: {e}");
            }
        });
    }

    pub(super) fn lastfm_token(&mut self, answer: anyhow::Result<(String, String)>) {
        match answer {
            Ok((token, page)) => {
                self.accounts.token = Some(token);
                let _ = rymplayer::updates::open_link(&page);
                self.toast(self.tr("اسمح لريم بصفحة Last.fm الي انفتحت، وبعدين اضغط «أكمل الربط»", "Allow RyM on the Last.fm page that opened, then press “Finish connecting”"));
            }
            Err(e) => self.toast(e.to_string()),
        }
    }

    pub(super) fn lastfm_session(&mut self, answer: anyhow::Result<(String, String)>) {
        match answer {
            Ok((session, user)) => {
                self.accounts.token = None;
                self.config.lastfm_session = session;
                self.config.lastfm_user = user.clone();
                self.save_config();
                self.toast(format!("Last.fm: {user}"));
            }
            Err(e) => self.toast(e.to_string()),
        }
    }

    pub(super) fn hub_linked(&mut self, answer: anyhow::Result<String>) {
        match answer {
            Ok(key) => {
                self.config.hub_key = key;
                self.save_config();
                self.toast(self.tr("انربط بـ RyM huB", "Linked to RyM huB"));
            }
            Err(e) => self.toast(format!("{} ({e})", self.tr("الكود ما اشتغل (يبقى ١٥ دقيقة)", "That code didn't work (codes last 15 minutes)"))),
        }
    }

    /// What was read for the account before: gone.
    pub(super) fn forget_feed(&mut self) {
        self.page_origin = None;
        self.page_interrupted_shelf = false;
        self.shelf_pending = false;
        self.account += 1;
        (self.for_you_at, self.home_at) = (None, None);
        self.for_you.clear();
    }

    /// Signs out of YouTube as the Slint app does: nothing of the account stays in this window.
    pub(super) fn sign_out(&mut self) {
        rymplayer::secret::forget_cookie();
        rymplayer::likes::forget();
        self.likes = Default::default();
        self.liked_tracks.clear();
        self.phone.forget();
        self.playlists.clear();
        self.forget_feed();
        // Their dropped answers would leave these waiting.
        (self.radio_coming, self.search_asked_for) = (false, None);
        // The open list may be the account's: only the song playing stays of it.
        self.song = keep_playing(&mut self.tracks, self.song, Vec::new());
        self.queue.clear();
        self.reset_scroll();
        self.kb_row = None;
        self.open_shelf(Shelf::Recent);
    }

    /// Reads the account's liked songs from YouTube Music.
    pub(super) fn fetch_likes(&self) {
        if !rymplayer::secret::has_cookie() {
            return;
        }
        let limit = self.config.liked_limit;
        self.ask_account(async move { Got::Liked(async { signed().await?.playlist_all(rymplayer::api::LIKED_ID.into(), limit).await }.await) });
    }

    pub(super) fn take_likes(&mut self, list: anyhow::Result<Vec<Track>>) {
        match list {
            Ok(list) => {
                self.likes.sync(list.iter().map(|t| t.video_id.clone()));
                self.liked_tracks = self.likes.shown(list, &self.liked_tracks);
                rymplayer::likes::save(&self.liked_tracks, &self.likes);
                if self.shelf == Shelf::Liked && self.view_title.is_none() && self.page_origin.is_none() {
                    self.open_shelf(Shelf::Liked);
                }
            }
            Err(e) => self.toast(format!("{} ({e})", self.tr("ما گدرت أجيب إعجاباتك", "Couldn't get your liked songs"))),
        }
    }

    fn switch_account(&mut self) {
        self.sign_out();
        self.start_sign_in();
    }

    pub(super) fn account_rows(&mut self, ui: &mut ui::Ui, fonts: &mut FontSystem, x: f32, mut y: f32, max_x: f32, k: f32) -> f32 {
        let head = self.tr("الحسابات", "Accounts");
        ui.text(fonts, head, x, y, 20.0, [1.0, 1.0, 1.0, 0.8], f32::MAX);
        y += 34.0 * k;
        let half = ((max_x - x - 8.0 * k) / 2.0).min(320.0 * k);
        let second = x + half + 8.0 * k;

        // Last.fm: the two keys (Enter saves), then the button.
        let step = lastfm_step(&self.config.lastfm_session, &self.config.lastfm_key, &self.config.lastfm_secret, self.accounts.token.is_some());
        if step != Step::Disconnect {
            let key_hint = self.tr("مفتاح Last.fm (Enter)", "Last.fm API key (Enter)");
            let secret_hint = self.tr("السر المشترك (Enter)", "Shared secret (Enter)");
            let typed_key = ui.secret_field(fonts, LASTFM_KEY_FIELD, [x, y, half, 34.0 * k], &mut self.config.lastfm_key, key_hint);
            let typed_secret = ui.secret_field(fonts, LASTFM_SECRET_FIELD, [second, y, half, 34.0 * k], &mut self.config.lastfm_secret, secret_hint);
            if typed_key || typed_secret {
                self.save_config();
            }
            y += 40.0 * k;
        }
        let label = match step {
            Step::Disconnect => self.tr("افصل Last.fm", "Disconnect Last.fm"),
            Step::Finish => self.tr("أكمل الربط", "Finish connecting"),
            Step::Start | Step::NeedKey => self.tr("اربط Last.fm", "Connect Last.fm"),
        };
        if super::extras::button_row(ui, fonts, x, y, k, &[label]).is_some() {
            let (key, secret) = (self.config.lastfm_key.clone(), self.config.lastfm_secret.clone());
            match step {
                Step::Disconnect => {
                    self.config.lastfm_session.clear();
                    self.config.lastfm_user.clear();
                    self.save_config();
                }
                Step::NeedKey => self.toast(self.tr("خلي مفتاح Last.fm والسر أول (last.fm/api)", "Put your Last.fm API key and secret first (last.fm/api)")),
                Step::Start => self.ask(async move { Got::LastFmToken(rymplayer::lastfm::start(&key, &secret).await) }),
                Step::Finish => {
                    let token = self.accounts.token.clone().unwrap_or_default();
                    self.ask(async move { Got::LastFmSession(rymplayer::lastfm::finish(&key, &secret, &token).await) });
                }
            }
        }
        y += 40.0 * k;

        let id_hint = self.tr("رقم تطبيق Discord مالك (اختياري، Enter)", "Your own Discord application id (optional, Enter)");
        if ui.field(fonts, DISCORD_ID_FIELD, [x, y, half, 34.0 * k], &mut self.config.discord_app_id, id_hint) {
            self.save_config();
        }
        y += 40.0 * k;

        // RyM huB, RyM's Discord server.
        let share = format!("{}: {}", self.tr("شارك الي أسمعه بـ RyM huB", "Share what I play in RyM huB"), match (self.config.arabic, self.config.hub_share) {
            (true, true) => "شغال",
            (true, false) => "طافي",
            (false, true) => "On",
            (false, false) => "Off",
        });
        let unlink = self.tr("افصل RyM huB", "Unlink RyM huB");
        let labels: &[&str] = if self.config.hub_key.is_empty() { &[&share] } else { &[&share, unlink] };
        match super::extras::button_row(ui, fonts, x, y, k, labels) {
            Some(0) => {
                self.config.hub_share = !self.config.hub_share;
                self.save_config();
            }
            Some(1) => {
                let key = std::mem::take(&mut self.config.hub_key);
                self.save_config();
                self.rt.spawn(rymplayer::discord::unlink_hub(key));
                self.toast(self.tr("انفصل عن RyM huB", "Unlinked from RyM huB"));
            }
            _ => {}
        }
        y += 40.0 * k;
        let name_hint = self.tr("الاسم الي يطلع هناك (Enter)", "Name shown there (Enter)");
        let code_hint = self.tr("كود الربط من ‎/link‎ (Enter)", "Link code from /link (Enter)");
        if ui.field(fonts, HUB_NAME_FIELD, [x, y, half, 34.0 * k], &mut self.config.hub_name, name_hint) {
            self.config.hub_name = self.config.hub_name.trim().chars().take(32).collect();
            self.save_config();
        }
        if ui.field(fonts, HUB_CODE_FIELD, [second, y, half, 34.0 * k], &mut self.accounts.code, code_hint) && !self.accounts.code.trim().is_empty() {
            let code = std::mem::take(&mut self.accounts.code).trim().to_string();
            self.ask(async move { Got::HubLinked(rymplayer::discord::link_hub(code).await) });
        }
        y += 40.0 * k;

        let other = self.tr("حساب يوتيوب ثاني (يطلعك ويفتح الدخول)", "Another YouTube account (signs out, then signs in)");
        if super::extras::button_row(ui, fonts, x, y, k, &[other]).is_some() {
            if super::points::pressed_twice(&mut self.reset_asked, SWITCH_ACCOUNT) {
                self.switch_account();
            } else {
                self.toast(self.tr("اضغط مرة ثانية للتأكيد", "Press again to confirm"));
            }
        }
        y + 48.0 * k
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_last_fm_button_connects_finishes_then_disconnects() {
        assert_eq!(lastfm_step("", "", "s", false), Step::NeedKey);
        assert_eq!(lastfm_step("", "k", "", false), Step::NeedKey);
        assert_eq!(lastfm_step("", "k", "s", false), Step::Start);
        assert_eq!(lastfm_step("", "k", "s", true), Step::Finish);
        assert_eq!(lastfm_step("session", "", "", false), Step::Disconnect);
    }

    #[test]
    fn a_song_reaches_rym_hub_once_and_only_when_shared_or_linked() {
        assert!(should_share(true, "", "dQw4w9WgXcQ", ""));
        assert!(should_share(false, "key", "dQw4w9WgXcQ", "another0000"));
        assert!(!should_share(false, "", "dQw4w9WgXcQ", ""), "neither shared nor linked");
        assert!(!should_share(true, "", "dQw4w9WgXcQ", "dQw4w9WgXcQ"), "already sent");
        assert!(!should_share(true, "", "file:C:/Music/song.mp3", ""), "a file on this computer");
    }

    #[test]
    fn a_reply_from_the_account_before_is_dropped() {
        let reply = || Got::Account(1, Box::new(Got::Said("x".into())));
        assert!(matches!(current(reply(), 1), Some(Got::Said(_))));
        assert!(current(reply(), 2).is_none());
        assert!(current(Got::Said("y".into()), 2).is_some());
    }
}
