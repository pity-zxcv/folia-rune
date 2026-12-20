use folia_appearance::{
    CardPosition, CardViewport, card_position_bounds, clamp_card_point, compress_config, compress_theme,
    decompress_config, decompress_theme, normalize_card_position, normalize_lumiere_tuning,
    normalize_lyric_render_override, normalize_lyric_render_quality, normalize_random_visualizer_modes,
    relative_card_position, resolve_card_point, resolve_lyric_antialias, resolve_lyric_pixel_ratio,
    resolve_lyric_render_quality,
};
use serde_json::{Value, json};

fn fixture() -> Value {
    serde_json::from_str(include_str!("fixtures/appearance-codec-fixtures.json")).unwrap_or(Value::Null)
}

fn rows<'a>(fixture: &'a Value, key: &str) -> &'a [Value] {
    fixture.get(key).and_then(Value::as_array).map(Vec::as_slice).unwrap_or(&[])
}

fn input(row: &Value) -> Value {
    row.get("input").cloned().unwrap_or(Value::Null)
}

/// JavaScript has one numeric type; serde_json distinguishes integer and floating-point storage.
/// Compare the upstream contract numerically rather than by that Rust representation detail.
fn semantic(value: &Value) -> Value {
    match value {
        Value::Number(number) => number.as_f64().map_or(Value::Null, |number| json!(number)),
        Value::Array(values) => Value::Array(values.iter().map(semantic).collect()),
        Value::Object(values) => {
            Value::Object(values.iter().map(|(key, value)| (key.clone(), semantic(value))).collect())
        }
        _ => value.clone(),
    }
}

fn assert_semantic_eq(actual: Value, expected: Value, row: &Value) {
    assert_eq!(semantic(&actual), semantic(&expected), "{row}");
}

#[test]
fn compress_config_matches_upstream_byte_exactly() {
    let fixture = fixture();
    let full = fixture.get("fullConfig").cloned().unwrap_or(Value::Null);
    assert_eq!(compress_config(&full), fixture.get("fullCompressed").and_then(Value::as_str).unwrap_or_default());

    let partial = json!({
        "classicTuning": {},
        "pendoloTuning": {},
        "smartBeat": { "enabled": true },
        "lumiereTuning": {},
        "theme": { "light": {}, "dark": {} },
        "stageTrackPillPosition": { "x": 2, "y": -1 }
    });
    assert_eq!(compress_config(&partial), fixture.get("partialCompressed").and_then(Value::as_str).unwrap_or_default());
}

#[test]
fn decompress_compressed_config_matches_upstream() {
    let fixture = fixture();
    assert_eq!(
        semantic(
            &decompress_config(fixture.get("fullCompressed").and_then(Value::as_str).unwrap_or_default())
                .unwrap_or(Value::Null)
        ),
        semantic(&fixture.get("fullRoundTrip").cloned().unwrap_or(Value::Null))
    );
    assert_eq!(
        semantic(
            &decompress_config(fixture.get("partialCompressed").and_then(Value::as_str).unwrap_or_default())
                .unwrap_or(Value::Null)
        ),
        semantic(&fixture.get("partialRoundTrip").cloned().unwrap_or(Value::Null))
    );
}

#[test]
fn theme_codec_matches_upstream() {
    let fixture = fixture();
    for row in rows(&fixture, "themeCases") {
        let input = input(row);
        let compressed = compress_theme(&input);
        assert_semantic_eq(compressed.clone(), row.get("compressed").cloned().unwrap_or(Value::Null), row);
        assert_semantic_eq(decompress_theme(&compressed), row.get("decompressed").cloned().unwrap_or(Value::Null), row);
        let direct_input = if input.get("n").is_some() { compressed.clone() } else { input.clone() };
        assert_semantic_eq(
            decompress_theme(&direct_input),
            row.get("directDecompressed").cloned().unwrap_or(Value::Null),
            row,
        );
    }
}

#[test]
fn decode_cases_match_upstream() {
    let fixture = fixture();
    for row in rows(&fixture, "decodeCases") {
        let input_text = row.get("input").and_then(Value::as_str).unwrap_or_default();
        let expected = row.get("output").cloned().unwrap_or(Value::Null);
        match decompress_config(input_text) {
            Ok(value) => {
                assert!(expected.get("ok").and_then(Value::as_bool).unwrap_or_default(), "{row}");
                assert_semantic_eq(value, expected.get("value").cloned().unwrap_or(Value::Null), row);
            }
            Err(error) => {
                assert!(!expected.get("ok").and_then(Value::as_bool).unwrap_or_default(), "{row}");
                if input_text == "{\"unknown\":1}" {
                    assert_eq!(error.to_string(), "Invalid visual settings configuration");
                }
            }
        }
    }
}

