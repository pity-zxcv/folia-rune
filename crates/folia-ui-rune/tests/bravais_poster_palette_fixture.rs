//! Fixture comparison — colorMix + temperaPalette + bravaisPosterPalette (string-exact).

use folia_ui_rune::bravais::*;

fn fixture() -> serde_json::Value {
    serde_json::from_str(include_str!("bravaisPosterPaletteFixture.json")).expect("fixture json")
}

fn str_vec(v: &serde_json::Value) -> Vec<String> {
    v.as_array()
        .unwrap()
        .iter()
        .map(|s| s.as_str().unwrap().to_string())
        .collect()
}

#[test]
fn color_mix_matches_string_exact() {
    let f = fixture();
    for row in f["parseCases"].as_array().unwrap() {
        let input = row["input"].as_str().unwrap();
        let got = parse_color_channels(input);
        let want = &row["channels"];
        if want.is_null() {
            assert_eq!(got, None, "parseColorChannels({input:?})");
        } else {
            let g = got.unwrap_or_else(|| panic!("expected Some for {input:?}"));
            assert!((g.r - want["r"].as_f64().unwrap()).abs() < 1e-9, "r {input:?}");
            assert!((g.g - want["g"].as_f64().unwrap()).abs() < 1e-9, "g {input:?}");
            assert!((g.b - want["b"].as_f64().unwrap()).abs() < 1e-9, "b {input:?}");
        }
    }

    for row in f["alphaCases"].as_array().unwrap() {
        let got = color_with_alpha(row["color"].as_str().unwrap(), row["alpha"].as_f64().unwrap());
        assert_eq!(got, row["result"].as_str().unwrap(), "colorWithAlpha {row}");
    }

    for row in f["mixCases"].as_array().unwrap() {
        let got = mix_colors(
            row["from"].as_str().unwrap(),
            row["to"].as_str().unwrap(),
            row["amount"].as_f64().unwrap(),
            row["alpha"].as_f64().unwrap(),
        );
        assert_eq!(got, row["result"].as_str().unwrap(), "mixColors {row}");
    }
}

#[test]
fn tempera_palette_matches_string_exact() {
    let f = fixture();
    for row in f["temperaCases"].as_array().unwrap() {
        let label = row["label"].as_str().unwrap();
        let t = &row["theme"];
        let theme = TemperaThemeInput {
            background_color: t["backgroundColor"].as_str().unwrap().to_string(),
            primary_color: t["primaryColor"].as_str().unwrap().to_string(),
            accent_color: t["accentColor"].as_str().unwrap().to_string(),
            secondary_color: t["secondaryColor"].as_str().unwrap().to_string(),
        };
        let mode = match row["colorMode"].as_str().unwrap() {
            "mono" => TemperaColorMode::Mono,
            "duo" => TemperaColorMode::Duo,
            "gradient" => TemperaColorMode::Gradient,
            other => panic!("unknown mode {other}"),
        };
        let covers = str_vec(&row["coverColors"]);
        let got = resolve_tempera_palette(&theme, mode, &covers);
        let w = &row["result"];
        assert_eq!(got.paper, w["paper"].as_str().unwrap(), "{label} paper");
        assert_eq!(got.ink, w["ink"].as_str().unwrap(), "{label} ink");
        assert_eq!(got.block_a, w["blockA"].as_str().unwrap(), "{label} blockA");
        assert_eq!(got.block_b, w["blockB"].as_str().unwrap(), "{label} blockB");
        assert_eq!(got.block_c, w["blockC"].as_str().unwrap(), "{label} blockC");
        assert_eq!(got.accent, w["accent"].as_str().unwrap(), "{label} accent");
        assert_eq!(got.line, w["line"].as_str().unwrap(), "{label} line");
        assert_eq!(got.shadow, w["shadow"].as_str().unwrap(), "{label} shadow");
        assert_eq!(got.tone1, w["tone1"].as_str().unwrap(), "{label} tone1");
        assert_eq!(got.tone2, w["tone2"].as_str().unwrap(), "{label} tone2");
        assert_eq!(got.tone3, w["tone3"].as_str().unwrap(), "{label} tone3");
        assert_eq!(got.tone4, w["tone4"].as_str().unwrap(), "{label} tone4");
        let want_grad = if w["gradient"].is_null() { None } else { Some(str_vec(&w["gradient"])) };
        let want_text_grad = if w["textGradient"].is_null() { None } else { Some(str_vec(&w["textGradient"])) };
        assert_eq!(got.gradient, want_grad, "{label} gradient");
        assert_eq!(got.text_gradient, want_text_grad, "{label} textGradient");
    }
}

