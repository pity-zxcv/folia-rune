use folia_obs::{
    CurrentObsUrlInput, LastAppliedThemePointer, base_dual_theme, build_current_obs_url, select_effective_export_theme,
};
use serde_json::{Value, json};

fn fixture() -> Value {
    serde_json::from_str(include_str!("fixtures/current-obs-url-fixture.json")).unwrap()
}

fn visual_config() -> Value {
    json!({"visualizerMode":"monet","nested":{"answer":42}})
}

fn input<'a>(
    obs_source: &'a str,
    host: &'a str,
    extra: &'a [(String, String)],
    mode: &'a str,
    daylight: bool,
    transparent: bool,
    effective_theme: Option<Value>,
    base_theme: &'a Value,
    visual_config: &'a Value,
) -> CurrentObsUrlInput<'a> {
    CurrentObsUrlInput {
        obs_source,
        host,
        extra,
        web_obs_theme_mode: mode,
        is_daylight: daylight,
        transparent_player_background: transparent,
        language: "xx",
        effective_theme,
        base_theme,
        animation_intensity: "calm",
        visual_settings_config: visual_config,
        origin: "",
        pathname: "/",
    }
}

#[test]
fn effective_theme_selection_matches_upstream_fixture() {
    let fixture = fixture();
    let custom = json!({"light":{"name":"custom-l"},"dark":{"name":"custom-d"}});
    let ai = json!({"light":{"name":"ai-l"},"dark":{"name":"ai-d"}});
    assert_eq!(
        select_effective_export_theme(LastAppliedThemePointer::Custom, Some(ai.clone()), Some(custom.clone())),
        Some(fixture["effectiveCustom"].clone())
    );
    assert_eq!(
        select_effective_export_theme(LastAppliedThemePointer::Ai, Some(ai), Some(custom)),
        Some(fixture["effectiveAi"].clone())
    );
    assert_eq!(select_effective_export_theme(LastAppliedThemePointer::Default, None, None), None::<Value>);
}

#[test]
fn current_obs_urls_match_upstream_exactly() {
    let fixture = fixture();
    let base = base_dual_theme();
    let visual = visual_config();
    let custom = fixture["effectiveCustom"].clone();
    let empty: [(String, String); 0] = [];

    assert_eq!(
        build_current_obs_url(&input("now-playing", "", &empty, "static", false, false, Some(custom), &base, &visual)),
        fixture["staticCustomUrl"].as_str().unwrap()
    );

    let player_extra = vec![
        ("nxpcPlayer".to_owned(), "album".to_owned()),
        ("nxpcBasis".to_owned(), "cover".to_owned()),
        ("obsTheme".to_owned(), "manual-override".to_owned()),
    ];
    assert_eq!(
        build_current_obs_url(&input(
            "playercap",
            "OBS Host",
            &player_extra,
            "static",
            true,
            true,
            None,
            &base,
            &visual
        )),
        fixture["staticFallbackUrl"].as_str().unwrap()
    );

    assert_eq!(
        build_current_obs_url(&input("now-playing", "", &empty, "ai", false, false, None, &base, &visual)),
        fixture["dynamicAiUrl"].as_str().unwrap()
    );
    assert_eq!(
        build_current_obs_url(&input("now-playing", "", &empty, "builtin", false, false, None, &base, &visual)),
        fixture["dynamicBuiltinUrl"].as_str().unwrap()
    );
}
