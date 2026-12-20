//! Full Ponder tutorial: the embedded 56-target catalog (basics, playback, browsing,
//! appearance, desktop) presented as an interactive lesson browser with scenes, caption
//! keyframes, action jumps, seen tracking and the onboarding checkpoint.

use std::sync::OnceLock;

use serde_json::Value;
use rune::{Color, El, TextStyle, col, el, row, text, Tx};

use crate::state::{AppState, NavSurface};
use crate::settings_ui::SettingsSection;

pub const PONDER_ONBOARDING_VERSION: &str = "1";
pub const PONDER_CATEGORIES: [(&str, &str); 5] = [
    ("basics", "ponder.categories.basics"),
    ("playback", "ponder.categories.playback"),
    ("browsing", "ponder.categories.browsing"),
    ("appearance", "ponder.categories.appearance"),
    ("desktop", "ponder.categories.desktop"),
];

pub struct PonderTourState {
    pub open: bool,
    pub target_index: usize,
    pub scene_index: usize,
    pub step_index: usize,
    pub query: rune::TextEdit,
}

impl Default for PonderTourState {
    fn default() -> Self {
        Self { open: false, target_index: 0, scene_index: 0, step_index: 0, query: rune::TextEdit::default() }
    }
}

/// Parsed once per process: the catalog JSON is ~1 MB; the tour reads it many times per frame.
pub fn catalog_targets() -> &'static [Value] {
    static CATALOG: OnceLock<Vec<Value>> = OnceLock::new();
    CATALOG.get_or_init(|| {
        folia_ui_rune::ponder_target_definitions()
    })
}

fn text_of(value: &Value, pointer: &str) -> String {
    value.pointer(pointer).and_then(Value::as_str).unwrap_or_default().to_owned()
}

/// One display-ready scene of the selected target, for tests as well as the overlay.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PonderSceneView {
    pub target_index: usize,
    pub target_id: String,
    pub title_key: String,
    pub summary_key: String,
    pub category: String,
    pub scene_index: usize,
    pub scene_count: usize,
    pub scene_title_key: String,
    pub step_index: usize,
    pub caption_count: usize,
    pub caption_key: String,
    pub caption_text: String,
    pub action_label_key: Option<String>,
    pub action_anchor: Option<String>,
    pub seen: bool,
}

pub fn filter_targets(query: &str) -> Vec<usize> {
    let tokens: Vec<String> = query.split_whitespace().map(|token| token.to_lowercase()).collect();
    let mut out = Vec::new();
    for (index, entry) in catalog_targets().iter().enumerate() {
        let def = entry.get("definition").unwrap_or(entry);
        let haystack = format!(
            "{} {} {} {} {}",
            text_of(def, "/id"),
            text_of(def, "/titleKey"),
            text_of(def, "/summaryKey"),
            text_of(def, "/category"),
            def.get("scenes").and_then(Value::as_array).map(|scenes| {
                scenes
                    .iter()
                    .map(|scene| text_of(scene, "/titleKey"))
                    .collect::<Vec<_>>()
                    .join(" ")
            }).unwrap_or_default()
        )
        .to_lowercase();
        if tokens.iter().all(|token| haystack.contains(token)) {
            out.push(index);
        }
    }
    out
}

fn target_for_current_page(state: &AppState) -> &'static str {
    if state.settings_open.is_some() {
        return "settings-page";
    }
    if state.sign_in.open {
        return "sign-in";
    }
    match state.nav {
        NavSurface::Player => "player-page",
        NavSurface::Lattice => "lattice-page",
        NavSurface::Collection => match folia_ui_rune::bravais::LibrarySuiteId::from_str_opt(&state.settings.home.library_suite)
            .unwrap_or(folia_ui_rune::bravais::LibrarySuiteId::Bravais)
        {
            folia_ui_rune::bravais::LibrarySuiteId::Bravais => "bravais-wall",
            folia_ui_rune::bravais::LibrarySuiteId::Grid | folia_ui_rune::bravais::LibrarySuiteId::Tui => "grid-page",
        },
    }
}

fn target_index_by_id(id: &str) -> Option<usize> {
    catalog_targets().iter().position(|entry| text_of(entry.get("definition").unwrap_or(entry), "/id") == id)
}

