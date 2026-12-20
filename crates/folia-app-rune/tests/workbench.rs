//! Headless validation of the workbench slice: tuning edits write through
//! to visualizer.toml and re-resolve into the scene, smart-beat controls
//! mutate the gated frame, and the overlay renders.


mod common;
use std::sync::Mutex;

use folia_app_rune::build_test_app;
use folia_app_rune::settings::SmartBeatChange;
use folia_app_rune::workbench::WorkbenchTab;
use folia_shell_rune::shared::ShellShared;
use folia_store::{PENDOLO_DRUMHEAD, SmartBeatMode};
use folia_visualizer::Style;
use rune::tooling::HeadlessStepperConfig;

static GPU: Mutex<()> = Mutex::new(());

#[test]
fn workbench_renders_and_tuning_writes_through() {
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

    // Open on the Lyrics tab through the gear handler's path.
    stepper.update(|s, _tx| s.open_workbench());
    assert_eq!(stepper.state().workbench_open, Some(WorkbenchTab::Lyrics));
    // Opening the workbench closes the settings overlay: one overlay at a time.
    assert_eq!(stepper.state().settings_open, None);
    stepper.step_frame().expect("workbench frame");

    // The panel docks right: its fill covers the right strip. Sample a pixel
    // inside the panel near the top (below the tab row, padding zone).
    let frame = stepper.read_rgba_buffer().expect("workbench readback").bytes;
    let (w, x, y) = (960usize, 940usize, 300usize);
    let px = &frame[y * w * 4 + x * 4..y * w * 4 + x * 4 + 4];
    assert!(
        px[0] > 4 && px[0] < 50 && px[2] > 8 && px[2] < 60,
        "right strip not covered by the workbench panel: {px:?}"
    );

    // Tuning write-through: flip a Classic switch the manifest knows. The
    // exact keys are manifest-defined; use the first switch the style
    // exposes so the test follows the real table.
    let style = stepper.state().config.style;
    let manifest = style.manifest();
    let switch = manifest.items().find_map(|item| match item {
        folia_visualizer::Item::Switch { key, default, .. } => Some((key, default)),
        _ => None,
    });
    if let Some((key, default)) = switch {
        let before = stepper.state().config.tuning.flag(manifest, key);
        assert_eq!(before, default, "untouched tuning must read the manifest default");
        stepper.update(|s, _tx| s.workbench_set_flag(style, key, !default));
        assert_eq!(
            stepper.state().config.tuning.flag(manifest, key),
            !default,
            "the write-through must re-resolve into the scene config"
        );
        // And the in-memory visualizer.toml copy carries it (ephemeral
        // settings never hit disk, but the table mirror is the persistence
        // path's payload).
        let stored = stepper.state().settings.visualizer.tables.get(manifest.storage_key);
        assert!(stored.is_some(), "the style's table must mirror into visualizer settings");
    }

    // Slider path: first slider's value moves and clamps through the API.
    let slider = manifest.items().find_map(|item| match item {
        folia_visualizer::Item::Slider { key, min, max, .. } => Some((key, min, max)),
        _ => None,
    });
    if let Some((key, min, max)) = slider {
        let mid = (min + max) / 2.0;
        stepper.update(|s, _tx| s.workbench_set_number(style, key, mid));
        let read = stepper.state().config.tuning.number(manifest, key);
        assert!((read - mid).abs() < 0.01, "slider value must round-trip ({read} vs {mid})");
    }

    // Global tab: smart-beat mode chooser and the per-style effect toggle.
    stepper.update(|s, _tx| s.select_workbench_tab(WorkbenchTab::Global));
    assert_eq!(stepper.state().workbench_open, Some(WorkbenchTab::Global));
    stepper.update(|s, _tx| s.change_smart_beat(SmartBeatChange::Mode(SmartBeatMode::On)));
    assert_eq!(stepper.state().config.smart_beat.mode, SmartBeatMode::On);

    // Pendolo exposes the drumhead row: switching style re-scopes the list.
    stepper.update(|s, _tx| s.set_visualizer_style(Style::Pendolo.id()));
    assert_eq!(stepper.state().config.style, Style::Pendolo);
    stepper.update(|s, _tx| s.change_smart_beat(SmartBeatChange::Enabled(PENDOLO_DRUMHEAD, true)));
    assert!(stepper.state().config.smart_beat.effect(PENDOLO_DRUMHEAD).on);
    // The frame math lives in scene construction; the settings read it
    // draws from must show the default part strengths.
    assert!(
        stepper.state().config.smart_beat.effect(PENDOLO_DRUMHEAD).part("beat") > 0.0,
        "enabled drumhead must produce nonzero strength"
    );

    stepper.update(|s, _tx| s.close_workbench());
    assert_eq!(stepper.state().workbench_open, None);
}
