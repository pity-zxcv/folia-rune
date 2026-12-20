//! Generic in-window choice picker for the command-palette picker surfaces
//! (`background-picker`, `visualizer-picker`, wall look/windows, motion, subtitles,
//! grid cards, video layer, recommendations, segmentation, SMTC cover size).

use rune::{Color, El, TextStyle, col, el, row, text, Tx};

use crate::state::AppState;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PickerAction {
    Background,
    Visualizer,
    WallLook,
    WallWindows,
    GridCards,
    ReduceMotion,
    Subtitles,
    VideoLayer,
    Recommendation,
    StationMode,
    LyricSegmentation,
    SmtcCoverSize,
    LatticePosterTint,
    SeamDirection,
    SeamStyle,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PickerChoice {
    pub id: String,
    pub label: String,
    pub detail: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ChoicePickerState {
    pub title: String,
    pub subtitle: String,
    pub action: PickerAction,
    pub choices: Vec<PickerChoice>,
    pub selected: Option<String>,
}

#[derive(Default)]
pub struct ChoicePickerSlot {
    pub open: Option<ChoicePickerState>,
}

fn choice(id: &str, label: &str, detail: &str) -> PickerChoice {
    PickerChoice { id: id.to_owned(), label: label.to_owned(), detail: detail.to_owned() }
}

impl AppState {
    pub fn close_choice_picker(&mut self) {
        self.choice_picker.open = None;
    }

    pub fn open_choice_picker(&mut self, state: ChoicePickerState) {
        self.choice_picker.open = Some(state);
    }

    pub fn choice_picker_select(&mut self, id: &str) -> bool {
        let Some(picker) = self.choice_picker.open.clone() else { return false };
        match picker.action {
            PickerAction::Background => self.set_background_mode(id),
            PickerAction::Visualizer => self.set_visualizer_style(id),
            PickerAction::WallLook => {
                let look = match id {
                    "partial" => folia_store::WallLook::Partial,
                    "clear" => folia_store::WallLook::Clear,
                    _ => folia_store::WallLook::Solid,
                };
                self.settings.appearance.wall.look = look;
                self.settings.save_appearance();
                self.apply_settings_to_config();
            }
            PickerAction::WallWindows => {
                if let Ok(value) = id.parse::<u8>() {
                    self.settings.appearance.wall.windows_per_block = value.clamp(1, 6);
                    self.settings.save_appearance();
                    self.apply_settings_to_config();
                }
            }
            PickerAction::GridCards => {
                self.settings.home.grid3d_card_style = if id == "image" { folia_store::GridCardStyle::Image } else { folia_store::GridCardStyle::Card };
                self.settings.save_home();
            }
            PickerAction::ReduceMotion => {
                let motion = &mut self.settings.graphics.motion;
                match id {
                    "follow_system" => motion.follow_system = !motion.follow_system,
                    "lattice" => motion.lattice = !motion.lattice,
                    "transition" => motion.transition_overlay = !motion.transition_overlay,
                    "collection" => motion.collection_morph = !motion.collection_morph,
                    "monet" => motion.monet_background = !motion.monet_background,
                    "ui" => motion.ui_micro_motion = !motion.ui_micro_motion,
                    "scroll" => motion.settings_scroll = !motion.settings_scroll,
                    "reduce_all" => {
                        let next = !motion.lattice;
                        motion.lattice = next;
                        motion.transition_overlay = next;
                        motion.collection_morph = next;
                        motion.monet_background = next;
                        motion.ui_micro_motion = next;
                        motion.settings_scroll = next;
                    }
                    _ => {}
                }
                self.settings.save_graphics();
                self.apply_settings_to_config();
            }
            PickerAction::Subtitles => match id {
                "layout_current_next" => {
                    if let Some(layout) = folia_store::SubtitleLayout::parse("current+next") { self.set_subtitle_layout(layout); }
                }
                "layout_current_only" => {
                    if let Some(layout) = folia_store::SubtitleLayout::parse("current|only") { self.set_subtitle_layout(layout); }
                }
                "layout_translation_only" => {
                    if let Some(layout) = folia_store::SubtitleLayout::parse("translation") { self.set_subtitle_layout(layout); }
                }
                "background" => self.set_subtitle_background(!self.settings.appearance.subtitle.background),
                "translation" => self.set_subtitle_hide_translation(!self.settings.appearance.subtitle.hide_translation),
                "upcoming_blur" => self.set_subtitle_upcoming_blur(!self.settings.appearance.subtitle.upcoming_blur),
                "harmony" => self.set_subtitle_show_harmony(!self.settings.appearance.subtitle.show_harmony),
                _ => {}
            },
            PickerAction::VideoLayer => {
                match id {
                    "off" => self.settings.appearance.set_background_mode(None),
                    "video" => self.settings.appearance.set_background_mode(Some("video")),
                    _ => {}
                }
                self.settings.save_appearance();
                self.apply_settings_to_config();
            }
            PickerAction::Recommendation => {
                if let Some(provider) = self.online.as_ref().map(|host| host.omni().active_provider_id()).filter(|id| !id.is_empty()) {
                    self.apply_personal_fm_selection(&provider, id, None);
                }
            }
            PickerAction::StationMode => {
                if let Some(provider) = self.online.as_ref().map(|host| host.omni().active_provider_id()).filter(|id| !id.is_empty()) {
                    self.apply_personal_fm_selection(&provider, id, None);
                }
            }
            PickerAction::LyricSegmentation => {
                match id {
                    "auto_ai" => {
                        self.set_auto_ai_segmentation(true);
                        self.set_keep_provider_word_timing(false);
                    }
                    "provider_timing" => {
                        self.set_auto_ai_segmentation(false);
                        self.set_keep_provider_word_timing(true);
                    }
                    "both" => {
                        self.set_auto_ai_segmentation(true);
                        self.set_keep_provider_word_timing(true);
                    }
                    _ => {
                        self.set_auto_ai_segmentation(false);
                        self.set_keep_provider_word_timing(false);
                    }
                }
                self.settings.save_lyrics();
            }
            PickerAction::SmtcCoverSize => {
                self.settings.desktop.native_smtc_cover_size = id.to_owned();
                self.settings.save_desktop();
            }
            PickerAction::LatticePosterTint => {
                match id {
                    "on" => {
                        self.settings.appearance.wall.tint = true;
                        self.settings.appearance.wall.custom_tint = false;
                    }
                    "custom" => {
                        self.settings.appearance.wall.tint = true;
                        self.settings.appearance.wall.custom_tint = true;
                    }
                    _ => self.settings.appearance.wall.tint = false,
                }
                self.settings.save_appearance();
                self.apply_settings_to_config();
            }
            PickerAction::SeamDirection => {
                let mode = match id {
                    "auto" => Some(folia_store::LibraryWallSeamDirection::Auto),
                    "auto-reverse" => Some(folia_store::LibraryWallSeamDirection::AutoReverse),
                    "vertical" => Some(folia_store::LibraryWallSeamDirection::Vertical),
                    "horizontal" => Some(folia_store::LibraryWallSeamDirection::Horizontal),
                    _ => None,
                };
                if let Some(mode) = mode {
                    self.settings.appearance.wall.seam_direction = mode;
                    self.settings.save_appearance();
                }
            }
            PickerAction::SeamStyle => {
                self.settings.appearance.wall.seam_style = id.to_owned();
                self.settings.save_appearance();
            }
        }
        self.close_choice_picker();
        true
    }

    pub fn open_background_picker(&mut self) {
        let current = self.settings.appearance.stored_background_mode().unwrap_or("common").to_owned();
        self.open_choice_picker(ChoicePickerState {
            title: "Pick a background".to_owned(),
            subtitle: "Browse background layouts and click one to switch".to_owned(),
            action: PickerAction::Background,
            selected: Some(current),
            choices: [
                ("common", "Common", "Standard visualizer background"),
                ("latent", "Latent", "Latent-space image background"),
                ("nomand", "Nomand", "Nomand procedural background"),
                ("sora", "Sora", "Sora generated background"),
                ("url", "URL", "Custom image URL background"),
            ]
            .into_iter()
            .map(|(id, label, detail)| choice(id, label, detail))
            .collect(),
        });
    }

    pub fn open_visualizer_picker(&mut self) {
        let current = self.settings.appearance.visualizer.clone();
        let styles: [(&str, &str); 19] = [
            ("cadenza", "Cadenza"), ("cappella", "Cappella"), ("claddagh", "Claddagh"), ("classic", "Classic"),
            ("diorama", "Diorama"), ("fume", "Fume"), ("hanabi", "Hanabi"), ("lumiere", "Lumiere"),
            ("machi", "Machi"), ("monet", "Monet"), ("nebbia", "Nebbia"), ("partita", "Partita"),
            ("pendolo", "Pendolo"), ("sonnet", "Sonnet"), ("still", "Still"), ("tempera", "Tempera"),
            ("tilt", "Tilt"), ("metaphor", "Metaphor"), ("tune", "Tune"),
        ];
        self.open_choice_picker(ChoicePickerState {
            title: "Pick a visualizer".to_owned(),
            subtitle: "Browse lyric animation modes and click one to switch".to_owned(),
            action: PickerAction::Visualizer,
            selected: Some(current),
            choices: styles.into_iter().map(|(id, label)| choice(id, label, "Lyric animation style")).collect(),
        });
    }

    pub fn open_wall_look_picker(&mut self) {
        let current = match self.settings.appearance.wall.look {
            folia_store::WallLook::Solid => "solid",
            folia_store::WallLook::Partial => "partial",
            folia_store::WallLook::Clear => "clear",
        };
        self.open_choice_picker(ChoicePickerState {
            title: "Pick wall transparency".to_owned(),
            subtitle: "Choose how much of the visualizer shows through the library wall".to_owned(),
            action: PickerAction::WallLook,
            selected: Some(current.to_owned()),
            choices: vec![
                choice("solid", "Solid", "Opaque tiles hide the visualizer"),
                choice("partial", "Partial", "A configured number of windows per block"),
                choice("clear", "Clear", "All tiles show the visualizer through"),
            ],
        });
    }

    pub fn open_wall_windows_picker(&mut self) {
        let current = self.settings.appearance.wall.windows_per_block.clamp(1, 6).to_string();
        self.open_choice_picker(ChoicePickerState {
            title: "Pick windows per block".to_owned(),
            subtitle: "Choose how many tiles in each wall block are windows".to_owned(),
            action: PickerAction::WallWindows,
            selected: Some(current),
            choices: (1..=6).map(|count| choice(&count.to_string(), &format!("{count} windows per block"), "Partial transparency windows")).collect(),
        });
    }

    pub fn open_grid_cards_picker(&mut self) {
        let current = match self.settings.home.grid3d_card_style { folia_store::GridCardStyle::Image => "image", folia_store::GridCardStyle::Card => "card" };
        self.open_choice_picker(ChoicePickerState {
            title: "Grid card look".to_owned(),
            subtitle: "Adjust full-bleed covers and how far grid cards shrink and fade with distance".to_owned(),
            action: PickerAction::GridCards,
            selected: Some(current.to_owned()),
            choices: vec![
                choice("card", "Polaroid card", "Default framed card look"),
                choice("image", "Full-bleed cover", "Cover-only image cards"),
            ],
        });
    }

    pub fn open_reduce_motion_picker(&mut self) {
        let motion = &self.settings.graphics.motion;
        self.open_choice_picker(ChoicePickerState {
            title: "Reduce motion".to_owned(),
            subtitle: "Turn down the animation on each surface that has one, or follow the system setting".to_owned(),
            action: PickerAction::ReduceMotion,
            selected: None,
            choices: vec![
                choice("follow_system", &format!("Follow system: {}", if motion.follow_system { "on" } else { "off" }), "Respect the OS animation preference"),
                choice("lattice", &format!("Queue collage motion: {}", if motion.lattice { "reduced" } else { "full" }), "Lattice poster wall"),
                choice("transition", &format!("Transition overlay motion: {}", if motion.transition_overlay { "reduced" } else { "full" }), "Page transitions"),
                choice("collection", &format!("Collection morph motion: {}", if motion.collection_morph { "reduced" } else { "full" }), "Collection morph"),
                choice("monet", &format!("Monet background motion: {}", if motion.monet_background { "reduced" } else { "full" }), "Monet background"),
                choice("ui", &format!("UI micro motion: {}", if motion.ui_micro_motion { "reduced" } else { "full" }), "UI micro animations"),
                choice("scroll", &format!("Settings scroll motion: {}", if motion.settings_scroll { "reduced" } else { "full" }), "Settings scroll reveal"),
                choice("reduce_all", "Reduce all surfaces", "Toggle every surface together"),
            ],
        });
    }

    pub fn open_subtitles_picker(&mut self) {
        let subtitle = &self.settings.appearance.subtitle;
        self.open_choice_picker(ChoicePickerState {
            title: "Subtitles".to_owned(),
            subtitle: "Bottom subtitle rows and what each one shows, its backdrop, and the secondary subtitle".to_owned(),
            action: PickerAction::Subtitles,
            selected: None,
            choices: vec![
                choice("layout_current_next", "Current + next line", "Show the current and upcoming subtitle rows"),
                choice("layout_current_only", "Current line only", "Only the current row"),
                choice("layout_translation_only", "Translation only", "Only the translated row"),
                choice("background", &format!("Readability backdrop: {}", if subtitle.background { "on" } else { "off" }), "Toggle the subtitle backdrop"),
                choice("translation", &format!("Hide translation: {}", if subtitle.hide_translation { "on" } else { "off" }), "Hide the translation line"),
                choice("upcoming_blur", &format!("Blur upcoming: {}", if subtitle.upcoming_blur { "on" } else { "off" }), "Blur the upcoming subtitle"),
                choice("harmony", &format!("Harmony row: {}", if subtitle.show_harmony { "on" } else { "off" }), "Show the harmony line"),
            ],
        });
    }

    pub fn open_video_layer_picker(&mut self) {
        self.open_choice_picker(ChoicePickerState {
            title: "Video layer behind lyrics".to_owned(),
            subtitle: "Show or hide the muted video layer behind the lyrics".to_owned(),
            action: PickerAction::VideoLayer,
            selected: Some(self.settings.appearance.stored_background_mode().unwrap_or("").to_owned()),
            choices: vec![
                choice("off", "Off", "No video layer"),
                choice("video", "Video layer", "Enable the local video layer behind lyrics"),
            ],
        });
    }

    pub fn open_recommendation_picker(&mut self, station: bool) {
        let choices = [
            ("default", "Default", "The platform's default recommendation mix"),
            ("refresh", "Refresh", "Ask for fresh recommendations"),
            ("deep", "Deep", "Explore unfamiliar songs"),
            ("energetic", "Energetic", "Upbeat, high-energy songs"),
            ("calm", "Calm", "Quiet, relaxed songs"),
        ]
        .into_iter()
        .map(|(id, label, detail)| choice(id, label, detail))
        .collect();
        self.open_choice_picker(ChoicePickerState {
            title: if station { "Radio mode".to_owned() } else { "Preferences".to_owned() },
            subtitle: if station {
                "Switch the mode or scene of the radio on air".to_owned()
            } else {
                "Adjust the preferences kept on your account that steer what is recommended".to_owned()
            },
            action: if station { PickerAction::StationMode } else { PickerAction::Recommendation },
            selected: None,
            choices,
        });
    }

    pub fn open_lyric_segmentation_picker(&mut self) {
        let current = if self.settings.lyrics.auto_ai_segmentation { "auto_ai" } else if self.settings.lyrics.keep_provider_word_timing { "provider_timing" } else { "off" };
        self.open_choice_picker(ChoicePickerState {
            title: "Adjust lyric word segmentation".to_owned(),
            subtitle: "Fix how this song's lyrics are split into words, with AI or by hand".to_owned(),
            action: PickerAction::LyricSegmentation,
            selected: Some(current.to_owned()),
            choices: vec![
                choice("auto_ai", "Automatic AI segmentation", "Split words with AI"),
                choice("provider_timing", "Provider word timing", "Keep the provider's word timings"),
                choice("both", "AI + provider timing", "Use both where available"),
                choice("off", "Off", "Keep the plain line text"),
            ],
        });
    }

    pub fn open_smtc_cover_picker(&mut self) {
        self.open_choice_picker(ChoicePickerState {
            title: "System media cover size".to_owned(),
            subtitle: "Choose the cover resolution sent to the Windows media controls".to_owned(),
            action: PickerAction::SmtcCoverSize,
            selected: Some(self.settings.desktop.native_smtc_cover_size.clone()),
            choices: vec![
                choice("original", "Original", "Hand the original cover to media controls"),
                choice("1024", "1024 px", "Cover of at most 1024 pixels"),
                choice("512", "512 px", "Cover of at most 512 pixels"),
                choice("300", "300 px", "Cover of at most 300 pixels"),
            ],
        });
    }

    pub fn open_lattice_tint_picker(&mut self) {
        let current = if !self.settings.appearance.wall.tint { "off" } else if self.settings.appearance.wall.custom_tint { "custom" } else { "on" };
        self.open_choice_picker(ChoicePickerState {
            title: "Poster wall tint".to_owned(),
            subtitle: "Adjust the overlay that quiets posters outside the focus on the queue collage (Lattice) and the library wall".to_owned(),
            action: PickerAction::LatticePosterTint,
            selected: Some(current.to_owned()),
            choices: vec![
                choice("on", "Default tint", "Quiet posters outside the focus"),
                choice("custom", "Custom colour", "Use the configured tint colour"),
                choice("off", "Off", "No tint overlay"),
            ],
        });
    }

    pub fn open_seam_direction_picker(&mut self) {
        let current = match self.settings.appearance.wall.seam_direction {
            folia_store::LibraryWallSeamDirection::Auto => "auto",
            folia_store::LibraryWallSeamDirection::AutoReverse => "auto-reverse",
            folia_store::LibraryWallSeamDirection::Vertical => "vertical",
            folia_store::LibraryWallSeamDirection::Horizontal => "horizontal",
        };
        self.open_choice_picker(ChoicePickerState {
            title: "Pick info strip direction".to_owned(),
            subtitle: "Open the info strip vertically, horizontally, or by the screen shape".to_owned(),
            action: PickerAction::SeamDirection,
            selected: Some(current.to_owned()),
            choices: vec![
                choice("auto", "Automatic", "Follow the screen shape"),
                choice("auto-reverse", "Automatic (reversed)", "Follow the screen shape with the opposite seam side"),
                choice("vertical", "Vertical", "Open the strip vertically"),
                choice("horizontal", "Horizontal", "Open the strip horizontally across the wall"),
            ],
        });
    }

    pub fn open_seam_style_picker(&mut self) {
        self.open_choice_picker(ChoicePickerState {
            title: "Pick info strip style".to_owned(),
            subtitle: "Choose the look of the solid info strip".to_owned(),
            action: PickerAction::SeamStyle,
            selected: Some(self.settings.appearance.wall.seam_style.clone()),
            choices: vec![
                choice("plain", "Plain", "Flat paper strip"),
                choice("paper", "Paper", "Textured paper strip"),
                choice("glass", "Glass", "Translucent glass strip"),
            ],
        });
    }
}

pub fn choice_picker_overlay(s: &AppState) -> Option<El> {
    let picker = s.choice_picker.open.as_ref()?;
    let ink = Color { r: 0.96, g: 0.96, b: 0.98, a: 1.0 };
    let soft = Color { r: 0.68, g: 0.68, b: 0.75, a: 1.0 };
    let mut list = col().key("choice_picker_list").w_full().gap(4.0);
    for choice in &picker.choices {
        let id = choice.id.clone();
        let selected = picker.selected.as_deref() == Some(choice.id.as_str());
        list = list.child(
            el().key(format!("choice_picker_option_{}", choice.id))
                .w_full().padding(8.0).radius(8.0).gap(2.0)
                .fill(if selected { Color { r: 0.486, g: 0.361, b: 1.0, a: 0.28 } } else { Color { r: 1.0, g: 1.0, b: 1.0, a: 0.05 } })
                .child(text(choice.label.clone()).font(TextStyle::new(12.5, 500.0)).color(ink))
                .child(text(choice.detail.clone()).font(TextStyle::new(10.5, 400.0)).color(soft))
                .on_press(move |st: &mut AppState, _tx: &mut Tx| { st.choice_picker_select(&id); }),
        );
    }
    let panel = col().key("choice_picker_panel")
        .w(420.0).max_h(520.0).padding(14.0).radius(14.0).gap(6.0)
        .fill(Color { r: 0.06, g: 0.06, b: 0.085, a: 0.98 })
        .border(1.0, Color { r: 1.0, g: 1.0, b: 1.0, a: 0.09 })
        .child(
            row().w_full().items_center().gap(8.0)
                .child(text(picker.title.clone()).font(TextStyle::new(15.0, 600.0)).color(ink))
                .child(el().grow(1.0))
                .child(
                    el().key("choice_picker_close").size(24.0, 24.0).radius(12.0).center()
                        .fill(Color { r: 1.0, g: 1.0, b: 1.0, a: 0.08 })
                        .child(text("×").font(TextStyle::new(13.0, 600.0)).color(ink))
                        .on_press(|st: &mut AppState, _tx: &mut Tx| st.close_choice_picker()),
                ),
        )
        .child(text(picker.subtitle.clone()).font(TextStyle::new(11.5, 400.0)).color(soft))
        .child(list.scroll(rune::ScrollSpec::default()));
    Some(
        el().key("choice_picker_overlay")
            .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
            .fill(Color { r: 0.0, g: 0.0, b: 0.0, a: 0.45 })
            .center()
            .child(panel),
    )
}

impl AppState {
    fn notice(&mut self, message: String) {
        self.status_messages.set_message(Some(folia_store::StatusMessage::new("info", &message)));
    }

    /// Write every cached lyric document into a single lossless JSON archive.
    pub fn export_lyric_archive_to_path(&self, path: &std::path::Path) -> Result<usize, String> {
        let cache = self.cache_dir.as_ref().ok_or_else(|| "cache directory unavailable".to_owned())?;
        let dir = cache.join("lyrics");
        let mut songs = serde_json::Map::new();
        if let Ok(entries) = std::fs::read_dir(&dir) {
            for entry in entries.flatten() {
                if entry.path().extension().and_then(|ext| ext.to_str()) != Some("json") {
                    continue;
                }
                let Ok(bytes) = std::fs::read(entry.path()) else { continue };
                let Ok(value) = serde_json::from_slice::<serde_json::Value>(&bytes) else { continue };
                if value.get("lines").and_then(|lines| lines.as_array()).is_some_and(Vec::is_empty) {
                    continue;
                }
                let key = entry.file_name().to_string_lossy().trim_end_matches(".json").to_owned();
                songs.insert(key, value);
            }
        }
        let archive = serde_json::json!({ "format": "folia-lyric-cache", "version": 1, "songs": songs });
        let bytes = serde_json::to_vec_pretty(&archive).map_err(|error| error.to_string())?;
        std::fs::write(path, bytes).map_err(|error| error.to_string())?;
        Ok(archive["songs"].as_object().map_or(0, |map| map.len()))
    }

    pub fn export_lyric_cache_dialog(&mut self) -> bool {
        let Some(path) = rfd::FileDialog::new().set_file_name("folia-lyrics-cache.json").save_file() else { return false };
        match self.export_lyric_archive_to_path(&path) {
            Ok(count) => {
                self.notice(format!("Exported {count} cached lyrics"));
                true
            }
            Err(error) => {
                self.notice(format!("Lyric cache export failed: {error}"));
                false
            }
        }
    }

    pub fn toggle_lyric_api_enabled(&mut self) -> bool {
        self.settings.lyrics.lyric_api_enabled = !self.settings.lyrics.lyric_api_enabled;
        self.settings.save_lyrics();
        if self.settings.lyrics.lyric_api_enabled {
            crate::lyric_api::sync(self);
        }
        true
    }

    pub fn toggle_native_smtc(&mut self) -> bool {
        self.settings.desktop.native_smtc_enabled = !self.settings.desktop.native_smtc_enabled;
        self.settings.save_desktop();
        true
    }

    pub fn toggle_obs_track_card(&mut self) -> bool {
        self.settings.stage.obs_track_card = !self.settings.stage.obs_track_card;
        self.settings.save_stage();
        true
    }

    pub fn toggle_track_click_filtered_queue(&mut self) -> bool {
        self.settings.interaction.track_click_filtered_queue = !self.settings.interaction.track_click_filtered_queue;
        self.settings.save_interaction();
        true
    }

    pub fn toggle_lyric_fallback(&mut self) -> bool {
        self.settings.lyrics.lyric_fallback_enabled = !self.settings.lyrics.lyric_fallback_enabled;
        self.settings.save_lyrics();
        true
    }

    pub fn toggle_wall_home_wide_seam(&mut self) -> bool {
        self.settings.home.library_wall_home_wide_seam = !self.settings.home.library_wall_home_wide_seam;
        self.settings.save_home();
        true
    }

    pub fn lattice_focus_current_command(&mut self) -> bool {
        let Some(index) = self.queue_index else { return false };
        self.nav = crate::state::NavSurface::Lattice;
        self.open_lattice();
        self.lattice_expand_inner(index);
        true
    }

    pub fn reload_scene_command(&mut self) -> bool {
        self.apply_settings_to_config();
        let id = self.settings.scene.scene_id;
        self.set_scene(id);
        self.notice("Scene reloaded".to_owned());
        true
    }

    /// Local snapshot of theme/AI sync state (`sync-now`): writes a timestamped JSON
    /// backup into the settings directory's sync folder and reports success.
    pub fn sync_now_command(&mut self) -> bool {
        let dir = self.settings.store.dir().join("sync");
        if std::fs::create_dir_all(&dir).is_err() {
            self.notice("Sync failed: cannot create sync folder".to_owned());
            return false;
        }
        let snapshot = serde_json::json!({
            "format": "folia-theme-sync",
            "version": 1,
            "syncedAt": std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis() as u64).unwrap_or(0),
            "theme": self.settings.appearance.theme,
            "wall": self.settings.appearance.wall,
            "lyrics": self.settings.lyrics,
        });
        let path = dir.join("last-sync.json");
        match serde_json::to_vec_pretty(&snapshot).map_err(|error| error.to_string()).and_then(|bytes| std::fs::write(&path, bytes).map_err(|error| error.to_string())) {
            Ok(()) => {
                self.notice("AI theme sync snapshot saved".to_owned());
                true
            }
            Err(error) => {
                self.notice(format!("Sync failed: {error}"));
                false
            }
        }
    }

    pub fn source_state_command(&mut self, wanted: &str) -> bool {
        let Some(provider) = self.online.as_ref().map(|host| host.omni().active_provider_id()).filter(|id| !id.is_empty()) else {
            self.notice("No active online source".to_owned());
            return false;
        };
        self.set_host_source_state(&provider, wanted);
        true
    }

    pub fn pick_video_layer_command(&mut self) -> bool {
        let Some(path) = rfd::FileDialog::new().add_filter("Video", &["mp4", "webm", "mov", "mkv"]).pick_file() else { return false };
        self.video_layer_path = Some(path);
        self.settings.appearance.set_background_mode(Some("video"));
        self.settings.save_appearance();
        self.apply_settings_to_config();
        true
    }

    pub fn undo_queue_replace_command(&mut self) -> bool {
        let Some((queue, tracks, index)) = self.queue_undo.take() else { return false };
        self.queue = queue;
        self.queue_tracks = tracks;
        self.queue_index = index;
        self.queue_revision = self.queue_revision.wrapping_add(1);
        self.notice("Restored the queue from before the mod replaced it".to_owned());
        true
    }

    /// Lightweight lyric performance probe: times repeated lyric snapshot/pub
    /// assembly on the current state, reports lines and microseconds per pass.
    pub fn run_perf_check_command(&mut self) -> bool {
        let started = std::time::Instant::now();
        let mut lines = 0usize;
        for _ in 0..120 {
            if let Some(lyrics) = self.playback.lyrics_snapshot() {
                lines = lines.max(lyrics.lines.len());
                std::hint::black_box(lyrics.lines.iter().map(|line| line.text.len()).sum::<usize>());
            }
        }
        let elapsed_us = started.elapsed().as_micros();
        let per_frame = elapsed_us as f64 / 120.0;
        self.notice(format!("Lyric performance check: {lines} lines, {per_frame:.1} µs per pass, frame cap {:?}", self.settings.appearance.frame_rate));
        true
    }

    pub fn open_provider_playback_setup(&mut self) -> bool {
        let provider = self.online.as_ref().map(|host| host.omni().active_provider_id()).filter(|id| !id.is_empty());
        match provider {
            Some(provider) => {
                self.open_settings(crate::settings_ui::SettingsSection::Sources);
                self.notice(format!("Playback setup for {provider}: open Sources to configure this platform"));
                true
            }
            None => {
                self.open_settings(crate::settings_ui::SettingsSection::Sources);
                self.notice("No active online platform; open Sources to configure one".to_owned());
                false
            }
        }
    }
}