fn category_label_key(category: &str) -> &'static str {
    PONDER_CATEGORIES.iter().find_map(|(id, key)| (*id == category).then_some(*key)).unwrap_or("ponder.categories.basics")
}

fn section_for_subview(subview: &str) -> Option<SettingsSection> {
    Some(match subview {
        "appearance" => SettingsSection::Appearance,
        "ai" => SettingsSection::Ai,
        "player" => SettingsSection::Player,
        "home" => SettingsSection::Home,
        "lyrics" => SettingsSection::Lyrics,
        "localLibrary" => SettingsSection::LocalLibrary,
        "playback" => SettingsSection::Playback,
        "integration" => SettingsSection::Integration,
        "general" => SettingsSection::General,
        "interaction" => SettingsSection::Shortcuts,
        "storage" => SettingsSection::Storage,
        "desktop" => SettingsSection::Desktop,
        "remote" => SettingsSection::Remote,
        "graphics" => SettingsSection::Graphics,
        "sources" => SettingsSection::Sources,
        "mods" => SettingsSection::Mods,
        _ => return None,
    })
}

fn scene_of(entry: &Value, scene_index: usize) -> Option<&Value> {
    let def = entry.get("definition").unwrap_or(entry);
    let scenes = def.get("scenes")?.as_array()?;
    scenes.get(scene_index)
}

fn caption_steps(entry: &Value, scene_index: usize) -> Vec<(String, String)> {
    let Some(scene) = scene_of(entry, scene_index) else { return Vec::new() };
    let mut out = Vec::new();
    if let Some(steps) = scene.get("steps").and_then(Value::as_array) {
        for step in steps {
            if step.get("kind").and_then(Value::as_str) == Some("caption") {
                let key = text_of(step, "/textKey");
                if !key.is_empty() {
                    out.push((key, String::new()));
                }
            }
        }
    }
    out
}

impl AppState {
    /// Open the full interactive Ponder guide (command `ponder-current-page` / Ctrl+G flow).
    pub fn open_ponder_tour(&mut self) -> bool {
        let targets = catalog_targets();
        if targets.is_empty() {
            return false;
        }
        let target_id = target_for_current_page(self).to_owned();
        let index = target_index_by_id(&target_id).unwrap_or(0);
        self.ponder_tour.open = true;
        self.ponder_tour.target_index = index;
        self.ponder_tour.scene_index = 0;
        self.ponder_tour.step_index = 0;
        self.ponder_tour.query = rune::TextEdit::default();
        self.mark_ponder_target_seen(index);
        if self.settings.ponder.last_seen_onboarding_version.as_deref() != Some(PONDER_ONBOARDING_VERSION) {
            self.settings.ponder.last_seen_onboarding_version = Some(PONDER_ONBOARDING_VERSION.to_owned());
            self.settings.save_ponder();
        }
        true
    }

    pub fn close_ponder_tour(&mut self) {
        self.ponder_tour.open = false;
    }

    fn mark_ponder_target_seen(&mut self, index: usize) {
        let Some(entry) = catalog_targets().get(index) else { return };
        let def = entry.get("definition").unwrap_or(entry);
        let id = text_of(def, "/id");
        if id.is_empty() {
            return;
        }
        let seen = &mut self.settings.ponder.seen;
        if !seen.iter().any(|item| item == &id) {
            seen.push(id);
            if seen.len() > 64 {
                let overflow = seen.len() - 64;
                seen.drain(0..overflow);
            }
            self.settings.save_ponder();
        }
    }

    pub fn ponder_tour_select_target(&mut self, target_index: usize) {
        if target_index >= catalog_targets().len() {
            return;
        }
        self.ponder_tour.target_index = target_index;
        self.ponder_tour.scene_index = 0;
        self.ponder_tour.step_index = 0;
        self.mark_ponder_target_seen(target_index);
    }

    pub fn ponder_tour_scene_count(&self) -> usize {
        catalog_targets()
            .get(self.ponder_tour.target_index)
            .and_then(|entry| entry.get("definition").unwrap_or(entry).get("scenes"))
            .and_then(Value::as_array)
            .map_or(0, Vec::len)
    }

    pub fn ponder_tour_next_scene(&mut self) {
        let count = self.ponder_tour_scene_count();
        if count == 0 {
            return;
        }
        if self.ponder_tour.scene_index + 1 < count {
            self.ponder_tour.scene_index += 1;
            self.ponder_tour.step_index = 0;
        }
    }

