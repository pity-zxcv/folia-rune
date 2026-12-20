//! Headless validation of the Stage 4 settings slice: the overlay renders,
//! settings mutations reach the visualizer scene, and the store roundtrips
//! through real schema-versioned TOML.


mod common;
use std::sync::Mutex;

use folia_app_rune::build_test_app;
use folia_app_rune::settings::{AppSettings, SmartBeatChange};
use folia_app_rune::settings_ui::SettingsSection;
use folia_store::{PENDOLO_DRUMHEAD, SmartBeatMode, Store, ThemeMode};
use folia_shell_rune::shared::ShellShared;
use rune::tooling::HeadlessStepperConfig;

static GPU: Mutex<()> = Mutex::new(());

fn luminance_coverage(bytes: &[u8]) -> usize {
    bytes.chunks_exact(4).filter(|px| px[0] as u32 + px[1] as u32 + px[2] as u32 > 8).count()
}

fn mean_abs_diff(a: &[u8], b: &[u8]) -> f64 {
    assert_eq!(a.len(), b.len(), "frame size mismatch");
    if a.is_empty() {
        return 0.0;
    }
    a.iter().zip(b.iter()).map(|(x, y)| (*x as f64 - *y as f64).abs()).sum::<f64>() / a.len() as f64
}

#[test]
fn settings_overlay_renders_and_mutations_reach_the_scene() {
    if !common::gpu_viable() { return; }
    let _guard = GPU.lock().unwrap_or_else(|e| e.into_inner());
    let shared = ShellShared::new();
    let app = build_test_app(shared);
    let config = HeadlessStepperConfig::default().size(960.0, 600.0).scale(1.0);
    let mut stepper = match app.headless_stepper(config) {
        Ok(s) => s,
        Err(e) => {
            eprintln!("headless stepper unavailable (no GPU?): {e}");
            return;
        }
    };

    stepper.step_frame().expect("warmup frame");

    // Closed: no overlay — the panel's near-black fill is absent.
    let closed = stepper.read_rgba_buffer().expect("closed readback").bytes;

    // Open the overlay on the Appearance section: the modal panel covers the
    // window center with its dark fill regardless of what the visualizer
    // paints behind it. Mutations go through `update` — `state_mut` alone
    // never invalidates, and nothing is animating while playback is idle.
    stepper.update(|s, _tx| s.open_settings(SettingsSection::Appearance));
    // Let the open transition settle: on slow renderers (WARP on CI) one frame
    // can still show the panel mid-fade.
    for _ in 0..30 {
        stepper.step_frame().expect("open frame");
    }
    let open = stepper.read_rgba_buffer().expect("open readback").bytes;
    let diff = mean_abs_diff(&closed, &open);
    assert!(diff > 1.0, "opening the settings overlay changed almost nothing (mean abs diff {diff:.3})");

    // The panel is centered and opaque: window center must be covered by the
    // panel fill (0x14141c-ish, dark but not transparent).
    let (w, h) = (960usize, 600usize);
    let center = (h / 2) * w * 4 + (w / 2) * 4;
    let px = &open[center..center + 4];
    assert!(
        px[0] > 8 && px[0] < 60 && px[1] > 8 && px[1] < 60,
        "window center not covered by the settings panel: {px:?}"
    );

    // Section switching through the same method the nav rows call.
    stepper.state_mut().select_settings_section(SettingsSection::Graphics);
    assert_eq!(stepper.state().settings_open, Some(SettingsSection::Graphics));
    stepper.step_frame().expect("section frame");

    // Back to appearance; mutate the theme through the chip handler's path.
    stepper.state_mut().select_settings_section(SettingsSection::Appearance);
    assert_eq!(stepper.state().settings.appearance.theme, ThemeMode::Dark);
    stepper.state_mut().set_theme_mode(ThemeMode::Light);
    assert_eq!(stepper.state().settings.appearance.theme, ThemeMode::Light);
    assert_eq!(
        stepper.state().config.theme,
        folia_core::Theme::DAYLIGHT,
        "theme mode must re-resolve into the scene config"
    );

    // Close through the backdrop handler's path.
    stepper.state_mut().close_settings();
    assert_eq!(stepper.state().settings_open, None);

    // Smart-beat mutations land in the scene config the frame reads.
    stepper.state_mut().change_smart_beat(SmartBeatChange::Mode(SmartBeatMode::On));
    stepper.state_mut().change_smart_beat(SmartBeatChange::Enabled(PENDOLO_DRUMHEAD, true));
    let cfg = &stepper.state().config.smart_beat;
    assert_eq!(cfg.mode, SmartBeatMode::On);
    assert!(cfg.effect(PENDOLO_DRUMHEAD).on, "drumhead effect must be on in the scene config");
}

