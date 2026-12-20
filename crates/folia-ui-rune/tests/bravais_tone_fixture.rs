//! Fixture comparison — bravaisArtistTone pure math.

use folia_ui_rune::bravais::*;

fn fixture() -> serde_json::Value {
    serde_json::from_str(include_str!("bravaisToneFixture.json")).expect("fixture json")
}

fn close(a: f64, b: f64, ctx: &str) {
    assert!((a - b).abs() < 1e-7, "{ctx}: {a} vs {b}");
}

#[test]
fn averages_match() {
    for row in fixture()["averages"].as_array().unwrap() {
        let mut pixels = Vec::new();
        for entry in row["entries"].as_array().unwrap() {
            for channel in entry.as_array().unwrap() {
                pixels.push(channel.as_u64().unwrap() as u8);
            }
        }
        let got = average_pixel_color(&pixels);
        let want = &row["result"];
        if want.is_null() {
            assert!(got.is_none(), "average {row} should be null");
            continue;
        }
        let Some((r, g, b)) = got else { panic!("average {row} should exist") };
        close(r, want["r"].as_f64().unwrap(), "avg r");
        close(g, want["g"].as_f64().unwrap(), "avg g");
        close(b, want["b"].as_f64().unwrap(), "avg b");
    }
}

#[test]
fn tones_match() {
    for row in fixture()["tones"].as_array().unwrap() {
        let rgb = &row["rgb"];
        let got = resolve_artist_tone_light((
            rgb["r"].as_f64().unwrap(),
            rgb["g"].as_f64().unwrap(),
            rgb["b"].as_f64().unwrap(),
        ));
        let want = &row["result"];
        if want.is_null() {
            assert!(got.is_none(), "tone {row} should be null");
            continue;
        }
        // fixture text is hsl(H 62% 66%) — compare the rounded hue
        let text = want.as_str().unwrap();
        let hue: f64 = text
            .strip_prefix("hsl(")
            .and_then(|rest| rest.split(' ').next())
            .and_then(|h| h.parse().ok())
            .expect("hue parse");
        let Some((h, s, l)) = got else { panic!("tone {row} should exist") };
        close(h, hue, "hue");
        close(s, 62.0, "saturation");
        close(l, 66.0, "lightness");
    }
}
