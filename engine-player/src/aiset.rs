//! The settings' AI part (RyM's providers and key) and the two helps the engine runs itself:
//! sorting new artists into kinds, and putting a radio's coming songs in order.

use super::*;
use rymplayer::ai::{self, Provider};
use std::collections::HashSet;

/// The AI part's own state.
#[derive(Default)]
pub(super) struct AiUi {
    /// Whether a key is saved, and the model automatic means now; None: read them again.
    seen: Option<(bool, String)>,
    /// The fields: a new key, a model typed by name, a custom provider's address.
    key: String,
    model: String,
    base: String,
    /// The models the model button goes round, and whose they are.
    models: (Server, Vec<String>),
    /// How the last thing asked from the settings went.
    text: String,
    busy: bool,
    /// Removing the key was pressed once.
    armed: bool,
    sure: Option<Sure>,
    /// The songs of the radio playing, and those Up next was already asked about.
    radio: HashSet<String>,
    ordered: HashSet<String>,
}

/// The provider (and a custom one's address) a list or an answer belongs to.
type Server = (String, String);

/// What Enter in the address field does.
#[derive(Debug, PartialEq)]
enum Step {
    Save,
    /// A second Enter is needed: the saved key would go to another server.
    AskFirst,
    /// The saved key would travel in the open.
    Refuse,
}

/// Whether picking `to` needs a second press: the saved key would be sent there.
fn ask_first(has_key: bool, to: Provider, sure: Option<&Sure>) -> bool {
    has_key && to != Provider::Off && sure != Some(&Sure::Provider(to))
}

fn address_step(has_key: bool, old: &str, new: &str, sure: Option<&Sure>) -> Step {
    if !has_key || new.is_empty() {
        Step::Save
    } else if !private(new) {
        Step::Refuse
    } else if same_server(old, new) || matches!(sure, Some(Sure::Address(a)) if a == new) {
        Step::Save
    } else {
        Step::AskFirst
    }
}

impl AiUi {
    /// A new radio's songs: all of them may be asked about, also ones asked about before.
    fn radio_now(&mut self, tracks: &[Track]) {
        self.radio = tracks.iter().map(|t| t.video_id.clone()).collect();
        self.ordered.clear();
    }

    /// The model button's list, if it was read from `server`.
    fn models_for(&self, server: &Server) -> &[String] {
        if self.models.0 == *server { &self.models.1 } else { &[] }
    }
}

/// The model button's next name: automatic (empty), then each of `models`.
fn next_model(now: &str, models: &[String]) -> String {
    let next = models.iter().position(|m| m == now).map_or(0, |i| i + 1);
    models.get(next).cloned().unwrap_or_default()
}

/// What was typed in the key field, if there is something to save. An empty field keeps the key.
fn key_to_save(typed: &str) -> Option<&str> {
    Some(typed.trim()).filter(|k| !k.is_empty())
}

/// The radio's songs to ask about: the ones after the next (that one may be loading already),
/// at least three and all the radio's, unless three of them were put in order before.
fn coming_to_order(tracks: &[Track], song: usize, radio: &HashSet<String>, ordered: &HashSet<String>, batch: usize) -> Option<Vec<Track>> {
    let after = tracks.get(song.checked_add(2)?..)?;
    let coming = &after[..after.len().min(batch)];
    // Copied only when it'll be asked: this runs on every frame of a radio's song.
    (coming.len() >= 3 && coming.iter().all(|t| radio.contains(&t.video_id)) && coming.iter().filter(|t| ordered.contains(&t.video_id)).count() < 3)
        .then(|| coming.to_vec())
}

/// Whether a key sent to `address` stays private: https, or this computer itself.
fn private(address: &str) -> bool {
    let Ok(url) = reqwest::Url::parse(address) else { return false };
    let host = url.host_str().unwrap_or_default().trim_start_matches('[').trim_end_matches(']');
    url.scheme() == "https" || (url.scheme() == "http" && (host == "localhost" || host.parse::<std::net::IpAddr>().is_ok_and(|ip| ip.is_loopback())))
}

