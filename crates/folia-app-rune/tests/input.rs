//! Synthetic input validation: real pointer events drive the UI — no
//! state-method shortcuts. This is the headless input path for every later
//! screen port: `stepper.runtime_mut()` exposes rune's public
//! pointer/keyboard injection plus key-based element lookup.


mod common;
use std::sync::Mutex;

use folia_app_rune::build_test_app;
use folia_app_rune::settings_ui::SettingsSection;
use folia_shell_rune::shared::ShellShared;
use folia_store::ThemeMode;
use rune::tooling::HeadlessStepperConfig;

static GPU: Mutex<()> = Mutex::new(());

fn click(stepper: &mut rune::tooling::HeadlessStepper<folia_app_rune::state::AppState>, key: &str) {
    // Overlays slide/fade in; Runtime::click settles their transitions and
    // clicks the visible centre rather than a stale pre-animation point.
    assert!(stepper.runtime().find(key).is_some(), "element {key} must exist in the tree");
    stepper.runtime_mut().click(key);
}

/// Click a settings nav row, scrolling the nav until the row is inside
/// the viewport — the seventeen-row list overflows the panel, so lower
/// sections need a wheel first, exactly as for a user.
fn click_nav(stepper: &mut rune::tooling::HeadlessStepper<folia_app_rune::state::AppState>, section: &str) {
    let key = format!("settings_nav_{section}");
    for _ in 0..8 {
        match stepper.runtime().find(&key) {
            Some((_, y)) if (30.0..560.0).contains(&y) => break,
            Some((x, y)) if y >= 560.0 => {
                stepper.runtime_mut().wheel(x.max(200.0), 300.0, -240.0);
                stepper.step_frame().expect("wheel frame");
            }
            Some((x, _)) => {
                stepper.runtime_mut().wheel(x.max(200.0), 300.0, 240.0);
                stepper.step_frame().expect("wheel frame");
            }
            None => break,
        }
    }
    click(stepper, &key);
}

#[test]
fn pointer_clicks_drive_the_settings_overlay() {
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

    // Two frames so the tree commits and `find` can resolve keys.
    stepper.step_frame().expect("warmup");
    stepper.step_frame().expect("warmup");

    // Click the gear: the overlay opens without any state-method shortcut.
    assert!(stepper.state().settings_open.is_none());
    click(&mut stepper, "settings_gear");
    stepper.step_frame().expect("open frame");
    assert_eq!(
        stepper.state().settings_open,
        Some(SettingsSection::Appearance),
        "clicking the gear must open the overlay through the real press path"
    );

    // Click the Light chip: the theme mutation lands through the handler.
    stepper.step_frame().expect("settle frame");
    click(&mut stepper, "appearance_theme_light");
    stepper.step_frame().expect("theme frame");
    assert_eq!(stepper.state().settings.appearance.theme, ThemeMode::Light);
    assert_eq!(stepper.state().config.theme, folia_core::Theme::DAYLIGHT);

    // Nav click switches sections; crucially it must NOT close the overlay —
    // the panel claim swallows the press before the backdrop's close.
    click_nav(&mut stepper, "graphics");
    stepper.step_frame().expect("nav frame");
    assert_eq!(stepper.state().settings_open, Some(SettingsSection::Graphics));

    // A click on empty desktop (outside the panel, on the backdrop) closes.
    stepper.runtime_mut().pointer_move(20.0, 590.0);
    stepper.runtime_mut().pointer_down(20.0, 590.0);
    stepper.runtime_mut().pointer_up(20.0, 590.0);
    stepper.step_frame().expect("close frame");
    assert_eq!(stepper.state().settings_open, None, "backdrop click must close the overlay");
}



