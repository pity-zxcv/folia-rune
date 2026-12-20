//! Fixture verification of `extract_representative_colors_from_pixels` against
//! the upstream `extractRepresentativeColorsFromPixels` (colorPalette.ts),
//! transcribed verbatim into the generator and executed with node. The fixture
//! covers noise/gradient/few-color/alpha/edge inputs across counts 1..8.

use serde::Deserialize;

#[derive(Deserialize, Debug)]
struct Case {
    name: String,
    pixels: Vec<u8>,
    count: usize,
    expected: Vec<String>,
}

#[test]
fn representative_colors_match_electron() {
    let data = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/representative_colors.json"))
        .expect("fixture readable");
    let cases: Vec<Case> = serde_json::from_str(&data).expect("fixture parses");
    assert_eq!(cases.len(), 35);
    for case in &cases {
        let got = folia_ui_rune::covercolors::extract_representative_colors_from_pixels(&case.pixels, case.count);
        assert_eq!(&got, &case.expected, "case {}", case.name);
    }
}