/// What keeps the AI from being asked.
#[derive(Debug, PartialEq)]
enum Missing {
    Address,
    Https,
    Key,
}

/// Which it is, when there are no settings to ask with. A custom server needs no key, so with an
/// http address the settings are only held back because a saved key would be sent in the open.
fn missing(provider: Provider, base: &str) -> Missing {
    match (provider, base.trim()) {
        (Provider::Custom, "") => Missing::Address,
        (Provider::Custom, b) if !private(b) => Missing::Https,
        _ => Missing::Key,
    }
}

/// Whether two addresses are the same server (scheme, host and port).
fn same_server(a: &str, b: &str) -> bool {
    let server = |s| reqwest::Url::parse(s).ok().map(|u| u.origin()).filter(|o| o.is_tuple());
    server(a).is_some_and(|a| server(b) == Some(a))
}

/// RyM's AI settings, unless asking with them would send the key in the open.
pub(super) fn ai_settings() -> Option<ai::Settings> {
    ai::settings().filter(|s| s.key.is_none() || private(&s.base))
}

/// Something that would take the saved key somewhere new: it's done on the second press.
#[derive(Clone, PartialEq)]
enum Sure {
    Provider(Provider),
    Address(String),
}

impl App {
    fn provider(&self) -> Provider {
        Provider::from_name(&self.config.ai_provider)
    }

    /// Off the settings page: its fields let go of the keyboard, and a typed key is forgotten.
    pub(super) fn leave_ai(&mut self, ui: &mut ui::Ui) {
        if matches!(ui.focus, Some(TASTE_FIELD | DATE_FIELD | AUTOEQ_FIELD | KEY_FIELD | MODEL_FIELD | BASE_FIELD)) {
            ui.focus = None;
        }
        self.ai.key.clear();
        self.ai.armed = false;
        self.ai.sure = None;
        self.ai.seen = None;
    }

    /// RyM's settings changed: what's shown is read again.
    pub(super) fn ai_changed(&mut self) {
        self.ai.seen = None;
    }