/// The quick theme editor's footer must remain inside the fixed sheet: the
/// upstream footer wraps, while one unwrapped rune row pushed Cancel/Apply
/// beyond the dialog's hit-testable width. Cancel and Escape both close it.
#[test]
fn theme_editor_actions_stay_inside_and_close() {
    if !common::gpu_viable() { return; }
    let _guard = GPU.lock().unwrap_or_else(|e| e.into_inner());
    let shared = ShellShared::new();
    let app = build_test_app(shared);
    let config = HeadlessStepperConfig::default().size(1280.0, 800.0).scale(1.0);
    let mut stepper = match app.headless_stepper(config) {
        Ok(s) => s,
        Err(e) => {
            eprintln!("headless stepper unavailable (no GPU?): {e}");
            return;
        }
    };

    stepper.step_frame().expect("warmup");
    stepper.update(|s, _tx| s.theme_editor_open_with(Some(folia_app_rune::state::ThemeEditorKind::Ai)));
    stepper.step_frame().expect("editor frame");
    stepper.step_frame().expect("settle frame");

    let dialog = stepper.runtime().presented("theme_editor_dialog").expect("theme editor dialog").0;
    let cancel = stepper.runtime().presented("te_cancel").expect("cancel button").0;
    assert!(
        cancel[0] >= dialog[0] && cancel[0] + cancel[2] <= dialog[0] + dialog[2] + 0.5,
        "cancel must stay inside the dialog horizontally: dialog={dialog:?} cancel={cancel:?}"
    );

    click(&mut stepper, "te_cancel");
    stepper.step_frame().expect("cancel frame");
    assert!(!stepper.state().theme_editor_open, "clicking Cancel must close the editor");

    // Opened from settings, the editor is above the settings sheet upstream
    // (both are z-200 Sheets; ThemeQuickEditorHost mounts later). Its Cancel
    // button must receive the click even though the sheets overlap.
    stepper.update(|s, _tx| {
        s.settings_open = Some(SettingsSection::Appearance);
        s.theme_editor_open_with(Some(folia_app_rune::state::ThemeEditorKind::Ai));
    });
    stepper.step_frame().expect("settings editor frame");
    stepper.step_frame().expect("settings editor settle");
    click(&mut stepper, "te_cancel");
    stepper.step_frame().expect("settings cancel frame");
    assert!(!stepper.state().theme_editor_open, "Cancel must hit the editor above settings");
    stepper.update(|s, _tx| s.settings_open = None);

    // Overlapping upstream z-200 Sheets unwind top-down: Escape first closes
    // the quick editor, and only the next Escape reaches the settings sheet.
    stepper.update(|s, _tx| {
        s.settings_open = Some(SettingsSection::Appearance);
        s.theme_editor_open_with(Some(folia_app_rune::state::ThemeEditorKind::Ai));
    });
    stepper.step_frame().expect("stacked escape frame");
    stepper.runtime_mut().key(rune::KeyEvent { key: rune::Key::Escape, mods: rune::Mods::default() });
    stepper.step_frame().expect("editor escape frame");
    assert!(!stepper.state().theme_editor_open, "first Escape must close the editor");
    assert!(stepper.state().settings_open.is_some(), "first Escape must leave settings open");
    stepper.runtime_mut().key(rune::KeyEvent { key: rune::Key::Escape, mods: rune::Mods::default() });
    stepper.step_frame().expect("settings escape frame");
    assert!(stepper.state().settings_open.is_none(), "second Escape must close settings");
}

/// Drag gestures on the custom slider widget: press jumps to position,
/// movement writes continuously, release commits — the iced slider
/// semantics the settings port depends on.
#[test]
fn pointer_drag_drives_the_workbench_slider() {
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

    stepper.step_frame().expect("warmup");
    stepper.update(|s, _tx| s.open_workbench());
    stepper.step_frame().expect("workbench frame");
    stepper.step_frame().expect("settle frame");

    // The first slider the style's manifest exposes, so the test follows the
    // real tuning table rather than hardcoding keys.
    let style = stepper.state().config.style;
    let manifest = style.manifest();
    let Some((item_key, min, max, step)) = manifest.items().find_map(|item| match item {
        folia_visualizer::Item::Slider { key, min, max, step, .. } => Some((key, min, max, step)),
        _ => None,
    }) else {
        eprintln!("style {style:?} exposes no slider items; nothing to validate");
        return;
    };
    let key = format!("wb_slider_{item_key}");
    let (cx, cy) = stepper
        .runtime()
        .find(&key)
        .unwrap_or_else(|| panic!("slider {key} must exist in the tree"));
    // Element width: the widget is w_full inside a 160pt container. Use the
    // runtime-reported position and drag relative to it — press at the left
    // edge sets min, drag to the right edge sets max.
    let width = 160.0_f32;
    let left = cx - width / 2.0;
    let right = cx + width / 2.0;

    // Press near the left edge: value jumps close to min immediately.
    stepper.runtime_mut().pointer_move(left + 1.0, cy);
    stepper.runtime_mut().pointer_down(left + 1.0, cy);
    stepper.step_frame().expect("down frame");
    let after_down = stepper.state().config.tuning.number(manifest, item_key);
    assert!(
        (after_down - min).abs() <= step.max((max - min) * 0.05) + f32::EPSILON,
        "press near left edge must jump the value near min {min}, got {after_down}"
    );

    // Drag to the right edge: continuous change during movement.
    stepper.runtime_mut().pointer_move(right - 1.0, cy);
    stepper.step_frame().expect("move frame");
    let after_move = stepper.state().config.tuning.number(manifest, item_key);
    assert!(
        (after_move - max).abs() <= step.max((max - min) * 0.05) + f32::EPSILON,
        "drag near right edge must move the value near max {max}, got {after_move}"
    );

    // Release: the commit fires through the same write path; the value is
    // step-snapped and persisted (write-through validated in workbench.rs).
    stepper.runtime_mut().pointer_up(right - 1.0, cy);
    stepper.step_frame().expect("up frame");
    let after_up = stepper.state().config.tuning.number(manifest, item_key);
    let snapped = min + ((after_up - min) / step).round() * step;
    assert!(
        (after_up - snapped).abs() < 1e-4,
        "released value must be step-snapped (step {step}): {after_up}"
    );
}