#[test]
fn bravais_poster_and_album_palettes_match_string_exact() {
    let f = fixture();

    for row in f["sourceCases"].as_array().unwrap() {
        let items: Vec<PosterSourceItem> = row["items"]
            .as_array()
            .unwrap()
            .iter()
            .map(|i| PosterSourceItem {
                kind: i["kind"].as_str().unwrap().to_string(),
                cover_url: i["coverUrl"].as_str().map(str::to_string),
            })
            .collect();
        let got = resolve_poster_palette_sources(&items);
        assert_eq!(got, str_vec(&row["result"]), "sources {}", row["label"]);
    }

    for row in f["interleaveCases"].as_array().unwrap() {
        let per_cover: Vec<Vec<String>> = row["perCover"]
            .as_array()
            .unwrap()
            .iter()
            .map(str_vec)
            .collect();
        let got = interleave_poster_colors(&per_cover);
        assert_eq!(got, str_vec(&row["result"]), "interleave {}", row["label"]);
    }

    for row in f["posterCases"].as_array().unwrap() {
        let label = row["label"].as_str().unwrap();
        let colors = str_vec(&row["colors"]);
        let got = resolve_bravais_poster_palette(&colors);
        let w = &row["result"];
        if w.is_null() {
            assert_eq!(got, None, "poster {label}");
        } else {
            let g = got.unwrap_or_else(|| panic!("expected Some poster for {label}"));
            assert_eq!(g.ground, w["ground"].as_str().unwrap(), "poster {label} ground");
            assert_eq!(g.ground_deep, w["groundDeep"].as_str().unwrap(), "poster {label} groundDeep");
            assert_eq!(g.edge, w["edge"].as_str().unwrap(), "poster {label} edge");
            assert_eq!(g.shape, w["shape"].as_str().unwrap(), "poster {label} shape");
            assert_eq!(g.ghost, w["ghost"].as_str().unwrap(), "poster {label} ghost");
            assert_eq!(g.extrude.to_vec(), str_vec(&w["extrude"]), "poster {label} extrude");
            assert_eq!(g.scrap, w["scrap"].as_str().unwrap(), "poster {label} scrap");
            assert_eq!(g.wall_tint, w["wallTint"].as_str().unwrap(), "poster {label} wallTint");
        }
    }

    for row in f["albumCases"].as_array().unwrap() {
        let label = row["label"].as_str().unwrap();
        let colors = str_vec(&row["colors"]);
        let got = resolve_bravais_album_palette(&colors);
        let w = &row["result"];
        if w.is_null() {
            assert_eq!(got, None, "album {label}");
        } else {
            let g = got.unwrap_or_else(|| panic!("expected Some album for {label}"));
            assert_eq!(g.paper, w["paper"].as_str().unwrap(), "album {label} paper");
            assert_eq!(g.ink, w["ink"].as_str().unwrap(), "album {label} ink");
            assert_eq!(g.block, w["block"].as_str().unwrap(), "album {label} block");
            assert_eq!(g.block_deep, w["blockDeep"].as_str().unwrap(), "album {label} blockDeep");
            assert_eq!(g.title, w["title"].as_str().unwrap(), "album {label} title");
            assert_eq!(g.extrude.to_vec(), str_vec(&w["extrude"]), "album {label} extrude");
            assert_eq!(g.accent, w["accent"].as_str().unwrap(), "album {label} accent");
        }
    }
}