#[test]
fn settings_persist_through_real_toml() {
    if !common::gpu_viable() { return; }
    // A real store in a temp dir: the mutation helpers write the same
    // schema-versioned files the iced app reads.
    let dir = std::env::temp_dir().join(format!("folia-rune-settings-test-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);

    let mut settings = AppSettings::load(Store::at(&dir));
    settings.apply_smart_beat(SmartBeatChange::Mode(SmartBeatMode::On));
    settings.apply_smart_beat(SmartBeatChange::Enabled(PENDOLO_DRUMHEAD, true));
    settings.appearance.theme = ThemeMode::Light;
    settings.save_appearance();

    // Fresh load from disk: everything roundtrips.
    let reloaded = AppSettings::load(Store::at(&dir));
    assert_eq!(reloaded.smart_beat().mode, SmartBeatMode::On);
    assert!(reloaded.smart_beat().effect(PENDOLO_DRUMHEAD).on);
    assert_eq!(reloaded.appearance.theme, ThemeMode::Light);

    // The files are the same domain files the iced app uses.
    assert!(dir.join("visualizer.toml").exists(), "visualizer.toml must exist");
    assert!(dir.join("appearance.toml").exists(), "appearance.toml must exist");

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn strength_changes_wait_for_commit() {
    if !common::gpu_viable() { return; }
    let dir = std::env::temp_dir().join(format!("folia-rune-settings-commit-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);

    let mut settings = AppSettings::load(Store::at(&dir));
    settings.apply_smart_beat(SmartBeatChange::Mode(SmartBeatMode::On));
    // Drag semantics: strength changes mutate memory without rewriting the
    // file, then commit persists once.
    settings.apply_smart_beat(SmartBeatChange::Strength(PENDOLO_DRUMHEAD, "beat", 0.5));
    let before = std::fs::read_to_string(dir.join("visualizer.toml")).unwrap_or_default();
    assert!(
        !before.contains("0.5"),
        "strength drag must not hit disk before commit: {before}"
    );
    settings.commit_smart_beat();
    let reloaded = AppSettings::load(Store::at(&dir));
    assert!(
        (reloaded.smart_beat().effect(PENDOLO_DRUMHEAD).part("beat") - 0.5).abs() < 1e-6,
        "commit must persist the dragged strength"
    );

    let _ = std::fs::remove_dir_all(&dir);
}

/// The i18n slice: section labels resolve through the compiled locale
/// tables, not raw keys — the same lookup the original modal performs.
#[test]
fn settings_labels_resolve_through_i18n() {
    if !common::gpu_viable() { return; }
    let shared = ShellShared::new();
    let app = build_test_app(shared);
    let config = HeadlessStepperConfig::default().size(960.0, 600.0).scale(1.0);
    let Ok(mut stepper) = app.headless_stepper(config) else { return };
    let state = stepper.state();
    for section in [
        SettingsSection::Appearance,
        SettingsSection::Lyrics,
        SettingsSection::Graphics,
        SettingsSection::Playback,
    ] {
        let resolved = state.i18n.t(section.label_key());
        assert_ne!(resolved, section.label_key(), "{} must resolve, not fall through to the key", section.label_key());
        assert!(!resolved.is_empty());
    }
    for key in [
        "options.obsBrowserSource",
        "options.obsBrowserSourceAddress",
        "options.regenerateObsBrowserSourceToken",
        "options.obsBrowserSourceClients",
        "options.obsKeepMainWindowAnimation",
        "options.obsBrowserSourceGuideTitle",
        "options.obsBrowserSourceGuideStep6",
    ] {
        assert_ne!(state.i18n.t(key), key, "{key} must resolve");
    }
    // The fallback chain mirrors the original: unknown keys return the key.
    assert_eq!(state.i18n.t("no.such.key"), "no.such.key");
}

#[test]
fn hifi_settings_confirmation_and_device_labels_follow_upstream() {
    let mut state = folia_app_rune::state::AppState::new(ShellShared::new());
    state.settings.hifi.volume_confirmed = false;
    state.request_hifi_enabled(true);
    assert!(state.hifi_volume_confirm_open);
    assert!(!state.settings.hifi.enabled);
    state.cancel_hifi_volume_confirm();
    assert!(!state.settings.hifi.enabled);
    state.request_hifi_enabled(true);
    state.confirm_hifi_volume();
    assert!(state.settings.hifi.enabled);
    assert!(state.settings.hifi.volume_confirmed);
    assert!(!state.hifi_volume_confirm_open);

    state.set_hifi_audio_device("wasapi/dev".to_owned(), "DAC".to_owned());
    assert_eq!(state.settings.hifi.audio_device, "wasapi/dev");
    assert_eq!(state.settings.hifi.audio_device_label, "DAC");
    state.set_hifi_audio_device(String::new(), "ignored".to_owned());
    assert_eq!(state.settings.hifi.audio_device, "auto");
    assert!(state.settings.hifi.audio_device_label.is_empty());

    state.set_hifi_mpv_path(Some("  ".to_owned()));
    assert!(state.settings.hifi.mpv_path.is_empty());
    state.set_hifi_mpv_path(Some("C:/mpv/mpv.exe".to_owned()));
    assert_eq!(state.settings.hifi.mpv_path, "C:/mpv/mpv.exe");
}