/// The Lyrics and Playback sections: toggles flip through real clicks,
/// chip selects commit, and the timeline-offset slider drags to a snapped
/// value — all through the same input path a user takes.
#[test]
fn lyrics_and_playback_sections_take_real_input() {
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

    stepper.step_frame().expect("warmup");
    stepper.step_frame().expect("warmup");

    // Open straight on the Lyrics section through the gear then the nav.
    click(&mut stepper, "settings_gear");
    stepper.step_frame().expect("open");
    click_nav(&mut stepper, "lyrics");
    stepper.step_frame().expect("lyrics page");
    stepper.step_frame().expect("settle");

    // Toggle: auto_use_best_lyric defaults on; one click flips it off.
    assert!(stepper.state().settings.lyrics.auto_use_best_lyric);
    click(&mut stepper, "lyrics_auto_best");
    stepper.step_frame().expect("toggle frame");
    assert!(!stepper.state().settings.lyrics.auto_use_best_lyric, "toggle click must flip the domain");

    // Chip select: online priority.
    click(&mut stepper, "lyrics_priority_online");
    stepper.step_frame().expect("chip frame");
    assert_eq!(
        stepper.state().settings.lyrics.local_priority,
        folia_store::LocalLyricsPriority::Online
    );

    // Slider drag: grab the offset slider left-of-center — a negative
    // offset, snapped to 10ms steps.
    let (cx, cy) = stepper.runtime().find("lyrics_offset_slider").expect("offset slider");
    stepper.runtime_mut().pointer_move(cx - 30.0, cy);
    stepper.runtime_mut().pointer_down(cx - 30.0, cy);
    stepper.step_frame().expect("down");
    stepper.runtime_mut().pointer_move(cx - 40.0, cy);
    stepper.step_frame().expect("drag");
    stepper.runtime_mut().pointer_up(cx - 40.0, cy);
    stepper.step_frame().expect("up");
    let offset = stepper.state().settings.lyrics.global_timeline_offset_ms;
    assert!(offset < 0, "dragging left of center must give a negative offset, got {offset}");
    assert_eq!(offset % 10, 0, "offset must be snapped to 10ms steps: {offset}");

    // Playback section: volume slider center-press is ~0.5, fade toggle flips.
    click_nav(&mut stepper, "playback");
    stepper.step_frame().expect("playback page");
    stepper.step_frame().expect("settle");
    assert!(stepper.state().settings.playback.playback_fade_enabled);
    click(&mut stepper, "playback_fade");
    stepper.step_frame().expect("fade frame");
    assert!(!stepper.state().settings.playback.playback_fade_enabled);

    let (cx, cy) = stepper.runtime().find("playback_volume_slider").expect("volume slider");
    stepper.runtime_mut().pointer_move(cx, cy);
    stepper.runtime_mut().pointer_down(cx, cy);
    stepper.step_frame().expect("vol down");
    stepper.runtime_mut().pointer_up(cx, cy);
    stepper.step_frame().expect("vol up");
    let volume = stepper.state().settings.playback.volume;
    assert!(
        (volume - 0.5).abs() < 0.08,
        "pressing the volume slider's center must land near 0.5, got {volume}"
    );
}