    /// The settings' AI rows from `y`; returns where they end.
    pub(super) fn ai_section(&mut self, ui: &mut ui::Ui, fonts: &mut FontSystem, x: f32, mut y: f32, max_x: f32, k: f32) -> f32 {
        let provider = self.provider();
        if self.ai.seen.is_none() {
            let auto = ai::auto_model(provider).unwrap_or_else(|| provider.default_model().to_string());
            self.ai.seen = Some((rymplayer::secret::read_named(ai::KEY_NAME).is_some(), auto));
            if ui.focus != Some(MODEL_FIELD) {
                self.ai.model = self.config.ai_model.clone();
            }
            if ui.focus != Some(BASE_FIELD) {
                self.ai.base = self.config.ai_base.clone();
            }
        }
        let (has_key, auto) = self.ai.seen.clone().unwrap_or_default();
        let dim = [1.0, 1.0, 1.0, 0.55];
        let width = (max_x - x).min(420.0 * k);
        ui.text(fonts, self.tr("الذكاء الاصطناعي (RyM AI)", "AI (RyM AI)"), x, y, 20.0, [1.0, 1.0, 1.0, 0.8], f32::MAX);
        y += 34.0 * k;

        let mut cx = x;
        for p in Provider::ALL {
            let name = if p == Provider::Off { self.tr("طافي", "Off") } else { p.name() };
            let w = ui.measure(fonts, name, 14.0)[0] + 24.0 * k;
            if cx > x && cx + w > max_x {
                (cx, y) = (x, y + 40.0 * k);
            }
            let r = [cx, y, w, 32.0 * k];
            if p == provider {
                ui.chosen(r, self.round(r[3]), self.picked(0.22));
            }
            if ui.button(fonts, r, name) && p != provider {
                if ask_first(has_key, p, self.ai.sure.as_ref()) {
                    self.ai.sure = Some(Sure::Provider(p));
                } else {
                    self.pick_provider(p);
                }
            }
            cx += w + 8.0 * k;
        }
        y += 42.0 * k;
        if let Some(Sure::Provider(p)) = self.ai.sure {
            let name = p.name();
            let mut text = if self.config.arabic {
                format!("المفتاح المحفوظ راح ينرسل إلى {name}. إذا مو مفتاحه امسحه أول. اضغط {name} مرة ثانية للتأكيد")
            } else {
                format!("The saved key will be sent to {name}. If it isn't theirs, remove it first. Press {name} again to confirm")
            };
            // A custom server is only known by its address.
            if p == Provider::Custom && !self.config.ai_base.is_empty() {
                text = format!("{text}\n{}", self.config.ai_base);
            }
            y = small_text(ui, fonts, &text, WARNING, x, y, max_x, k);
        }
        let off = self.provider() == Provider::Off;
        if !off && provider != Provider::Ollama {
            ui.text(fonts, provider.key_from(), x, y, 13.0, dim, max_x - x);
            y += 22.0 * k;
            let hint = if has_key {
                self.tr("مفتاح محفوظ — الصق جديد و Enter", "A key is saved — paste a new one, Enter")
            } else {
                self.tr("الصق المفتاح و Enter", "Paste the key, then Enter")
            };
            if ui.secret_field(fonts, KEY_FIELD, [x, y, width, 34.0 * k], &mut self.ai.key, hint) {
                self.save_key();
            }
            y += 42.0 * k;
        }
        // Whatever is picked: a saved key can always be removed.
        if has_key {
            let label = if self.ai.armed { self.tr("متأكد؟ اضغط مرة ثانية", "Sure? Press again") } else { self.tr("امسح المفتاح", "Remove the key") };
            let w = ui.measure(fonts, label, 14.0)[0] + 24.0 * k;
            if ui.button(fonts, [x, y, w, 32.0 * k], label) {
                if self.ai.armed {
                    self.write_key("");
                } else {
                    self.ai.armed = true;
                }
            }
            y += 42.0 * k;
        }
        if off {
            return y;
        }
        if provider == Provider::Custom {
            let hint = self.tr("العنوان، مثل http://localhost:1234/v1 و Enter", "Address, like http://localhost:1234/v1, then Enter");
            if ui.field(fonts, BASE_FIELD, [x, y, width, 34.0 * k], &mut self.ai.base, hint) {
                self.take_address(has_key);
            }
            y += 42.0 * k;
            if matches!(self.ai.sure, Some(Sure::Address(_))) {
                let text = self.tr("المفتاح المحفوظ راح ينرسل لهذا السيرفر الجديد. اضغط Enter مرة ثانية للتأكيد", "The saved key will be sent to this new server. Press Enter again to confirm");
                y = small_text(ui, fonts, text, WARNING, x, y, max_x, k);
            }
        }

        let model = if self.config.ai_model.is_empty() {
            format!("{} ({})", self.tr("الموديل: تلقائي", "Model: Automatic"), if auto.is_empty() { "?" } else { &auto })
        } else {
            format!("{}: {}", self.tr("الموديل", "Model"), self.config.ai_model)
        };
        let w = ui.measure(fonts, &model, 14.0)[0] + 24.0 * k;
        if ui.button(fonts, [x, y, w, 32.0 * k], &model) {
            self.press_model();
        }
        y += 40.0 * k;
        let hint = self.tr("أو اكتب اسم الموديل (فارغ = تلقائي) و Enter", "Or type a model's name (empty: automatic), Enter");
        if ui.field(fonts, MODEL_FIELD, [x, y, width, 34.0 * k], &mut self.ai.model, hint) {
            self.config.ai_model = self.ai.model.trim().to_string();
            self.save_config();
        }
        y += 44.0 * k;

        let switches = [
            (self.tr("فرز أنواع الفنانين", "Tell the kinds apart"), self.config.ai_kinds),
            (self.tr("ترتيب القادم", "Order Up next"), self.config.ai_up_next),
            (self.tr("اختيارات الذكاء", "AI picks"), self.config.ai_picks),
        ];
        let mut cx = x;
        for (i, (label, on)) in switches.into_iter().enumerate() {
            let w = ui.measure(fonts, label, 14.0)[0] + 24.0 * k;
            if cx > x && cx + w > max_x {
                (cx, y) = (x, y + 40.0 * k);
            }
            let r = [cx, y, w, 32.0 * k];
            if on {
                ui.chosen(r, self.round(r[3]), self.picked(0.22));
            }
            if ui.button(fonts, r, label) {
                match i {
                    0 => self.config.ai_kinds = !on,
                    1 => self.config.ai_up_next = !on,
                    _ => self.config.ai_picks = !on,
                }
                self.save_config();
            }
            cx += w + 8.0 * k;
        }
        y += 42.0 * k;

        let labels = [self.tr("جرّب الاتصال", "Test the AI"), self.tr("أرخص موديل يشتغل (للتلقائي)", "Cheapest model that works (for Automatic)")];
        match super::extras::button_row(ui, fonts, x, y, k, &labels) {
            Some(0) => self.ask_ai(false),
            Some(_) => self.ask_ai(true),
            None => {}
        }
        y += 40.0 * k;
        let said = if self.ai.text.is_empty() { ai::status() } else { self.ai.text.clone() };
        let note = self.tr("اللي ينرسل: أسماء الأغاني والفنانين فقط", "What's sent: song titles and artists only");
        y = small_text(ui, fonts, &said, [1.0, 1.0, 1.0, 0.75], x, y, max_x, k);
        small_text(ui, fonts, note, dim, x, y, max_x, k) + 12.0 * k
    }

