//! Screen reader support (AccessKit).
use super::*;

impl App {
    /// Builds the AccessKit accessibility tree for screen readers (called only when active).
    pub(super) fn a11y_tree(&self) -> accesskit::TreeUpdate {
        let names = self.names();
        let now_song = names.get(self.song % names.len().max(1)).map_or("", String::as_str);
        let lyric = self.line.and_then(|i| self.lyrics.get(i)).map_or("", |(_, l)| l.as_str());
        let now_label = if lyric.is_empty() { now_song.to_string() } else { format!("{now_song} — {lyric}") };
        let search_focused = self.ui.as_ref().is_some_and(|u| u.focus == Some(SEARCH));
        let queue: Vec<String> = if names.is_empty() { Vec::new() } else { self.queue.iter().map(|&i| names[i % names.len()].clone()).collect() };
        let cards: Vec<String> = self.home_cards.iter().map(|c| c.2.clone()).collect();
        let settings: Vec<(String, bool)> = self.settings_spoken.iter().map(|s| (s.0.clone(), s.1)).collect();
        build_a11y_tree(self.page, self.shelf, self.playing, &self.query, &now_label, &names, search_focused, self.kb_row, &queue, &self.a11y_sliders(), &cards, &settings, self.style, self.config.arabic)
    }

    /// The Settings sliders a screen reader can set: label, value, smallest, biggest.
    pub(super) fn a11y_sliders(&self) -> Vec<(String, f64, f64, f64)> {
        let l = |ar: &str, en: &str| if self.config.arabic { ar } else { en }.to_string();
        let mut sliders = vec![
            (l("البلر", "Blur"), self.blur as f64, 0.0, 40.0),
            (l("الانكسار", "Refraction"), self.bend as f64, 0.0, 120.0),
            (l("تشتيت الألوان", "Dispersion"), self.disp as f64, 0.0, 0.5),
            (l("السرعة", "Speed"), self.speed_now() as f64, 0.5, 2.0),
            (l("الصدى", "Reverb"), self.config.reverb as f64, 0.0, 1.0),
            (l("كمية المطر", "Rain amount"), self.rain_amount as f64, 0.0, 1.0),
            (l("حد الفريمات (0 تلقائي)", "Frame limit (0 is auto)"), self.fps_limit as f64, 0.0, 500.0),
        ];
        // Last, so the numbers above keep their places.
        if cfg!(target_os = "linux") {
            sliders.push((l("الشفافية", "Transparency"), self.clear as f64, 0.0, CLEAR_MAX as f64));
        }
        sliders
    }

    pub(super) fn set_slider(&mut self, i: usize, v: f64) {
        let v = v as f32;
        match i {
            0 => self.blur = v.clamp(0.0, 40.0),
            1 => self.bend = v.clamp(0.0, 120.0),
            2 => self.disp = v.clamp(0.0, 0.5),
            3 => {
                self.set_speed_now(v.clamp(0.5, 2.0));
                self.save_config();
            }
            4 => {
                self.config.reverb = v.clamp(0.0, 1.0);
                rymplayer::fx::set(self.config.fx());
                self.save_config();
            }
            5 => self.rain_amount = v.clamp(0.0, 1.0),
            7 => self.clear = v.clamp(0.0, CLEAR_MAX),
            6 => self.fps_limit = fps_step(self.fps_limit, v),
            _ => return,
        }
        if matches!(i, 0..=2 | 5..=7) {
            self.save_theme();
        }
        self.title();
    }