    pub fn ponder_tour_prev_scene(&mut self) {
        if self.ponder_tour.scene_index > 0 {
            self.ponder_tour.scene_index -= 1;
            self.ponder_tour.step_index = 0;
        }
    }

    pub fn ponder_tour_next_step(&mut self) {
        let captions = caption_steps(
            catalog_targets().get(self.ponder_tour.target_index).unwrap_or(&Value::Null),
            self.ponder_tour.scene_index,
        );
        if self.ponder_tour.step_index + 1 < captions.len() {
            self.ponder_tour.step_index += 1;
        } else {
            self.ponder_tour_next_scene();
        }
    }

    pub fn ponder_tour_prev_step(&mut self) {
        if self.ponder_tour.step_index > 0 {
            self.ponder_tour.step_index -= 1;
        }
    }

    /// The current lesson scene with resolved i18n caption text.
    pub fn ponder_tour_view(&self) -> Option<PonderSceneView> {
        let entry = catalog_targets().get(self.ponder_tour.target_index)?;
        let def = entry.get("definition").unwrap_or(entry);
        let target_id = text_of(def, "/id");
        let scene_count = def.get("scenes").and_then(Value::as_array).map_or(0, Vec::len);
        if scene_count == 0 {
            return None;
        }
        let scene_index = self.ponder_tour.scene_index.min(scene_count - 1);
        let scene = scene_of(entry, scene_index)?;
        let captions = caption_steps(entry, scene_index);
        let caption_count = captions.len();
        let step_index = self.ponder_tour.step_index.min(caption_count.saturating_sub(1));
        let caption_key = captions.get(step_index).map(|(key, _)| key.clone()).unwrap_or_default();
        let mut caption_text = self.i18n.lookup(&caption_key).unwrap_or(&caption_key).to_owned();
        caption_text = caption_text.replace("{{mod}}", "Ctrl");
        let action = scene.get("action");
        let action_label_key = action.and_then(|action| action.get("labelKey")).and_then(Value::as_str).map(str::to_owned);
        let action_anchor = action.and_then(|action| action.get("anchorId")).and_then(Value::as_str).map(str::to_owned);
        let seen = self.settings.ponder.seen.iter().any(|item| item == &target_id);
        Some(PonderSceneView {
            target_index: self.ponder_tour.target_index,
            target_id,
            title_key: text_of(def, "/titleKey"),
            summary_key: text_of(def, "/summaryKey"),
            category: text_of(def, "/category"),
            scene_index,
            scene_count,
            scene_title_key: text_of(scene, "/titleKey"),
            step_index,
            caption_count,
            caption_key,
            caption_text,
            action_label_key,
            action_anchor,
            seen,
        })
    }

    /// Run the current scene's action (upstream Ponder action buttons: open the matching
    /// settings group). Returns false when the scene has no actionable target.
    pub fn ponder_tour_run_action(&mut self) -> bool {
        let Some(view) = self.ponder_tour_view() else { return false };
        let Some(anchor) = view.action_anchor else { return false };
        let section = folia_store::settings_anchor_subview(&anchor)
            .and_then(section_for_subview)
            .unwrap_or(SettingsSection::General);
        self.ponder_tour.open = false;
        self.open_settings(section);
        true
    }

    pub fn ponder_tour_filtered(&self) -> Vec<usize> {
        filter_targets(&self.ponder_tour.query.text)
    }
}

fn label(s: &AppState, key: &str) -> String {
    let value = s.i18n.lookup(key).unwrap_or(key).to_owned();
    value.replace("{{mod}}", "Ctrl")
}