    /// Enter in the address field.
    fn take_address(&mut self, has_key: bool) {
        let new = self.ai.base.trim().to_string();
        match address_step(has_key, &self.config.ai_base, &new, self.ai.sure.as_ref()) {
            Step::Refuse => {
                self.ai.text = self.tr("ما انحفظ: http مو مشفّر والمفتاح ينرسل بيه. استعمل https أو امسح المفتاح", "Not saved: http would send your key in the open. Use https, or remove the key").into();
                self.ai.sure = None;
            }
            Step::AskFirst => self.ai.sure = Some(Sure::Address(new)),
            Step::Save => {
                self.config.ai_base = new;
                self.ai.sure = None;
                self.save_config();
            }
        }
    }

    fn pick_provider(&mut self, p: Provider) {
        self.config.ai_provider = p.name().to_string();
        // Another provider's model name doesn't fit this one.
        self.config.ai_model.clear();
        self.ai.text.clear();
        self.ai.armed = false;
        self.ai.sure = None;
        self.ai.seen = None;
        self.save_config();
        ai::forget_picks();
    }

    fn save_key(&mut self) {
        let typed = std::mem::take(&mut self.ai.key);
        if let Some(key) = key_to_save(&typed) {
            self.write_key(key);
        }
    }

    /// Saves the key sealed (RyM's file); an empty one removes it.
    fn write_key(&mut self, key: &str) {
        self.ai.armed = false;
        self.ai.sure = None;
        self.ai.seen = None;
        self.ai.text = match rymplayer::secret::write_named(ai::KEY_NAME, key) {
            Ok(()) if key.is_empty() => self.tr("انمسح المفتاح", "The key is removed").into(),
            Ok(()) => self.tr("انحفظ المفتاح ✓", "The key is saved ✓").into(),
            Err(e) => e.to_string(),
        };
        ai::forget_picks();
    }

    /// The provider and, for a custom one, its address.
    fn server(&self) -> Server {
        let base = if self.provider() == Provider::Custom { self.config.ai_base.clone() } else { String::new() };
        (self.config.ai_provider.clone(), base)
    }