    /// Handles an accessibility action requested by a screen reader.
    pub(super) fn handle_a11y_action(&mut self, req: accesskit::ActionRequest) {
        use accesskit::Action;
        let id = req.target_node;
        match req.action {
            Action::Click => {
                if id == a11y::MINIMIZE || id == a11y::MAXIMIZE {
                    if let Some(g) = &self.gpu {
                        let_animate(&g.window);
                        if id == a11y::MINIMIZE {
                            g.window.set_minimized(true);
                        } else {
                            g.window.set_maximized(!g.window.is_maximized());
                        }
                    }
                } else if id == a11y::CLOSE {
                    self.close_requested();
                } else if id == a11y::PREV {
                    self.skip(-1);
                } else if id == a11y::PLAY {
                    self.toggle();
                } else if id == a11y::NEXT {
                    self.next();
                } else if id == a11y::SEARCH {
                    if let Some(ui) = &mut self.ui {
                        ui.focus = Some(SEARCH);
                        ui.caret = self.query.len();
                        ui.anchor = self.query.len();
                    }
                } else if id.0 >= a11y::PAGE_BASE && id.0 < a11y::PAGE_BASE + Page::a11y_pages(self.style).len() as u64 {
                    let target = Page::a11y_pages(self.style)[(id.0 - a11y::PAGE_BASE) as usize];
                    if self.page != target {
                        self.set_page(target);
                    }
                } else if id.0 >= a11y::SHELF_BASE && id.0 < a11y::SHELF_BASE + Shelf::ALL.len() as u64 {
                    let s = Shelf::ALL[(id.0 - a11y::SHELF_BASE) as usize];
                    self.page = Page::Songs;
                    self.open_shelf(s);
                } else if id.0 >= a11y::SETTING_BASE {
                    if self.page == Page::Settings
                        && let Some(&(_, _, press)) = self.settings_spoken.get((id.0 - a11y::SETTING_BASE) as usize)
                    {
                        match press {
                            settings::Press::Tab(i) => self.open_settings_tab(i),
                            settings::Press::Row(act) => act(self),
                        }
                    }
                } else if id.0 >= a11y::HOME_BASE {
                    if self.page == Page::Home
                        && let Some(&(ri, ci, _)) = self.home_cards.get((id.0 - a11y::HOME_BASE) as usize)
                    {
                        self.home_click(ri, ci);
                    }
                } else if id.0 >= a11y::QUEUE_BASE {
                    let row = (id.0 - a11y::QUEUE_BASE) as usize;
                    if row < self.queue.len() {
                        self.queue.remove(row);
                        self.title();
                    }
                } else if id.0 >= a11y::STYLE_BASE && id.0 < a11y::STYLE_BASE + STYLES.len() as u64 {
                    self.set_style((id.0 - a11y::STYLE_BASE) as usize);
                } else if id.0 >= a11y::SONG_BASE && id.0 < a11y::SLIDER_BASE {
                    let row = (id.0 - a11y::SONG_BASE) as usize;
                    if row < self.list_len() {
                        self.playing = true;
                        self.skip(row as isize - self.song as isize);
                    }
                }
            }
            Action::Focus => {
                if id == a11y::SEARCH {
                    if let Some(ui) = &mut self.ui {
                        ui.focus = Some(SEARCH);
                        ui.caret = self.query.len();
                        ui.anchor = self.query.len();
                    }
                } else if id.0 >= a11y::SONG_BASE && id.0 < a11y::SLIDER_BASE {
                    let row = (id.0 - a11y::SONG_BASE) as usize;
                    if row < self.list_len() {
                        self.kb_row = Some(row);
                    }
                }
            }
            Action::Increment | Action::Decrement if id.0 >= a11y::SLIDER_BASE && id.0 < a11y::STYLE_BASE => {
                let i = (id.0 - a11y::SLIDER_BASE) as usize;
                if let Some((_, value, min, max)) = self.a11y_sliders().get(i).cloned() {
                    let step = (max - min) / 20.0;
                    self.set_slider(i, if req.action == Action::Increment { value + step } else { value - step });
                }
            }
            Action::SetValue if id.0 >= a11y::SLIDER_BASE && id.0 < a11y::STYLE_BASE => {
                if let Some(accesskit::ActionData::NumericValue(v)) = req.data {
                    self.set_slider((id.0 - a11y::SLIDER_BASE) as usize, v);
                }
            }
            Action::SetValue => {
                if id == a11y::SEARCH
                    && let Some(accesskit::ActionData::Value(val)) = req.data
                {
                    self.query = val.into();
                    if let Some(ui) = &mut self.ui {
                        ui.caret = self.query.len();
                        ui.anchor = self.query.len();
                    }
                }
            }
            _ => {}
        }
        if let Some(g) = &self.gpu {
            g.window.request_redraw();
        }
    }
}

