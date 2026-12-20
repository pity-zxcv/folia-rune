// Command-palette pinning, custom shortcuts and grid interaction preferences (`interaction.toml`).

use serde::{Deserialize, Serialize};

use crate::Domain;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum GridSlideTarget {
    #[default]
    Filter,
    CommandPalette,
}

/// TOML arrays cannot carry `null`: an empty string stores an empty slot, and loads back as `None`.
mod pinned_commands_storage {
    use serde::{Deserialize, Deserializer, Serialize, Serializer};

    pub fn serialize<S: Serializer>(value: &[Option<String>; 3], serializer: S) -> Result<S::Ok, S::Error> {
        let slots: Vec<&str> = value.iter().map(|slot| slot.as_deref().unwrap_or("")).collect();
        slots.serialize(serializer)
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(deserializer: D) -> Result<[Option<String>; 3], D::Error> {
        let slots: Vec<String> = Vec::deserialize(deserializer)?;
        let mut out: [Option<String>; 3] = [None, None, None];
        for (index, item) in slots.into_iter().take(3).enumerate() {
            out[index] = if item.is_empty() { None } else { Some(item) };
        }
        Ok(out)
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct InteractionSettings {
    /// `pinned_commands`, exactly three nullable palette command ids.
    #[serde(with = "pinned_commands_storage")]
    pub pinned_commands: [Option<String>; 3],
    /// `custom_shortcut_key`; Alt is fixed and this is the A–Z letter, lowercase in storage.
    pub custom_shortcut_letter: String,
    /// `custom_shortcut_command`.
    pub custom_shortcut_command: String,
    /// `grid_slide_target`.
    pub grid_slide_target: GridSlideTarget,
    /// `grid_palette_hotkey`: S opens the palette on grids instead of entering the filter.
    pub grid_palette_hotkey: bool,
    /// `command_palette_queue_keep_open`.
    pub queue_palette_keep_open: bool,
    /// `visualizer_picker_keep_open`.
    pub visualizer_picker_keep_open: bool,
    /// `track_click_filtered_queue`: clicking a track on a filtered grid queues only the visible rows.
    #[serde(default)]
    pub track_click_filtered_queue: bool,
}

impl Default for InteractionSettings {
    fn default() -> Self {
        Self {
            // Upstream DEFAULT_PINNED_COMMAND_IDS (stores/pinnedCommandPreferences.ts:15-19).
            pinned_commands: [Some("playback-prev".into()), Some("playback-next".into()), Some("panel-queue".into())],
            custom_shortcut_letter: String::new(),
            custom_shortcut_command: String::new(),
            grid_slide_target: GridSlideTarget::Filter,
            grid_palette_hotkey: false,
            queue_palette_keep_open: false,
            visualizer_picker_keep_open: false,
            track_click_filtered_queue: false,
        }
    }
}

impl InteractionSettings {
    pub fn normalized(mut self) -> Self {
        self.custom_shortcut_letter = self
            .custom_shortcut_letter
            .chars()
            .next()
            .filter(|letter| letter.is_ascii_alphabetic())
            .map(|letter| letter.to_ascii_lowercase().to_string())
            .unwrap_or_default();
        for index in 0..3 {
            if self.pinned_commands[index].as_deref().is_some_and(str::is_empty) {
                self.pinned_commands[index] = None;
            }
            if self.pinned_commands[index].is_some()
                && self.pinned_commands[..index].iter().any(|other| *other == self.pinned_commands[index])
            {
                self.pinned_commands[index] = None;
            }
        }
        self
    }
}

impl Domain for InteractionSettings {
    const FILE: &'static str = "interaction.toml";
    const SCHEMA_VERSION: u32 = 1;
}
