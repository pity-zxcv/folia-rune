//! Format detection regression fixtures, verified against upstream
//! formatDetection.ts detectTimedLyricFormat running under node/jiti.
//! Detection shapes in upstream: enhanced needs `<mm:ss.xx>` with EXACTLY
//! two-digit minutes or inline `[ts]text[ts]` with text between; VTT needs
//! the header or a real timing line (a bare `-->` in lyric text is not
//! enough); TTML needs the root element plus a namespace/agent/role marker.

use folia_lyrics::Format;

fn rust_name(format: Format) -> &'static str {
    match format {
        Format::Lrc => "lrc",
        Format::EnhancedLrc => "enhanced-lrc",
        Format::Vtt => "vtt",
        Format::Ttml => "ttml",
        Format::Yrc => "yrc",
        Format::Qrc => "qrc",
        Format::Krc => "krc",
    }
}

#[test]
fn detection_matches_upstream() {
    let expected: serde_json::Value = serde_json::from_str(
        &std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/detect_expected.json")).unwrap(),
    )
    .unwrap();
    let mut checked = 0;
    for (name, upstream) in expected.as_object().unwrap() {
        let path = format!("{}/tests/fixtures/detect_{}.txt", env!("CARGO_MANIFEST_DIR"), name);
        let content = std::fs::read_to_string(path).unwrap();
        // Upstream detection runs on content.trim() after stripping the BOM;
        // rust Format::detect does the same internally.
        let detected = Format::detect(&content);
        assert_eq!(
            rust_name(detected),
            upstream.as_str().unwrap(),
            "{name}: rust {:?} vs upstream {}",
            detected,
            upstream
        );
        checked += 1;
    }
    assert!(checked >= 10, "all upstream cases covered");
}