    /// Why [`ai_settings`] has nothing to give.
    pub(super) fn why_not(&self) -> &'static str {
        match missing(self.provider(), &self.config.ai_base) {
            Missing::Address => self.tr("اكتب عنوان السيرفر أول", "Type the server's address first"),
            Missing::Https => self.tr("العنوان http مو مشفّر، وما أرسل المفتاح عليه. استعمل https أو امسح المفتاح", "That http address isn't encrypted: the key isn't sent there. Use https, or remove the key"),
            Missing::Key => self.tr("اختار الذكاء الاصطناعي وحط مفتاحه", "Pick an AI and paste its key first"),
        }
    }

    /// The settings the AI would be asked with, or why it can't be.
    fn ai_ready(&mut self) -> Option<ai::Settings> {
        if self.ai.busy {
            self.ai.text = self.tr("بعدني أنتظر جواب السؤال السابق…", "Still waiting for the last question…").into();
            return None;
        }
        let s = ai_settings();
        self.ai.text = match s {
            Some(_) => self.tr("جاي أسأل…", "Asking…").into(),
            None => self.why_not().into(),
        };
        self.ai.busy = s.is_some();
        s
    }

    /// The model button: the provider's list the first time, then round it.
    fn press_model(&mut self) {
        let server = self.server();
        let list = self.ai.models_for(&server);
        if !list.is_empty() {
            self.config.ai_model = next_model(&self.config.ai_model, list);
            self.ai.model = self.config.ai_model.clone();
            self.save_config();
            return;
        }
        let Some(s) = self.ai_ready() else { return };
        self.ask(async move { Got::AiModels(server, ai::models(&s).await.map(|ids| ai::trial_order(&ids)).map_err(|e| e.to_string())) });
    }

    /// Tries the AI, or with `best`, looks for the cheapest model that answers right.
    fn ask_ai(&mut self, best: bool) {
        let Some(s) = self.ai_ready() else { return };
        let server = self.server();
        self.ask(async move {
            let said = if best { ai::analyze(&s).await.map(|t| ai::analysis_text(&t)) } else { ai::test(&s).await };
            Got::AiText(server, said.unwrap_or_else(|e| e.to_string()))
        });
    }

    pub(super) fn ai_models_arrived(&mut self, server: (String, String), models: Result<Vec<String>, String>) {
        self.ai.busy = false;
        if server != self.server() {
            self.ai.text.clear();
            return;
        }
        self.ai.text = match models {
            Ok(m) if !m.is_empty() => {
                self.ai.models = (server, m);
                self.tr("اضغط زر الموديل مرة ثانية حتى تبدّل", "Press the model button again to choose").into()
            }
            Ok(_) => self.tr("ماكو موديلات", "No models").into(),
            Err(e) => e,
        };
    }

    pub(super) fn ai_said(&mut self, server: (String, String), text: String) {
        self.ai.busy = false;
        // The search for a model changes what automatic means.
        self.ai.seen = None;
        self.ai.text = if server == self.server() { text } else { String::new() };
    }

    /// Sorts a list's new artists into kinds, in the background (RyM's own batching).
    pub(super) fn learn_kinds(&self, list: &[Track]) {
        if self.config.ai_kinds && self.provider() != Provider::Off && ai_settings().is_some() {
            self.rt.spawn(ai::learn_kinds(list.to_vec()));
        }
    }

    /// A radio just started: its coming songs may be put in order.
    pub(super) fn radio_started(&mut self) {
        self.ai.radio_now(&self.tracks);
        self.learn_kinds(&self.tracks);
    }

    /// Well into a radio's song: asks once for the songs after the next one in a better order.
    pub(super) fn order_up_next(&mut self) {
        if !self.config.ai_up_next || self.provider() == Provider::Off || !self.order_allowed() {
            return;
        }
        let at = self.audio.as_ref().filter(|a| a.is_loaded()).map_or(0.0, |a| a.position());
        let Some(now) = self.tracks.get(self.song).filter(|t| at >= 25.0 && self.ai.radio.contains(&t.video_id)) else { return };
        let Some(coming) = coming_to_order(&self.tracks, self.song, &self.ai.radio, &self.ai.ordered, ai::ORDER_BATCH) else { return };
        let now = now.clone();
        let recent: Vec<Track> = self.tracks[..self.song].iter().rev().take(5).cloned().collect();
        // Marked before asking: a failed question isn't asked again on the next tick.
        self.ai.ordered.extend(coming.iter().map(|t| t.video_id.clone()));
        let Some(s) = ai_settings() else { return };
        self.ask(async move {
            let order = ai::order(&s, &now, &recent, &coming).await;
            Got::Ordered(now.video_id, order.map_err(|e| e.to_string()))
        });
    }

    /// Nothing else is choosing or pointing at the coming songs.
    fn order_allowed(&self) -> bool {
        self.playing && !self.loading && !self.shuffle && self.queue.is_empty() && self.menu.is_none()
    }

    /// The order came: taken only if the same song still plays and the list is free to move.
    pub(super) fn ordered(&mut self, seed: String, order: Result<Vec<String>, String>) {
        let Ok(order) = order else { return };
        if self.config.ai_up_next
            && self.order_allowed()
            && self.tracks.get(self.song).is_some_and(|t| t.video_id == seed)
            // Still the radio's list: another one may have been opened since the question.
            && self.tracks.iter().skip(self.song + 2).take(ai::ORDER_BATCH).all(|t| self.ai.radio.contains(&t.video_id))
            && rymplayer::queue::reorder_coming(&mut self.tracks, Some(self.song), &order)
        {
            self.kb_row = None;
        }
    }
}