/// General/Desktop sections: language chips re-resolve the live i18n table
/// (labels re-render translated next frame) and desktop toggles write
/// through — all via real clicks.
#[test]
fn general_language_switch_retranslates_live() {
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

    stepper.step_frame().expect("warmup");
    stepper.step_frame().expect("warmup");
    click(&mut stepper, "settings_gear");
    stepper.step_frame().expect("open");
    click_nav(&mut stepper, "general");
    stepper.step_frame().expect("general page");
    stepper.step_frame().expect("settle");

    click(&mut stepper, "general_language_ja");
    stepper.step_frame().expect("language frame");
    assert_eq!(
        stepper.state().settings.general.language,
        folia_core::LanguagePreference::Fixed(folia_core::Language::Ja)
    );
    // The live i18n table re-resolved: a known key renders Japanese.
    let label = stepper.state().i18n.t("options.settingsPageAppearance").to_owned();
    assert!(!label.is_empty() && label != "options.settingsPageAppearance");

    // Proxy mode chips.
    click(&mut stepper, "general_proxy_off");
    stepper.step_frame().expect("proxy frame");
    assert_eq!(stepper.state().settings.network.proxy_mode, folia_store::ProxyMode::Off);

    // Desktop toggles.
    click_nav(&mut stepper, "desktop");
    stepper.step_frame().expect("desktop page");
    stepper.step_frame().expect("settle");
    assert!(!stepper.state().settings.desktop.minimize_to_tray);
    click(&mut stepper, "desktop_minimize_tray");
    stepper.step_frame().expect("tray frame");
    assert!(stepper.state().settings.desktop.minimize_to_tray);
}

fn type_text(stepper: &mut rune::tooling::HeadlessStepper<folia_app_rune::state::AppState>, text: &str) {
    stepper.runtime_mut().key(rune::KeyEvent {
        key: rune::Key::Text(text.to_owned()),
        mods: rune::Mods::default(),
    });
}

/// Text-input rows: clicking focuses, typing writes through to the domain
/// per keystroke (the iced shell's live text_input semantics), and IME
/// preedit/commit flows land in the same text — the semantics proxy URLs,
/// AI endpoints and the lyric filter all depend on.
#[test]
fn text_inputs_write_through_per_keystroke() {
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

    stepper.step_frame().expect("warmup");
    stepper.step_frame().expect("warmup");
    click(&mut stepper, "settings_gear");
    stepper.step_frame().expect("open");
    click_nav(&mut stepper, "general");
    stepper.step_frame().expect("general page");
    stepper.step_frame().expect("settle");

    // Focus the proxy URL field with a real click, then type.
    click(&mut stepper, "general_proxy_url_input");
    stepper.step_frame().expect("focus frame");
    assert!(stepper.state().edits.proxy_url.focused, "click must focus the field");

    type_text(&mut stepper, "http://127.0.0.1:7890");
    stepper.step_frame().expect("type frame");
    assert_eq!(
        stepper.state().settings.network.custom_proxy_url, "http://127.0.0.1:7890",
        "per-keystroke write-through must land the typed text in the domain"
    );

    // Backspace edits flow the same path.
    stepper.runtime_mut().key(rune::KeyEvent { key: rune::Key::Backspace, mods: rune::Mods::default() });
    stepper.step_frame().expect("backspace frame");
    assert_eq!(stepper.state().settings.network.custom_proxy_url, "http://127.0.0.1:789");

    // IME: preedit does not commit text (composition in progress), the
    // commit replaces it — the Japanese/Chinese input path the production
    // app depends on.
    stepper.runtime_mut().ime(rune::Ime::Preedit("あい".to_owned(), None, Vec::new()));
    stepper.step_frame().expect("preedit frame");
    let during = stepper.state().settings.network.custom_proxy_url.clone();
    stepper.runtime_mut().ime(rune::Ime::Commit("愛".to_owned()));
    stepper.step_frame().expect("commit frame");
    let after = stepper.state().settings.network.custom_proxy_url.clone();
    assert!(
        after.ends_with('愛') && after.len() == during.len() + '愛'.len_utf8(),
        "ime commit must append exactly the committed text: during={during:?} after={after:?}"
    );

    // AI endpoint input: same wiring, second field.
    click_nav(&mut stepper, "ai");
    stepper.step_frame().expect("ai page");
    stepper.step_frame().expect("settle");
    click(&mut stepper, "ai_model_input");
    stepper.step_frame().expect("focus frame");
    // Select-all then replace: Ctrl+A semantics come from rune's input system.
    stepper.runtime_mut().key(rune::KeyEvent {
        key: rune::Key::Command('a'),
        mods: rune::Mods { cmd: true, ..Default::default() },
    });
    stepper.step_frame().expect("select all frame");
    type_text(&mut stepper, "gemini-test");
    stepper.step_frame().expect("replace frame");
    assert_eq!(
        stepper.state().settings.ai.model, "gemini-test",
        "select-all + type must replace the field content, got {:?}",
        stepper.state().settings.ai.model
    );
}

