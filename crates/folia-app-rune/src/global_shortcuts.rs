//! System-wide playback hotkeys — the registration half the capture machine
//! in state.rs was always missing (its comment: "minus global registration,
//! which is an OS-service surface"). The Shortcuts settings page captures
//! bindings into desktop.toml in the original's `shift+alt+KeyP` shape; this
//! module registers them with the OS through rune's shortcut service
//! (RegisterHotKey on Windows) and a press runs the same palette command the
//! palette itself would run. Rune's accelerator parser is case-insensitive
//! and reads the DOM-style key codes the capture writes (`KeyP`, `Digit1`,
//! `Equal`, `ArrowLeft`), so the stored string parses nearly verbatim — only
//! the iced `meta` modifier name needs no mapping either, being a rune alias
//! for `super`.

use std::collections::{HashMap, HashSet};

use crate::palette::PaletteCommandId;
use crate::state::AppState;

/// What a global hotkey press runs: one of the five renderer playback
/// commands, or the recognition sheet on the sixth capture row.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GlobalShortcutAction {
    Command(PaletteCommandId),
    Recognize,
}

fn action_for(action: crate::state::HotkeyAction) -> GlobalShortcutAction {
    match action {
        crate::state::HotkeyAction::PlayPause => GlobalShortcutAction::Command(PaletteCommandId::PlayPauseToggle),
        crate::state::HotkeyAction::Next => GlobalShortcutAction::Command(PaletteCommandId::Next),
        crate::state::HotkeyAction::Previous => GlobalShortcutAction::Command(PaletteCommandId::Previous),
        crate::state::HotkeyAction::VolumeUp => GlobalShortcutAction::Command(PaletteCommandId::VolumeUp),
        crate::state::HotkeyAction::VolumeDown => GlobalShortcutAction::Command(PaletteCommandId::VolumeDown),
        crate::state::HotkeyAction::Recognize => GlobalShortcutAction::Recognize,
    }
}

/// One registration the settings currently ask for: the stored binding
/// string (which is also the accelerator) and the action its press runs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ActiveGlobalShortcut {
    pub accelerator: String,
    pub action: GlobalShortcutAction,
}

/// Read the desktop hotkey bindings into the registrations they imply:
/// empty slots skip, a binding without any modifier is refused — a bare
/// key held system-wide would type nothing anywhere, which upstream's
/// needs-modifier rule refuses for the same reason — and duplicates keep
/// the first action only, mirroring the capture machine's own conflict
/// refusal.
pub fn resolve_active(hotkeys: &folia_store::HotkeyBindings) -> Vec<ActiveGlobalShortcut> {
    let rows = [
        (crate::state::HotkeyAction::PlayPause, hotkeys.play_pause.as_str()),
        (crate::state::HotkeyAction::Next, hotkeys.next.as_str()),
        (crate::state::HotkeyAction::Previous, hotkeys.previous.as_str()),
        (crate::state::HotkeyAction::VolumeUp, hotkeys.volume_up.as_str()),
        (crate::state::HotkeyAction::VolumeDown, hotkeys.volume_down.as_str()),
        (crate::state::HotkeyAction::Recognize, hotkeys.recognize.as_str()),
    ];
    let mut active: Vec<ActiveGlobalShortcut> = Vec::new();
    for (action, binding) in rows {
        if binding.is_empty() {
            continue;
        }
        let action = action_for(action);
        let Ok(shortcut) = binding.parse::<rune::Shortcut>() else {
            tracing::warn!(%binding, "hotkey binding unparsable as an accelerator");
            continue;
        };
        if shortcut.require_modifier().is_err() {
            tracing::warn!(%binding, "hotkey binding without a modifier cannot register globally");
            continue;
        }
        if active.iter().any(|entry| entry.accelerator == binding) {
            continue;
        }
        active.push(ActiveGlobalShortcut { accelerator: binding.to_owned(), action });
    }
    active
}