/// Builds an AccessKit tree update from the current UI state (pure & testable).
#[allow(clippy::too_many_arguments)]
pub(super) fn build_a11y_tree(
    page: Page,
    shelf: Shelf,
    playing: bool,
    query: &str,
    now_label: &str,
    songs: &[String],
    search_focused: bool,
    kb_row: Option<usize>,
    queue: &[String],
    sliders: &[(String, f64, f64, f64)],
    home_cards: &[String],
    settings: &[(String, bool)],
    style: usize,
    ar: bool,
) -> accesskit::TreeUpdate {
    use accesskit::{Action, Node, NodeId, Role, TreeId, TreeInfo, TreeUpdate};
    let mut nodes = Vec::new();
    let mut root_children = Vec::new();

    // The title bar's buttons.
    for (id, label) in [
        (a11y::MINIMIZE, if ar { "تصغير" } else { "Minimize" }),
        (a11y::MAXIMIZE, if ar { "تكبير أو استرجاع" } else { "Maximize or restore" }),
        (a11y::CLOSE, if ar { "إغلاق" } else { "Close" }),
    ] {
        let mut n = Node::new(Role::Button);
        n.set_label(label);
        n.add_action(Action::Click);
        nodes.push((id, n));
        root_children.push(id);
    }

    // Page tabs.
    for (i, p) in Page::a11y_pages(style).iter().enumerate() {
        let id = NodeId(a11y::PAGE_BASE + i as u64);
        let mut n = Node::new(Role::Tab);
        // The name drawn on the tab, so "click Lyrics" finds it.
        n.set_label(if style == 0 { pill::tab(*p, ar).1 } else { p.label(ar) });
        n.set_selected(page == *p);
        n.add_action(Action::Click);
        nodes.push((id, n));
        root_children.push(id);
    }

    // Library shelves.
    for (i, s) in Shelf::ALL.iter().enumerate() {
        let id = NodeId(a11y::SHELF_BASE + i as u64);
        let mut n = Node::new(Role::Button);
        n.set_label(s.label(ar));
        n.set_selected(page == Page::Songs && shelf == *s);
        n.add_action(Action::Click);
        nodes.push((id, n));
        root_children.push(id);
    }

    // Search box.
    let mut search = Node::new(Role::TextInput);
    search.set_label(if ar { "ابحث بيوتيوب ميوزك" } else { "Search YouTube Music" });
    search.set_value(query);
    search.add_action(Action::Focus);
    search.add_action(Action::Click);
    search.add_action(Action::SetValue);
    nodes.push((a11y::SEARCH, search));
    root_children.push(a11y::SEARCH);

    // Playback controls + now playing status.
    let mut now = Node::new(Role::Label);
    now.set_label(now_label);
    nodes.push((a11y::NOW, now));
    root_children.push(a11y::NOW);

    for (id, label) in [
        (a11y::PREV, if ar { "السابق" } else { "Previous" }),
        (a11y::PLAY, match (playing, ar) { (true, true) => "إيقاف مؤقت", (false, true) => "تشغيل", (true, false) => "Pause", (false, false) => "Play" }),
        (a11y::NEXT, if ar { "التالي" } else { "Next" }),
    ] {
        let mut btn = Node::new(Role::Button);
        btn.set_label(label);
        btn.add_action(Action::Click);
        nodes.push((id, btn));
        root_children.push(id);
    }

    // Song rows (capped at 100 to keep updates fast).
    if page == Page::Songs {
        for (i, name) in songs.iter().take(100).enumerate() {
            let id = NodeId(a11y::SONG_BASE + i as u64);
            let mut item = Node::new(Role::ListItem);
            item.set_label(name.as_str());
            item.add_action(Action::Click);
            item.add_action(Action::Focus);
            nodes.push((id, item));
            root_children.push(id);
        }
    }

    // The Home page: its cards, in the order they're drawn (a click plays or opens one).
    if page == Page::Home {
        for (i, name) in home_cards.iter().enumerate() {
            let id = NodeId(a11y::HOME_BASE + i as u64);
            let mut card = Node::new(Role::Button);
            card.set_label(name.as_str());
            card.add_action(Action::Click);
            nodes.push((id, card));
            root_children.push(id);
        }
    }

    // The Queue page: its rows (a click takes one out).
    if page == Page::Queue {
        for (j, name) in queue.iter().take(100).enumerate() {
            let id = NodeId(a11y::QUEUE_BASE + j as u64);
            let mut item = Node::new(Role::ListItem);
            item.set_label(name.as_str());
            item.set_description(if ar { "اضغط حتى تشيلها من الانتظار" } else { "Click to remove from queue" });
            item.add_action(Action::Click);
            nodes.push((id, item));
            root_children.push(id);
        }
    }

    // The Settings page: its tabs and rows, the styles and the sliders.
    if page == Page::Settings {
        for (i, (label, on)) in settings.iter().enumerate() {
            let id = NodeId(a11y::SETTING_BASE + i as u64);
            let mut btn = Node::new(Role::Button);
            btn.set_label(label.as_str());
            btn.set_selected(*on);
            btn.add_action(Action::Click);
            nodes.push((id, btn));
            root_children.push(id);
        }
        for (i, name) in STYLES.iter().enumerate() {
            let id = NodeId(a11y::STYLE_BASE + i as u64);
            let mut btn = Node::new(Role::Button);
            btn.set_label(*name);
            btn.set_selected(style == i);
            btn.add_action(Action::Click);
            nodes.push((id, btn));
            root_children.push(id);
        }
        for (i, (label, value, min, max)) in sliders.iter().enumerate() {
            let id = NodeId(a11y::SLIDER_BASE + i as u64);
            let mut s = Node::new(Role::Slider);
            s.set_label(label.as_str());
            s.set_numeric_value(*value);
            s.set_min_numeric_value(*min);
            s.set_max_numeric_value(*max);
            s.set_numeric_value_step((max - min) / 20.0);
            s.add_action(Action::SetValue);
            s.add_action(Action::Increment);
            s.add_action(Action::Decrement);
            nodes.push((id, s));
            root_children.push(id);
        }
    }

    let mut root = Node::new(Role::Window);
    root.set_label("RyM Engine");
    root.set_children(root_children);
    nodes.push((a11y::ROOT, root));

    let focus = if search_focused {
        a11y::SEARCH
    } else if page == Page::Songs
        && let Some(row) = kb_row
        && row < songs.len().min(100)
    {
        NodeId(a11y::SONG_BASE + row as u64)
    } else {
        a11y::ROOT
    };

    TreeUpdate {
        nodes,
        tree: Some(TreeInfo::new(a11y::ROOT)),
        tree_id: TreeId::ROOT,
        focus,
    }
}
