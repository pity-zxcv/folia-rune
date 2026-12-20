use folia_core::hex_color::{Hsv, hex_to_hsv, hsv_to_hex, is_hex_color_start, parse_hex_color};
use serde::Deserialize;

#[derive(Deserialize)]
struct ParseRow {
    input: String,
    result: Option<String>,
}

#[derive(Deserialize)]
struct StartRow {
    input: String,
    result: bool,
}

#[derive(Deserialize)]
struct HexToHsvRow {
    input: String,
    result: Option<Hsv>,
}

#[derive(Deserialize)]
struct HsvToHexRow {
    input: Hsv,
    result: String,
}

#[derive(Deserialize)]
struct Fixture {
    parse: Vec<ParseRow>,
    start: Vec<StartRow>,
    #[serde(rename = "hexToHsv")]
    hex_to_hsv: Vec<HexToHsvRow>,
    #[serde(rename = "hsvToHex")]
    hsv_to_hex: Vec<HsvToHexRow>,
}

#[test]
fn hex_color_matches_upstream_fixture() {
    let fixture: Fixture = serde_json::from_str(include_str!("hexColorFixture.json")).unwrap();

    for row in &fixture.parse {
        assert_eq!(parse_hex_color(&row.input), row.result, "parse({:?})", row.input);
    }
    for row in &fixture.start {
        assert_eq!(is_hex_color_start(&row.input), row.result, "start({:?})", row.input);
    }
    for row in &fixture.hex_to_hsv {
        let got = hex_to_hsv(&row.input);
        match (got, row.result) {
            (None, None) => {}
            (Some(a), Some(b)) => {
                assert!((a.h - b.h).abs() < 1e-12, "h mismatch for {:?}: {} vs {}", row.input, a.h, b.h);
                assert!((a.s - b.s).abs() < 1e-12, "s mismatch for {:?}: {} vs {}", row.input, a.s, b.s);
                assert!((a.v - b.v).abs() < 1e-12, "v mismatch for {:?}: {} vs {}", row.input, a.v, b.v);
            }
            (a, b) => panic!("hex_to_hsv({:?}) mismatch: {:?} vs {:?}", row.input, a, b),
        }
    }
    for row in &fixture.hsv_to_hex {
        assert_eq!(hsv_to_hex(row.input), row.result, "hsv_to_hex({:?})", row.input);
    }
}