#[test]
fn random_modes_match_upstream() {
    let fixture = fixture();
    for row in rows(&fixture, "randomModeCases") {
        assert_eq!(
            normalize_random_visualizer_modes(&input(row)),
            row.get("output")
                .and_then(Value::as_array)
                .unwrap_or(&Vec::new())
                .iter()
                .filter_map(|v| v.as_str().map(str::to_owned))
                .collect::<Vec<_>>(),
            "{row}"
        );
    }
}

#[test]
fn lumiere_and_lyric_quality_normalize_like_upstream() {
    let fixture = fixture();
    for row in rows(&fixture, "lumiereCases") {
        assert_semantic_eq(
            normalize_lumiere_tuning(&input(row)),
            row.get("output").cloned().unwrap_or(Value::Null),
            row,
        );
    }
    for row in rows(&fixture, "lyricQualityCases") {
        assert_semantic_eq(
            normalize_lyric_render_quality(&input(row)),
            row.get("output").cloned().unwrap_or(Value::Null),
            row,
        );
    }
    for row in rows(&fixture, "lyricOverrideCases") {
        assert_semantic_eq(
            normalize_lyric_render_override(&input(row)),
            row.get("output").cloned().unwrap_or(Value::Null),
            row,
        );
    }
    for row in rows(&fixture, "lyricResolveCases") {
        let override_value = row.get("override").cloned().unwrap_or(Value::Null);
        assert_semantic_eq(
            resolve_lyric_render_quality(
                row.get("global").unwrap_or(&Value::Null),
                if override_value.is_null() { None } else { Some(&override_value) },
            ),
            row.get("output").cloned().unwrap_or(Value::Null),
            row,
        );
    }
    for row in rows(&fixture, "lyricPixelCases") {
        let base = row.get("base").and_then(Value::as_f64).unwrap_or(f64::NAN);
        assert_eq!(
            resolve_lyric_pixel_ratio(base, row.get("scale").and_then(Value::as_f64).unwrap_or(1.0), 3.0),
            row.get("output").and_then(Value::as_f64).unwrap_or_default(),
            "{row}"
        );
    }
    for row in rows(&fixture, "lyricAntialiasCases") {
        assert_eq!(
            resolve_lyric_antialias(
                row.get("mode").and_then(Value::as_str).unwrap_or_default(),
                row.get("def").and_then(Value::as_bool).unwrap_or_default()
            ),
            row.get("output").and_then(Value::as_bool).unwrap_or_default(),
            "{row}"
        );
    }
}

fn position(value: &Value) -> CardPosition {
    CardPosition {
        x: value.get("x").and_then(Value::as_f64).unwrap_or_default(),
        y: value.get("y").and_then(Value::as_f64).unwrap_or_default(),
    }
}

#[test]
fn card_helpers_match_upstream() {
    let fixture = fixture();
    for row in rows(&fixture, "cardNormalizeCases") {
        let actual = normalize_card_position(&input(row));
        let expected = row.get("output").filter(|value| !value.is_null()).map(position);
        assert_eq!(actual, expected, "{row}");
    }

    let geometry = fixture.get("cardGeometry").cloned().unwrap_or(Value::Null);
    let viewport_value = geometry.get("viewport").cloned().unwrap_or(Value::Null);
    let viewport = CardViewport {
        width: viewport_value.get("width").and_then(Value::as_f64).unwrap_or_default(),
        height: viewport_value.get("height").and_then(Value::as_f64).unwrap_or_default(),
        card_width: viewport_value.get("cardWidth").and_then(Value::as_f64).unwrap_or_default(),
        card_height: viewport_value.get("cardHeight").and_then(Value::as_f64).unwrap_or_default(),
    };
    let bounds = card_position_bounds(viewport);
    let expected_bounds = geometry.get("bounds").cloned().unwrap_or(Value::Null);
    assert_eq!(bounds[0], expected_bounds.get("left").and_then(Value::as_f64).unwrap_or_default());
    assert_eq!(bounds[1], expected_bounds.get("top").and_then(Value::as_f64).unwrap_or_default());
    assert_eq!(bounds[2], expected_bounds.get("right").and_then(Value::as_f64).unwrap_or_default());
    assert_eq!(bounds[3], expected_bounds.get("bottom").and_then(Value::as_f64).unwrap_or_default());
    assert_eq!(
        clamp_card_point(CardPosition { x: -10.0, y: 800.0 }, viewport),
        position(geometry.get("clamped").unwrap_or(&Value::Null))
    );
    assert_eq!(
        resolve_card_point(None, viewport, 90.0),
        position(geometry.get("resolvedNull").unwrap_or(&Value::Null))
    );
    assert_eq!(
        resolve_card_point(Some(CardPosition { x: 0.25, y: 0.75 }), viewport, 90.0),
        position(geometry.get("resolvedPosition").unwrap_or(&Value::Null))
    );
    assert_eq!(
        relative_card_position(CardPosition { x: 100.0, y: 200.0 }, viewport),
        position(geometry.get("relative").unwrap_or(&Value::Null))
    );
}