/// Hotkey capture: clicking a binding row enters capture, the next key
/// combination writes through in the original's `shift+alt+KeyP` format,
/// conflicts stay in capture showing the error, Escape cancels.
#[test]
fn hotkey_capture_grabs_combinations() {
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

    stepper.step_frame().expect("warmup");
    stepper.step_frame().expect("warmup");
    click(&mut stepper, "settings_gear");
    stepper.step_frame().expect("open");
    click_nav(&mut stepper, "shortcuts");
    stepper.step_frame().expect("shortcuts page");
    stepper.step_frame().expect("settle");

    // Default bindings ship as shift+alt+Key* per the store schema.
    assert_eq!(stepper.state().settings.desktop.hotkeys.play_pause, "shift+alt+KeyP");

    // Click the recognize row (empty by default) and press shift+alt+R.
    click(&mut stepper, "hotkey_cap_recognize");
    stepper.step_frame().expect("capture frame");
    assert_eq!(
        stepper.state().capturing_hotkey,
        Some(folia_app_rune::state::HotkeyAction::Recognize),
        "clicking the row must enter capture"
    );
    stepper.runtime_mut().key(rune::KeyEvent {
        key: rune::Key::Text("r".to_owned()),
        mods: rune::Mods { shift: true, alt: true, ..Default::default() },
    });
    stepper.step_frame().expect("key frame");
    assert_eq!(stepper.state().settings.desktop.hotkeys.recognize, "shift+alt+KeyR");
    assert_eq!(stepper.state().capturing_hotkey, None, "capture ends on a successful grab");

    // Conflict: grabbing shift+alt+KeyP (play-pause's binding) for recognize
    // stays in capture with the error.
    click(&mut stepper, "hotkey_cap_recognize");
    stepper.step_frame().expect("capture frame");
    stepper.runtime_mut().key(rune::KeyEvent {
        key: rune::Key::Text("p".to_owned()),
        mods: rune::Mods { shift: true, alt: true, ..Default::default() },
    });
    stepper.step_frame().expect("conflict frame");
    assert_eq!(stepper.state().capturing_hotkey, Some(folia_app_rune::state::HotkeyAction::Recognize));
    assert_eq!(stepper.state().hotkey_capture_error.as_deref(), Some("conflict"));

    // Escape cancels without writing.
    let before = stepper.state().settings.desktop.hotkeys.recognize.clone();
    stepper.runtime_mut().key(rune::KeyEvent { key: rune::Key::Escape, mods: rune::Mods::default() });
    stepper.step_frame().expect("escape frame");
    assert_eq!(stepper.state().capturing_hotkey, None);
    assert_eq!(stepper.state().settings.desktop.hotkeys.recognize, before);
}

