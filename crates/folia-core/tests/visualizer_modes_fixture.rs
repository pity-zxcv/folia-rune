use folia_core::visualizer_modes::{
    BUILTIN_VISUALIZER_BACKGROUND_MODES, BUILTIN_VISUALIZER_MODES, DEFAULT_VISUALIZER_BACKGROUND_MODE,
    DEFAULT_VISUALIZER_MODE, assert_builtin_mode_list, is_builtin_visualizer_background_mode,
    is_builtin_visualizer_mode,
};
use serde::Deserialize;

#[derive(Deserialize)]
struct CheckRow {
    input: String,
    result: bool,
}

#[derive(Deserialize)]
struct AssertRow {
    label: String,
    discovered: Vec<String>,
    declared: Vec<String>,
    error: Option<String>,
}

#[derive(Deserialize)]
struct Fixture {
    #[serde(rename = "builtinModes")]
    builtin_modes: Vec<String>,
    #[serde(rename = "builtinBackgroundModes")]
    builtin_background_modes: Vec<String>,
    #[serde(rename = "defaultMode")]
    default_mode: String,
    #[serde(rename = "defaultBackgroundMode")]
    default_background_mode: String,
    #[serde(rename = "modeChecks")]
    mode_checks: Vec<CheckRow>,
    #[serde(rename = "bgChecks")]
    bg_checks: Vec<CheckRow>,
    #[serde(rename = "assertCases")]
    assert_cases: Vec<AssertRow>,
}

#[test]
fn visualizer_modes_matches_upstream_fixture() {
    let fixture: Fixture = serde_json::from_str(include_str!("visualizerModesFixture.json")).unwrap();

    assert_eq!(
        BUILTIN_VISUALIZER_MODES.iter().map(|s| s.to_string()).collect::<Vec<_>>(),
        fixture.builtin_modes
    );
    assert_eq!(
        BUILTIN_VISUALIZER_BACKGROUND_MODES.iter().map(|s| s.to_string()).collect::<Vec<_>>(),
        fixture.builtin_background_modes
    );
    assert_eq!(DEFAULT_VISUALIZER_MODE, fixture.default_mode);
    assert_eq!(DEFAULT_VISUALIZER_BACKGROUND_MODE, fixture.default_background_mode);

    for row in &fixture.mode_checks {
        assert_eq!(is_builtin_visualizer_mode(&row.input), row.result, "mode({:?})", row.input);
    }
    for row in &fixture.bg_checks {
        assert_eq!(is_builtin_visualizer_background_mode(&row.input), row.result, "bg({:?})", row.input);
    }
    for row in &fixture.assert_cases {
        let disc: Vec<&str> = row.discovered.iter().map(String::as_str).collect();
        let decl: Vec<&str> = row.declared.iter().map(String::as_str).collect();
        let got = assert_builtin_mode_list(&row.label, &disc, &decl).err();
        assert_eq!(got, row.error, "assert({})", row.label);
    }
}