/// The registered set: accelerator → rune's registration id, so a settings
/// change only touches the difference — a key already held stays registered.
static REGISTERED: std::sync::Mutex<Option<HashMap<String, rune::ShortcutId>>> = std::sync::Mutex::new(None);

static HANDLE: std::sync::OnceLock<rune::AppHandle<AppState>> = std::sync::OnceLock::new();
static LAST_APPLIED: std::sync::Mutex<Option<Vec<ActiveGlobalShortcut>>> = std::sync::Mutex::new(None);

/// Apply one resolved action to state. Both the OS callback and the debug
/// verification trigger go through this exact function.
pub fn run_action(state: &mut AppState, action: GlobalShortcutAction) {
    match action {
        GlobalShortcutAction::Command(command) => {
            crate::palette::execute(state, command, "");
        }
        GlobalShortcutAction::Recognize => state.open_recognition(true),
    }
}

/// Snapshot for debug/E2E verification: resolved shortcut rows and whether
/// the OS currently holds each accelerator.
pub fn snapshot() -> Vec<serde_json::Value> {
    let last = LAST_APPLIED.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    let registered = REGISTERED.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    let keys = registered.as_ref();
    last.as_ref().map(|rows| rows.iter().map(|row| {
        let action = match row.action {
            GlobalShortcutAction::Command(command) => format!("command:{command:?}"),
            GlobalShortcutAction::Recognize => "recognize".to_owned(),
        };
        serde_json::json!({
            "accelerator": row.accelerator,
            "action": action,
            "registered": keys.is_some_and(|map| map.contains_key(&row.accelerator)),
        })
    }).collect()).unwrap_or_default()
}

/// Simulate a press of an active accelerator (E2E/offline verification).
/// Returns false when the accelerator is not in the active resolved set.
pub fn simulate_press(state: &mut AppState, accelerator: &str) -> bool {
    let action = LAST_APPLIED
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .as_ref()
        .and_then(|rows| rows.iter().find(|row| row.accelerator == accelerator).map(|row| row.action));
    if let Some(action) = action {
        run_action(state, action);
        true
    } else {
        false
    }
}

static FAILED: std::sync::LazyLock<std::sync::Mutex<HashMap<String, rune::ShortcutError>>> =
    std::sync::LazyLock::new(|| std::sync::Mutex::new(HashMap::new()));
static LOGGED_FAILURES: std::sync::LazyLock<std::sync::Mutex<HashSet<String>>> =
    std::sync::LazyLock::new(|| std::sync::Mutex::new(HashSet::new()));

pub fn registration_failure(accelerator: &str) -> Option<rune::ShortcutError> {
    FAILED.lock().unwrap_or_else(|poisoned| poisoned.into_inner()).get(accelerator).cloned()
}

fn note_registration_success(accelerator: &str) {
    FAILED.lock().unwrap_or_else(|poisoned| poisoned.into_inner()).remove(accelerator);
    LOGGED_FAILURES.lock().unwrap_or_else(|poisoned| poisoned.into_inner()).remove(accelerator);
}

fn note_registration_failure(accelerator: &str, error: &rune::ShortcutError) -> bool {
    FAILED.lock().unwrap_or_else(|poisoned| poisoned.into_inner()).insert(accelerator.to_owned(), error.clone());
    LOGGED_FAILURES.lock().unwrap_or_else(|poisoned| poisoned.into_inner()).insert(accelerator.to_owned())
}

fn prune_failures(desired: &[ActiveGlobalShortcut]) {
    FAILED
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .retain(|accelerator, _| desired.iter().any(|entry| &entry.accelerator == accelerator));
}

/// The tick needs the handle to register and unregister; stashed once at startup.
pub fn store_handle(handle: rune::AppHandle<AppState>) {
    let _ = HANDLE.set(handle);
}