const WARNING: [f32; 4] = [1.0, 0.78, 0.35, 1.0];

/// `text` in small wrapped lines from `y`; returns where they end.
#[allow(clippy::too_many_arguments)]
pub(super) fn small_text(ui: &mut ui::Ui, fonts: &mut FontSystem, text: &str, color: [f32; 4], x: f32, mut y: f32, max_x: f32, k: f32) -> f32 {
    for line in super::extras::wrap(text, max_x - x, |s| ui.measure(fonts, s, 13.0)[0]) {
        ui.text(fonts, &line, x, y, 13.0, color, max_x - x);
        y += 20.0 * k;
    }
    y
}

#[cfg(test)]
mod tests {
    use super::*;

    fn track(id: &str) -> Track {
        Track { video_id: id.into(), title: id.into(), artist: "a".into(), album: String::new(), duration: String::new(), thumb: None, album_id: None, artist_id: None, link: None }
    }

    #[test]
    fn the_reason_names_what_is_missing() {
        assert_eq!(missing(Provider::Custom, "  "), Missing::Address);
        assert_eq!(missing(Provider::Custom, "http://192.168.1.5/v1"), Missing::Https);
        assert_eq!(missing(Provider::Custom, "https://a.com/v1"), Missing::Key);
        assert_eq!(missing(Provider::Gemini, ""), Missing::Key);
        assert_eq!(missing(Provider::Off, ""), Missing::Key);
    }

    #[test]
    fn model_button_goes_round_through_automatic() {
        let list = ["a".to_string(), "b".to_string()];
        assert_eq!(next_model("", &list), "a");
        assert_eq!(next_model("a", &list), "b");
        assert_eq!(next_model("b", &list), "");
        assert_eq!(next_model("gone", &list), "a");
        assert_eq!(next_model("x", &[]), "");
    }

    #[test]
    fn empty_key_field_keeps_the_saved_key() {
        assert_eq!(key_to_save("   "), None);
        assert_eq!(key_to_save(" sk-1 \n"), Some("sk-1"));
    }

    #[test]
    fn a_key_only_travels_encrypted_or_stays_on_this_computer() {
        for safe in ["https://api.example.com/v1", "http://localhost:1234/v1", "http://127.0.0.1:11434", "http://[::1]:8080/v1"] {
            assert!(private(safe), "{safe}");
        }
        for open in ["http://192.168.1.5:1234/v1", "http://localhost.evil.com", "http://127.0.0.1.evil.com", "http://localhost:1@evil.com", "localhost:1234", "ftp://example.com", ""] {
            assert!(!private(open), "{open}");
        }
    }