pub fn ponder_tour_overlay(s: &AppState) -> Option<El> {
    if !s.ponder_tour.open {
        return None;
    }
    let view = s.ponder_tour_view()?;
    let ink = Color { r: 0.96, g: 0.96, b: 0.98, a: 1.0 };
    let soft = Color { r: 0.68, g: 0.68, b: 0.75, a: 1.0 };
    let accent = Color { r: 0.64, g: 0.56, b: 1.0, a: 1.0 };
    let navigation_title = label(s, "ponder.navigation.title");
    let search_label = label(s, "ponder.navigation.search");
    let empty_label = label(s, "ponder.navigation.empty");
    let seen_label = label(s, "ponder.navigation.seen");
    let unseen_label = label(s, "ponder.navigation.unseen");

    let search = rune::text_input(&s.ponder_tour.query, TextStyle::new(12.0, 400.0))
        .key("ponder_tour_search_input")
        .single_line()
        .w_full()
        .h(28.0)
        .padding(6.0)
        .color(ink)
        .on_edit(|st: &mut AppState| &mut st.ponder_tour.query);

    let filtered = s.ponder_tour_filtered();
    let mut target_list = col().key("ponder_tour_targets").w(240.0).gap(3.0);
    if filtered.is_empty() {
        target_list = target_list.child(text(empty_label).font(TextStyle::new(11.5, 400.0)).color(soft));
    }
    let mut last_category = String::new();
    for index in filtered {
        let Some(entry) = catalog_targets().get(index) else { continue };
        let def = entry.get("definition").unwrap_or(entry);
        let category = text_of(def, "/category");
        if category != last_category {
            last_category = category.clone();
            target_list = target_list.child(
                text(label(s, category_label_key(&category)))
                    .font(TextStyle::new(10.5, 600.0))
                    .color(Color { r: 0.62, g: 0.62, b: 0.7, a: 0.8 })
                    .padding(3.0),
            );
        }
        let id = text_of(def, "/id");
        let title = label(s, &text_of(def, "/titleKey"));
        let seen = s.settings.ponder.seen.iter().any(|item| item == &id);
        let active = index == view.target_index;
        target_list = target_list.child(
            el().key(format!("ponder_target_{id}"))
                .w_full()
                .padding(6.0)
                .radius(7.0)
                .gap(2.0)
                .fill(if active { Color { r: 0.486, g: 0.361, b: 1.0, a: 0.26 } } else { Color { r: 1.0, g: 1.0, b: 1.0, a: 0.04 } })
                .child(text(title).font(TextStyle::new(12.0, if active { 600.0 } else { 400.0 })).color(ink))
                .child(text(if seen { seen_label.clone() } else { unseen_label.clone() }).font(TextStyle::new(10.0, 400.0)).color(soft))
                .on_press(move |st: &mut AppState, _tx: &mut Tx| st.ponder_tour_select_target(index)),
        );
    }

    let title = label(s, &view.title_key);
    let summary = label(s, &view.summary_key);
    let scene_title = label(s, &view.scene_title_key);
    let counter = label(s, "ponder.sceneCounter")
        .replace("{{current}}", &(view.scene_index + 1).to_string())
        .replace("{{total}}", &view.scene_count.to_string());
    let step_counter = format!("{}/{}", view.caption_count.min(view.step_index + 1), view.caption_count);
    let mut detail = col().key("ponder_tour_detail").grow(1.0).min_w(0.0).gap(8.0).padding(12.0)
        .child(text(title).font(TextStyle::new(20.0, 700.0)).color(ink))
        .child(text(summary).font(TextStyle::new(12.5, 400.0)).color(soft))
        .child(
            row().key("ponder_tour_scene_header").w_full().items_center().gap(8.0)
                .child(text(scene_title).font(TextStyle::new(14.0, 600.0)).color(ink))
                .child(el().grow(1.0))
                .child(text(counter).font(TextStyle::new(11.5, 500.0)).color(accent)),
        )
        .child(
            el().key("ponder_tour_caption_card")
                .w_full()
                .min_h(120.0)
                .padding(16.0)
                .radius(10.0)
                .fill(Color { r: 1.0, g: 1.0, b: 1.0, a: 0.05 })
                .child(
                    col().gap(6.0)
                        .child(text(view.caption_text.clone()).font(TextStyle::new(13.0, 400.0)).color(ink))
                        .child(text(step_counter).font(TextStyle::new(10.5, 400.0)).color(soft)),
                ),
        );
    if let Some(action_label) = view.action_label_key.clone() {
        let action_text = label(s, &action_label);
        detail = detail.child(
            el().key("ponder_tour_action")
                .h(30.0)
                .px(12.0)
                .center()
                .radius(8.0)
                .fill(Color { r: 0.486, g: 0.361, b: 1.0, a: 0.9 })
                .child(text(action_text).font(TextStyle::new(11.5, 600.0)).color(Color { r: 1.0, g: 1.0, b: 1.0, a: 1.0 }))
                .on_press(|st: &mut AppState, _tx: &mut Tx| { st.ponder_tour_run_action(); }),
        );
    }
    detail = detail.child(
        row().key("ponder_tour_controls").w_full().gap(8.0).padding(4.0)
            .child(
                el().key("ponder_tour_prev_scene").h(30.0).px(10.0).center().radius(8.0)
                    .fill(Color { r: 1.0, g: 1.0, b: 1.0, a: 0.08 })
                    .child(text(label(s, "ponder.prevKeyframe")).font(TextStyle::new(11.5, 500.0)).color(ink))
                    .on_press(|st: &mut AppState, _tx: &mut Tx| st.ponder_tour_prev_scene()),
            )
            .child(
                el().key("ponder_tour_prev_step").h(30.0).px(10.0).center().radius(8.0)
                    .fill(Color { r: 1.0, g: 1.0, b: 1.0, a: 0.08 })
                    .child(text("‹").font(TextStyle::new(14.0, 500.0)).color(ink))
                    .on_press(|st: &mut AppState, _tx: &mut Tx| st.ponder_tour_prev_step()),
            )
            .child(
                el().key("ponder_tour_next_step").h(30.0).px(10.0).center().radius(8.0)
                    .fill(Color { r: 1.0, g: 1.0, b: 1.0, a: 0.08 })
                    .child(text("›").font(TextStyle::new(14.0, 500.0)).color(ink))
                    .on_press(|st: &mut AppState, _tx: &mut Tx| st.ponder_tour_next_step()),
            )
            .child(
                el().key("ponder_tour_next_scene").h(30.0).px(10.0).center().radius(8.0)
                    .fill(Color { r: 0.486, g: 0.361, b: 1.0, a: 0.8 })
                    .child(text(label(s, "ponder.nextKeyframe")).font(TextStyle::new(11.5, 500.0)).color(Color { r: 1.0, g: 1.0, b: 1.0, a: 1.0 }))
                    .on_press(|st: &mut AppState, _tx: &mut Tx| st.ponder_tour_next_scene()),
            ),
    );

    let header = row().key("ponder_tour_header").w_full().items_center().gap(8.0)
        .child(text(navigation_title).font(TextStyle::new(15.0, 600.0)).color(ink))
        .child(el().grow(1.0))
        .child(
            el().key("ponder_tour_close").size(26.0, 26.0).radius(13.0).center()
                .fill(Color { r: 1.0, g: 1.0, b: 1.0, a: 0.08 })
                .child(text("×").font(TextStyle::new(14.0, 600.0)).color(ink))
                .on_press(|st: &mut AppState, _tx: &mut Tx| st.close_ponder_tour()),
        );
    let panel = col().key("ponder_tour_panel")
        .w(920.0)
        .h(600.0)
        .padding(14.0)
        .radius(14.0)
        .gap(8.0)
        .fill(Color { r: 0.06, g: 0.06, b: 0.085, a: 0.98 })
        .border(1.0, Color { r: 1.0, g: 1.0, b: 1.0, a: 0.09 })
        .child(header)
        .child(
            row().grow(1.0).gap(10.0)
                .child(
                    col().w(250.0).gap(6.0)
                        .child(text(search_label).font(TextStyle::new(10.5, 500.0)).color(soft))
                        .child(search)
                        .child(target_list.scroll(rune::ScrollSpec::default()).grow(1.0)),
                )
                .child(detail),
        );
    Some(
        el().key("ponder_tour_overlay")
            .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
            .fill(Color { r: 0.0, g: 0.0, b: 0.0, a: 0.55 })
            .center()
            .child(panel),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn catalog_contains_all_five_categories_and_search_filters() {
        let targets = catalog_targets();
        assert!(targets.len() >= 50);
        let all = filter_targets("");
        assert_eq!(all.len(), targets.len());
        let filtered = filter_targets("wallpaper");
        assert!(!filtered.is_empty());
        assert!(filtered.iter().all(|index| {
            let hay = serde_json::to_string(&targets[*index]).unwrap_or_default().to_lowercase();
            hay.contains("wallpaper")
        }));
        for (category, _) in PONDER_CATEGORIES {
            assert!(targets.iter().any(|entry| text_of(entry.get("definition").unwrap_or(entry), "/category") == category));
        }
    }
}