/// The transport tick's maintenance pass: registration follows the settings
/// whenever the resolved set changes, and only then — an unchanged vector is
/// the common case and costs the comparison alone. Registration is a runtime
/// service, so nothing happens before the app is running.
pub fn maintain(state: &mut AppState) {
    let desired = resolve_active(&state.settings.desktop.hotkeys);
    let mut last = LAST_APPLIED.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    if last.as_ref() == Some(&desired) {
        return;
    }
    if let Some(handle) = HANDLE.get() {
        apply(handle, &desired);
        *last = Some(desired);
    }
}

/// Apply the desired set to the OS: register what is missing, unregister what
/// is gone. A conflict with another program holding the key is logged, not
/// fatal — the next settings change retries, and so does the next launch.
pub fn apply(handle: &rune::AppHandle<AppState>, desired: &[ActiveGlobalShortcut]) {
    let mut registered = REGISTERED.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    let map = registered.get_or_insert_with(HashMap::new);
    let stale: Vec<String> = map.keys().filter(|key| !desired.iter().any(|entry| &entry.accelerator == *key)).cloned().collect();
    for key in stale {
        if let Some(id) = map.remove(&key) {
            if let Err(error) = handle.unregister_shortcut(id) {
                tracing::warn!(%error, accelerator = %key, "global hotkey unregister failed");
            }
        }
    }
    prune_failures(desired);
    for entry in desired {
        if map.contains_key(&entry.accelerator) {
            continue;
        }
        let Ok(shortcut) = entry.accelerator.parse::<rune::Shortcut>() else {
            continue;
        };
        let accelerator = entry.accelerator.clone();
        let action = entry.action;
        let outcome = handle.register_shortcut(shortcut, move |state, _tx| {
            tracing::info!(accelerator = %accelerator, "global hotkey pressed");
            run_action(state, action);
        });
        match outcome {
            Ok(id) => {
                tracing::info!(accelerator = %entry.accelerator, "global hotkey registered");
                note_registration_success(&entry.accelerator);
                map.insert(entry.accelerator.clone(), id);
            }
            Err(error) => {
                if note_registration_failure(&entry.accelerator, &error) {
                    tracing::warn!(%error, accelerator = %entry.accelerator, "global hotkey refused");
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recognize_binding_resolves_to_recognition_action() {
        let mut hotkeys = folia_store::HotkeyBindings::default();
        hotkeys.recognize = "shift+alt+KeyR".to_owned();
        let active = resolve_active(&hotkeys);
        assert!(active.iter().any(|row| row.accelerator == "shift+alt+KeyR" && row.action == GlobalShortcutAction::Recognize));
        assert_eq!(active.len(), 6);
    }

    #[test]
    fn bare_and_duplicate_recognize_bindings_are_refused() {
        let mut hotkeys = folia_store::HotkeyBindings::default();
        hotkeys.recognize = "KeyR".to_owned();
        assert!(resolve_active(&hotkeys).iter().all(|row| row.action != GlobalShortcutAction::Recognize));
        hotkeys.recognize = hotkeys.play_pause.clone();
        let active = resolve_active(&hotkeys);
        assert_eq!(active.iter().filter(|row| row.accelerator == hotkeys.play_pause).count(), 1);
        assert!(active.iter().all(|row| row.action != GlobalShortcutAction::Recognize));
    }


    #[test]
    fn registration_failure_is_once_only_until_success() {
        let accelerator = "test+shift+alt+KeyF16";
        let error = rune::ShortcutError::Conflict;
        assert!(note_registration_failure(accelerator, &error));
        assert!(!note_registration_failure(accelerator, &error));
        assert_eq!(registration_failure(accelerator), Some(rune::ShortcutError::Conflict));
        note_registration_success(accelerator);
        assert_eq!(registration_failure(accelerator), None);
        assert!(note_registration_failure(accelerator, &error));
        note_registration_success(accelerator);
    }
}