    #[test]
    fn another_server_is_noticed() {
        assert!(same_server("https://a.com/v1", "https://a.com/v2"));
        for other in ["http://a.com/v1", "https://b.com/v1", "https://a.com:8443/v1", ""] {
            assert!(!same_server("https://a.com/v1", other), "{other}");
        }
        assert!(!same_server("", ""), "an address that can't be read is no server");
    }

    #[test]
    fn a_saved_key_goes_somewhere_new_only_on_the_second_press() {
        let sure = Sure::Provider(Provider::Groq);
        assert!(ask_first(true, Provider::Groq, None));
        assert!(ask_first(true, Provider::Custom, Some(&sure)), "confirming one provider says nothing about another");
        assert!(!ask_first(true, Provider::Groq, Some(&sure)));
        assert!(!ask_first(true, Provider::Off, None));
        assert!(!ask_first(false, Provider::Groq, None));

        let (old, new) = ("https://a.com/v1", "https://b.com/v1");
        assert_eq!(address_step(true, old, new, None), Step::AskFirst);
        assert_eq!(address_step(true, old, new, Some(&Sure::Address(new.into()))), Step::Save);
        assert_eq!(address_step(true, old, new, Some(&Sure::Address(old.into()))), Step::AskFirst);
        assert_eq!(address_step(true, old, "https://a.com/v2", None), Step::Save);
        assert_eq!(address_step(true, old, "http://a.com/v1", Some(&Sure::Address("http://a.com/v1".into()))), Step::Refuse);
        assert_eq!(address_step(true, old, "", None), Step::Save);
        assert_eq!(address_step(false, old, "http://192.168.1.5/v1", None), Step::Save);
    }

    #[test]
    fn a_new_radio_is_asked_about_again() {
        let mut ai = AiUi::default();
        ai.ordered.insert("c".into());
        ai.radio_now(&[track("c"), track("d")]);
        assert!(ai.ordered.is_empty());
        assert!(ai.radio.contains("d"));
    }

    #[test]
    fn a_model_list_is_only_its_own_servers() {
        let mine = ("Custom".to_string(), "https://a.com/v1".to_string());
        let ai = AiUi { models: (mine.clone(), vec!["m".into()]), ..Default::default() };
        assert_eq!(ai.models_for(&mine), ["m"]);
        assert!(ai.models_for(&("Custom".into(), "https://b.com/v1".into())).is_empty());
        assert!(ai.models_for(&("Groq".into(), String::new())).is_empty());
    }

    #[test]
    fn only_songs_after_the_next_one_are_ordered() {
        let tracks: Vec<Track> = ["p", "now", "next", "c", "d", "e", "f"].into_iter().map(track).collect();
        let ids = |v: Option<Vec<Track>>| v.map(|v| v.into_iter().map(|t| t.video_id).collect::<Vec<_>>());
        let radio: HashSet<String> = tracks.iter().map(|t| t.video_id.clone()).collect();
        let mut ordered = HashSet::new();
        let mut other = radio.clone();
        other.remove("d");
        assert_eq!(ids(coming_to_order(&tracks, 1, &other, &ordered, 3)), None, "another list's songs are left alone");
        assert_eq!(ids(coming_to_order(&tracks, 1, &radio, &ordered, 3)), Some(vec!["c".into(), "d".into(), "e".into()]));
        assert_eq!(ids(coming_to_order(&tracks, 3, &radio, &ordered, 9)), None, "two songs left are not worth a question");
        assert_eq!(ids(coming_to_order(&tracks, 40, &radio, &ordered, 9)), None);
        ordered.extend(["c", "d", "e"].map(String::from));
        assert_eq!(ids(coming_to_order(&tracks, 1, &radio, &ordered, 9)), None);
    }
}
