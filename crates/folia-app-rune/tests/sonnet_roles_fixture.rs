//! Golden test: sonnetTypographyRoles + sonnetGlyphLayout dumped from the Electron original
//! under node (jiti harness), compared bit-for-bit (1e-9) against the rust port — hero scoring
//! and selection, semi-hero side picking (first-max tie-breaking), glyph advances/centring,
//! rotation, staggered entries, motion duration windows.

use folia_visualizer::styles::sonnet::glyphs::{SegmentPlacement, layout_glyphs, motion_duration};
use folia_visualizer::styles::sonnet::roles::{hero_index, hero_score, semi_hero_indices, visible_length};
use folia_visualizer::styles::sonnet::types::SemanticSegment;
use serde::Deserialize;

#[derive(Deserialize)]
struct Fixture {
    roles: Vec<RoleSet>,
    #[serde(rename = "glyphDuration")]
    glyph_duration: Vec<f64>,
    #[serde(rename = "glyphLayout")]
    glyph_layout: Vec<GlyphOut>,
    #[serde(rename = "glyphLayoutVertical")]
    glyph_layout_vertical: Vec<GlyphOut>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct RoleSet {
    name: String,
    hero: usize,
    semi_heroes: Vec<usize>,
    scores: Vec<f64>,
    visible_lengths: Vec<usize>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct GlyphOut {
    base_x: f64,
    base_y: f64,
    enter_x: f64,
    enter_y: f64,
    entry_rotation: f64,
    start_time: f64,
    settle_time: f64,
}

fn seg(text: &str, start: f64, end: f64, word_like: bool) -> SemanticSegment {
    SemanticSegment {
        text: text.to_string(),
        start_offset: 0,
        end_offset: text.len(),
        start_time: start,
        end_time: end,
        word_indices: Vec::new(),
        graphemes: Vec::new(),
        is_word_like: word_like,
    }
}

fn sets(name: &str) -> Vec<SemanticSegment> {
    match name {
        "mixed" => vec![
            seg("Hello", 0.0, 1.2, true),
            seg(" ", 1.2, 1.3, false),
            seg("wonderful", 1.3, 2.8, true),
            seg(" ", 2.8, 2.9, false),
            seg("world", 2.9, 3.5, true),
            seg("!", 3.5, 3.6, false),
            seg("wide", 3.7, 4.4, true),
            seg("open", 4.5, 5.2, true),
        ],
        "few-words" => vec![seg("hi", 0.0, 0.5, true), seg("there", 0.6, 1.0, true)],
        "long-line" => (0..11)
            .map(|i| seg(&format!("word{i}x").repeat(i % 3 + 1), i as f64 * 0.5, i as f64 * 0.5 + 0.4, true))
            .collect(),
        "combining" => vec![
            seg("e\u{0301}lan", 0.0, 1.0, true),
            seg("test", 1.2, 2.0, true),
            seg("more", 2.2, 2.6, true),
            seg("words", 2.8, 3.4, true),
        ],
        other => panic!("unknown set {other}"),
    }
}

fn close(a: f64, b: f64) -> bool {
    (a - b).abs() <= 1e-9
}

#[test]
fn sonnet_roles_and_glyphs_match_electron() {
    let raw = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/sonnet_roles.json")).unwrap();
    let fx: Fixture = serde_json::from_str(&raw).unwrap();
    let mut errors: Vec<String> = Vec::new();

    for set in &fx.roles {
        let segments = sets(&set.name);
        let hero = hero_index(&segments);
        if hero != set.hero {
            errors.push(format!("{} hero {} vs {}", set.name, hero, set.hero));
        }
        let semi = semi_hero_indices(&segments, hero);
        if semi != set.semi_heroes {
            errors.push(format!("{} semiHeroes {:?} vs {:?}", set.name, semi, set.semi_heroes));
        }
        for (i, segment) in segments.iter().enumerate() {
            if !close(hero_score(segment), set.scores[i]) {
                errors.push(format!("{} score[{i}] {} vs {}", set.name, hero_score(segment), set.scores[i]));
            }
            if visible_length(segment) != set.visible_lengths[i] {
                errors.push(format!("{} visibleLength[{i}] {} vs {}", set.name, visible_length(segment), set.visible_lengths[i]));
            }
        }
    }

    for (i, &(s, e)) in [(0.0, 4.0), (0.0, 1.0), (2.0, 3.5)].iter().enumerate() {
        let got = motion_duration(s, e);
        if !close(got, fx.glyph_duration[i]) {
            errors.push(format!("glyphDuration[{i}] {got} vs {}", fx.glyph_duration[i]));
        }
    }

    // Horizontal hero: text "abc", grapheme starts spread over 1..2 like the generator's.
    let starts = [1.0, 1.0 + 1.0 / 3.0, 1.0 + 2.0 / 3.0];
    let placement = SegmentPlacement { x: 100.0, y: 50.0, rotation: 0.3, enter_x: -40.0, enter_y: 20.0, vertical: false, emphasis: true };
    let got = layout_glyphs(&starts, 40.0, &|_| 22.0, &placement, 0.5, 3.0);
    for (i, g) in got.iter().enumerate() {
        let w = &fx.glyph_layout[i];
        if !close(g.base_x, w.base_x) || !close(g.base_y, w.base_y) || !close(g.enter_x, w.enter_x) || !close(g.enter_y, w.enter_y) || !close(g.entry_rotation, w.entry_rotation) || !close(g.settle_time, w.settle_time) {
            errors.push(format!("glyphLayout[{i}] ({},{},{},{},{},{}) vs ({},{},{},{},{},{})", g.base_x, g.base_y, g.enter_x, g.enter_y, g.entry_rotation, g.settle_time, w.base_x, w.base_y, w.enter_x, w.enter_y, w.entry_rotation, w.settle_time));
        }
    }

    let starts_v = [1.0, 1.5];
    let placement_v = SegmentPlacement { x: 0.0, y: 0.0, rotation: 0.0, enter_x: 10.0, enter_y: -10.0, vertical: true, emphasis: false };
    let got_v = layout_glyphs(&starts_v, 30.0, &|_| 20.0, &placement_v, 0.5, 3.0);
    for (i, g) in got_v.iter().enumerate() {
        let w = &fx.glyph_layout_vertical[i];
        if !close(g.base_x, w.base_x) || !close(g.base_y, w.base_y) || !close(g.enter_x, w.enter_x) || !close(g.enter_y, w.enter_y) || !close(g.entry_rotation, w.entry_rotation) {
            errors.push(format!("glyphLayoutVertical[{i}] ({},{},{},{},{}) vs ({},{},{},{},{})", g.base_x, g.base_y, g.enter_x, g.enter_y, g.entry_rotation, w.base_x, w.base_y, w.enter_x, w.enter_y, w.entry_rotation));
        }
    }

    assert!(errors.is_empty(), "{} divergences:\n{}", errors.len(), errors.join("\n"));
}
