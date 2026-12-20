use folia_obs::{
    OBS_SPECTRUM_BIN_LIMIT, ObsBrowserSourceConfigPublicationTracker,
    build_legacy_obs_browser_source_background_config, build_obs_browser_source_clock,
    build_obs_browser_source_config_signature, downsample_obs_spectrum, encode_obs_data_url,
    is_obs_browser_source_blob_cover_url, resolve_main_window_visualizer_mode, resolve_obs_browser_source_clock_time,
    resolve_obs_browser_source_cover_url, resolve_obs_browser_source_image_asset,
    resolve_obs_browser_source_image_assets, resolve_published_obs_cover_url,
};
use serde_json::Value;

fn fixture() -> Value {
    serde_json::from_str(include_str!("fixtures/obs-browser-source-fixture.json")).unwrap()
}

fn bytes(value: &Value) -> Vec<u8> {
    value.as_array().unwrap().iter().map(|entry| entry.as_u64().unwrap() as u8).collect()
}

#[test]
fn upstream_generated_browser_source_fixture_matches() {
    let fixture = fixture();
    let inputs = &fixture["inputs"];
    let outputs = &fixture["outputs"];

    assert_eq!(OBS_SPECTRUM_BIN_LIMIT, outputs["spectrumLimit"].as_u64().unwrap() as usize);
    assert_eq!(build_obs_browser_source_config_signature(&inputs["baseConfig"]), outputs["signatureBase"]);
    assert_eq!(build_obs_browser_source_config_signature(&inputs["reorderedConfig"]), outputs["signatureReordered"]);
    assert_eq!(build_obs_browser_source_config_signature(&inputs["changedConfig"]), outputs["signatureChanged"]);
    assert_eq!(build_obs_browser_source_config_signature(&inputs["specialConfig"]), outputs["signatureSpecial"]);
    assert_eq!(build_obs_browser_source_config_signature(&inputs["longStringConfig"]), outputs["signatureLongString"]);

    let mut tracker = ObsBrowserSourceConfigPublicationTracker::default();
    let mut steps = Vec::new();
    let first = tracker.prepare(true, inputs["baseConfig"].clone()).unwrap();
    steps.push(format!("prepare:{}", first.signature));
    steps.push(format!("again:{}", tracker.prepare(true, inputs["reorderedConfig"].clone()).is_none()));
    tracker.mark_published(&first.signature);
    let mut updated = inputs["baseConfig"].clone();
    updated["updatedAt"] = Value::from(999);
    steps.push(format!("afterPublish:{}", tracker.prepare(true, updated).is_none()));
    let changed = tracker.prepare(true, inputs["changedConfig"].clone()).unwrap();
    steps.push(format!("changed:{}", changed.signature));
    tracker.mark_failed(&changed.signature);
    steps.push(format!(
        "retry:{}",
        tracker
            .prepare(true, inputs["changedConfig"].clone())
            .map(|entry| entry.signature)
            .unwrap_or_else(|| "null".into())
    ));
    steps.push(format!("disabled:{}", tracker.prepare(false, inputs["changedConfig"].clone()).is_none()));
    steps.push(format!(
        "afterReset:{}",
        tracker
            .prepare(true, inputs["baseConfig"].clone())
            .map(|entry| entry.signature)
            .unwrap_or_else(|| "null".into())
    ));
    assert_eq!(Value::from(steps), outputs["trackerSteps"]);

    assert_eq!(build_legacy_obs_browser_source_background_config(&inputs["background"]), outputs["legacy"]);
    let built_clock = build_obs_browser_source_clock(&inputs["clock"], inputs["clipStartMs"].as_f64().unwrap());
    assert_eq!(built_clock, outputs["builtClock"]);
    assert_eq!(
        resolve_obs_browser_source_clock_time(Some(&built_clock), 3000.0),
        outputs["clockPlaying"].as_f64().unwrap()
    );
    let mut paused = built_clock.clone();
    paused["playerState"] = Value::from("PAUSED");
    assert_eq!(resolve_obs_browser_source_clock_time(Some(&paused), 3000.0), outputs["clockPaused"].as_f64().unwrap());
    assert_eq!(
        resolve_obs_browser_source_clock_time(Some(&built_clock), 30000.0),
        outputs["clockBeyondDuration"].as_f64().unwrap()
    );
    let mut zero_duration = built_clock.clone();
    zero_duration["duration"] = Value::from(0);
    assert_eq!(
        resolve_obs_browser_source_clock_time(Some(&zero_duration), 3000.0),
        outputs["clockZeroDuration"].as_f64().unwrap()
    );
    assert_eq!(resolve_obs_browser_source_clock_time(None, 3000.0), outputs["clockNull"].as_f64().unwrap());

    assert_eq!(resolve_main_window_visualizer_mode("monet", true, false), outputs["mainModeObs"].as_str().unwrap());
    assert_eq!(resolve_main_window_visualizer_mode("monet", true, true), outputs["mainModeKeep"].as_str().unwrap());
    assert_eq!(resolve_main_window_visualizer_mode("monet", false, false), outputs["mainModeNoObs"].as_str().unwrap());

    assert!(downsample_obs_spectrum(&[], 256).is_empty());
    assert_eq!(downsample_obs_spectrum(&bytes(&inputs["spectrumSmall"]), 256), bytes(&outputs["spectrumSmall"]));
    assert_eq!(downsample_obs_spectrum(&bytes(&inputs["spectrum1024"]), 256), bytes(&outputs["spectrumDownsampled"]));
    assert_eq!(downsample_obs_spectrum(&bytes(&inputs["spectrumLimit4Input"]), 4), bytes(&outputs["spectrumLimit4"]));

    assert!(is_obs_browser_source_blob_cover_url(Some("blob:cover")));
    assert!(!is_obs_browser_source_blob_cover_url(Some("https://cover")));
    assert_eq!(
        resolve_published_obs_cover_url(Some("https://cover"), None, None).as_deref(),
        outputs["publishedPlain"].as_str()
    );
    assert_eq!(resolve_published_obs_cover_url(Some("blob:cover"), None, None), None);
    assert_eq!(
        resolve_published_obs_cover_url(Some("blob:cover"), Some("blob:cover"), Some("data:inline")).as_deref(),
        outputs["publishedBlobMatch"].as_str()
    );
    assert_eq!(resolve_published_obs_cover_url(Some("blob:cover"), Some("blob:old"), Some("data:inline")), None);

    let blob_bytes = bytes(&inputs["blobBytes"]);
    let data_url = encode_obs_data_url("image/png", &blob_bytes);
    assert_eq!(data_url, "data:image/png;base64,AQID+g==");
    assert_eq!(resolve_obs_browser_source_cover_url(Some("https://cover"), None).as_deref(), Some("https://cover"));
    assert_eq!(
        resolve_obs_browser_source_cover_url(Some("blob:image"), Some(&data_url)).as_deref(),
        Some(data_url.as_str())
    );

    let image = resolve_obs_browser_source_image_asset(&inputs["imageAsset"], Some(&data_url));
    let mut expected_image = inputs["imageAsset"].clone();
    expected_image["url"] = Value::from(data_url.clone());
    assert_eq!(image, expected_image);
    let images =
        resolve_obs_browser_source_image_assets(Some(std::slice::from_ref(&inputs["imageAsset"])), &[Some(data_url)]);
    assert_eq!(images, vec![expected_image]);
}