/// Every one of the seventeen sections renders its ported page — the
/// completion sweep for the settings overlay port. Also validates the
/// Player section's drag-waiting slider and a Graphics toggle through
/// real input.
#[test]
fn all_seventeen_sections_render() {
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

    stepper.step_frame().expect("warmup");
    stepper.step_frame().expect("warmup");
    click(&mut stepper, "settings_gear");
    stepper.step_frame().expect("open");

    // The nav scrolls (seventeen rows overflow the panel): click each row
    // where it is shown, scrolling down as the list runs out. Rows that
    // are clipped out of the viewport can't take a real click — as for a
    // user — so the sweep wheels the nav like a user would.
    let sections = [
        "remote", "appearance", "player", "home", "playback", "lyrics", "desktop", "mods", "general", "shortcuts",
        "integration", "storage", "graphics", "developer", "sources", "ai", "about",
    ];
    for section in sections {
        // Scroll the nav until the row is inside the viewport (or give up
        // after a few wheel steps — a missing row fails on the click).
        for _ in 0..8 {
            match stepper.runtime().find(&format!("settings_nav_{section}")) {
                Some((x, y)) if y < 560.0 && y > 30.0 => {
                    let _ = (x, y);
                    break;
                }
                Some((x, y)) if y >= 560.0 => {
                    stepper.runtime_mut().wheel(x.max(200.0), 300.0, -240.0);
                    stepper.step_frame().expect("wheel frame");
                }
                Some((x, _)) => {
                    stepper.runtime_mut().wheel(x.max(200.0), 300.0, 240.0);
                    stepper.step_frame().expect("wheel frame");
                }
                None => break,
            }
        }
        click(&mut stepper, &format!("settings_nav_{section}"));
        stepper.step_frame().expect("section frame");
        assert!(
            stepper.runtime().find(&format!("settings_page_{section}")).is_some(),
            "section {section} must render its page"
        );
    }

    // Graphics: a toggle flips through a real click.
    click_nav(&mut stepper, "graphics");
    stepper.step_frame().expect("graphics");
    stepper.step_frame().expect("settle");
    assert!(!stepper.state().settings.graphics.static_mode);
    click(&mut stepper, "graphics_static_mode");
    stepper.step_frame().expect("toggle");
    assert!(stepper.state().settings.graphics.static_mode);

    // Player: the bottom-bar offset slider drags with step-1 snapping.
    click_nav(&mut stepper, "player");
    stepper.step_frame().expect("player");
    stepper.step_frame().expect("settle");
    let (cx, cy) = stepper.runtime().find("player_bar_offset_slider").expect("bar offset slider");
    stepper.runtime_mut().pointer_move(cx, cy);
    stepper.runtime_mut().pointer_down(cx, cy);
    stepper.step_frame().expect("down");
    stepper.runtime_mut().pointer_up(cx, cy);
    stepper.step_frame().expect("up");
    let offset = stepper.state().settings.player.bottom_bar_offset;
    assert!(
        offset >= folia_store::BOTTOM_BAR_BASE && offset.fract().abs() < 0.001,
        "bar offset must stay clamped and step-snapped: {offset}"
    );

    // Storage: upstream's cache limit control is a discrete chip select;
    // clicking the 20GB chip writes the byte value.
    click_nav(&mut stepper, "storage");
    stepper.step_frame().expect("storage");
    stepper.step_frame().expect("settle");
    click(&mut stepper, "storage_cache_limit_20");
    stepper.step_frame().expect("cache-limit frame");
    let limit = stepper.state().settings.storage.media_cache_limit_bytes;
    assert_eq!(limit, Some(20_000_000_000), "20GB chip must write the 20GB cap: {limit:?}");
}

/// The scratchpad edge combines click-to-open with long-press/slop dragging.
/// rune still emits Drag::Down/Up around a zero-travel click, so the drawer
/// must open unless upstream's 260ms/14px drag gate was actually crossed.
#[test]
fn scratchpad_edge_plain_click_opens_drawer() {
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

    stepper.step_frame().expect("warmup");
    stepper.step_frame().expect("warmup");
    assert!(!stepper.state().scratchpad_open);
    click(&mut stepper, "scratchpad_edge");
    stepper.step_frame().expect("click frame");
    assert!(stepper.state().scratchpad_open, "plain edge click must open the scratchpad drawer");
}

/// Navigation surfaces must pin over the window. `el` flows non-absolute
/// siblings horizontally; an un-pinned lattice is painted one viewport to
/// the right even though its keys exist in the layout tree.
#[test]
fn lattice_surface_is_pinned_over_the_window() {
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

    stepper.step_frame().expect("warmup");
    stepper.update(|s, _tx| s.open_lattice());
    stepper.step_frame().expect("lattice frame");
    let (lx, _) = stepper.runtime().find("lattice").expect("lattice surface");
    assert!(lx < 960.0, "lattice centre must be inside the window, got x={lx}");
    let (fx, _) = stepper.runtime().find("lattice_field").expect("lattice field");
    assert!(fx < 960.0, "lattice field centre must be inside the window, got x={fx}");
    let (tx, _) = stepper.runtime().find("wall_tools_button").expect("wall tools button");
    assert!(tx < 960.0, "wall tools centre must be inside the window, got x={tx}");
}
