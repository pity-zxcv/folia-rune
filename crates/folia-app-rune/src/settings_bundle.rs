//! Portable settings bundle import (upstream `services/settingsTransfer`): reads a
//! `folia-settings` JSON document from a file or a synthetic Electron profile directory
//! and applies its groups to the Rune settings domains through their real save paths.

use std::path::{Path, PathBuf};

use serde::de::DeserializeOwned;
use serde::Serialize;
use serde_json::Value;

use crate::state::AppState;

const MAX_BUNDLE_BYTES: u64 = 4 * 1024 * 1024;

fn merged<T: Serialize + DeserializeOwned>(current: &T, patch: &Value) -> Result<T, String> {
    let mut base = serde_json::to_value(current).map_err(|error| error.to_string())?;
    let Some(patch_obj) = patch.as_object() else { return Err("group must be an object".to_owned()) };
    let Some(base_obj) = base.as_object_mut() else { return Err("current settings shape unavailable".to_owned()) };
    for (key, value) in patch_obj {
        base_obj.insert(key.clone(), value.clone());
    }
    serde_json::from_value(base).map_err(|error| error.to_string())
}

fn locate_bundle(path: &Path) -> PathBuf {
    if path.is_file() {
        return path.to_path_buf();
    }
    for candidate in ["folia-settings.json", "config/folia-settings.json", "Folia/settings.json", "config/settings.json"] {
        let candidate = path.join(candidate);
        if candidate.is_file() {
            return candidate;
        }
    }
    path.to_path_buf()
}

/// Apply a `folia-settings` bundle from `path` (a file or synthetic profile directory).
/// Returns how many settings domains were updated.
pub fn import_settings_bundle(state: &mut AppState, path: &Path) -> Result<usize, String> {
    let file = locate_bundle(path);
    let metadata = std::fs::metadata(&file).map_err(|error| format!("cannot read settings bundle {}: {error}", file.display()))?;
    if metadata.len() > MAX_BUNDLE_BYTES {
        return Err("settings bundle exceeds 4 MiB".to_owned());
    }
    let bytes = std::fs::read(&file).map_err(|error| format!("cannot read settings bundle: {error}"))?;
    let bytes = bytes.strip_prefix(&[0xEF, 0xBB, 0xBF]).unwrap_or(&bytes);
    let text = String::from_utf8(bytes.to_vec()).map_err(|error| format!("settings bundle is not UTF-8: {error}"))?;
    let document: Value = serde_json::from_str(&text).map_err(|error| format!("settings bundle is not valid JSON: {error}"))?;
    if document.get("format").and_then(Value::as_str) != Some("folia-settings") {
        return Err("settings bundle format must be folia-settings".to_owned());
    }
    if document.get("version").and_then(Value::as_u64).unwrap_or(0) != 1 {
        return Err("unsupported settings bundle version".to_owned());
    }
    let Some(groups) = document.get("settings").and_then(Value::as_object) else {
        return Err("settings bundle has no settings groups".to_owned());
    };
    let mut applied = 0usize;
    // Match both the upstream camelCase group ids and Rune's domain names.
    for (group_name, patch) in groups {
        if !patch.is_object() {
            continue;
        }
        match group_name.as_str() {
            "appearance" => {
                state.settings.appearance = merged(&state.settings.appearance, patch)?;
                state.settings.save_appearance();
                applied += 1;
            }
            "general" => {
                state.settings.general = merged(&state.settings.general, patch)?;
                state.settings.save_general();
                applied += 1;
            }
            "graphics" => {
                state.settings.graphics = merged(&state.settings.graphics, patch)?;
                state.settings.save_graphics();
                applied += 1;
            }
            "lyrics" => {
                state.settings.lyrics = merged(&state.settings.lyrics, patch)?;
                state.settings.save_lyrics();
                applied += 1;
            }
            "local_library" | "localLibrary" => {
                state.settings.local_library = merged(&state.settings.local_library, patch)?;
                state.settings.save_local_library();
                applied += 1;
            }
            "playback" => {
                state.settings.playback = merged(&state.settings.playback, patch)?;
                state.settings.save_playback();
                applied += 1;
            }
            "desktop" => {
                state.settings.desktop = merged(&state.settings.desktop, patch)?;
                state.settings.save_desktop();
                applied += 1;
            }
            "network" => {
                state.settings.network = merged(&state.settings.network, patch)?;
                state.settings.save_network();
                folia_store::install_active_network(state.settings.network.clone());
                applied += 1;
            }
            "ai" => {
                state.settings.ai = merged(&state.settings.ai, patch)?;
                state.settings.save_ai();
                applied += 1;
            }
            "developer" => {
                state.settings.developer = merged(&state.settings.developer, patch)?;
                state.settings.save_developer();
                applied += 1;
            }
            "content" => {
                state.settings.content = merged(&state.settings.content, patch)?;
                state.settings.save_content();
                applied += 1;
            }
            "player" => {
                state.settings.player = merged(&state.settings.player, patch)?;
                state.settings.save_player();
                applied += 1;
            }
            "home" => {
                state.settings.home = merged(&state.settings.home, patch)?;
                state.settings.save_home();
                applied += 1;
            }
            "sources" => {
                state.settings.sources = merged(&state.settings.sources, patch)?;
                state.settings.save_sources();
                applied += 1;
            }
            "remote" => {
                state.settings.remote = merged(&state.settings.remote, patch)?;
                state.settings.remote.normalize();
                state.settings.save_remote();
                applied += 1;
            }
            "navidrome" => {
                state.settings.navidrome = merged(&state.settings.navidrome, patch)?;
                state.settings.save_navidrome();
                applied += 1;
            }
            "search" => {
                state.settings.search = merged(&state.settings.search, patch)?;
                state.settings.save_search();
                applied += 1;
            }
            "storage" => {
                state.settings.storage = merged(&state.settings.storage, patch)?;
                state.settings.save_storage();
                applied += 1;
            }
            "audio" => {
                state.settings.audio = merged(&state.settings.audio, patch)?;
                state.settings.save_audio();
                applied += 1;
            }
            "interaction" => {
                state.settings.interaction = merged(&state.settings.interaction, patch)?;
                state.settings.save_interaction();
                applied += 1;
            }
            "stage" => {
                state.settings.stage = folia_store::StageSettings::normalized(merged(&state.settings.stage, patch)?);
                state.settings.save_stage();
                applied += 1;
            }
            "obs" => {
                state.settings.obs = folia_store::ObsSettings::normalized(merged(&state.settings.obs, patch)?);
                state.settings.save_obs();
                applied += 1;
            }
            "theme" => {
                state.settings.theme = merged(&state.settings.theme, patch)?;
                state.settings.save_theme();
                applied += 1;
            }
            "hifi" => {
                state.settings.hifi = merged(&state.settings.hifi, patch)?;
                state.settings.save_hifi();
                applied += 1;
            }
            "ponder" => {
                state.settings.ponder = merged(&state.settings.ponder, patch)?;
                state.settings.save_ponder();
                applied += 1;
            }
            "presence" => {
                state.settings.presence = merged(&state.settings.presence, patch)?;
                state.settings.save_presence();
                crate::presence_host::sync(state);
                applied += 1;
            }
            _ => {}
        }
    }
    state.apply_settings_to_config();
    Ok(applied)
}
