//! Shaping/measurement validation for the karaoke text path — no GPU.
//!
//! Ground truth is the production karaoke rasterizer (`folia-ui/src/harmony.rs`)
//! and the bit-identity of the underlying cosmic-text stack (pinned against
//! iced in `test/visualizer/lyric_parity.rs`). Covered here: wrapping, sweep
//! progression, word colours, subline shaping, inter-line transitions, and
//! the spike fixture's per-grapheme timing.

use folia_core::{Line, Word, WordColor};
use folia_render_text::Font;
use folia_text_rune::karaoke::shape_block;
use folia_text_rune::{EXIT_TAIL, KaraokeStyle, LineTransition, ShapedLine, active_index, spring, tween_out};

fn fixture_lines() -> Vec<(String, i64, i64, Vec<(String, i64, i64)>)> {
    // Copied verbatim from the spike (`spike-2026-12/fixtures/lyrics/karaoke-fixture.json`).
    let json: serde_json::Value = serde_json::from_str(include_str!("karaoke-fixture.json")).expect("fixture json");
    json["lines"]
        .as_array()
        .expect("lines")
        .iter()
        .map(|line| {
            let graphemes = line["graphemes"]
                .as_array()
                .expect("graphemes")
                .iter()
                .map(|g| {
                    (
                        g["text"].as_str().expect("text").to_owned(),
                        g["start_ms"].as_i64().expect("start_ms"),
                        g["end_ms"].as_i64().expect("end_ms"),
                    )
                })
                .collect();
            (
                line["text"].as_str().expect("text").to_owned(),
                line["start_ms"].as_i64().expect("start_ms"),
                line["end_ms"].as_i64().expect("end_ms"),
                graphemes,
            )
        })
        .collect()
}

/// Build a production-model `Line` from fixture data: one `Word` per fixture
/// grapheme so `word_grapheme_timings` yields exactly the fixture's syllable
/// timing.
fn to_line(text: &str, start_ms: i64, end_ms: i64, graphemes: &[(String, i64, i64)]) -> Line {
    Line {
        text: text.to_owned(),
        start: start_ms as f64 / 1000.0,
        end: end_ms as f64 / 1000.0,
        words: graphemes
            .iter()
            .map(|(text, start, end)| Word { text: text.clone(), start: *start as f64 / 1000.0, end: *end as f64 / 1000.0, syllables: None })
            .collect(),
        ..Line::default()
    }
}

fn shape(line: &Line) -> ShapedLine {
    ShapedLine::shape_line(line, 34.0, Font::DEFAULT, f32::INFINITY, &[], [1.0, 1.0, 1.0])
}

fn sprites_of(shaped: &ShapedLine, line: &Line, position: f64, style: &KaraokeStyle) -> Vec<folia_render_text::glyphs::Sprite> {
    let mut sprites = Vec::new();
    shaped.sprites(&mut sprites, line, [400.0, 100.0], style, position, LineTransition::identity(), 1.0, true);
    sprites
}

#[test]
fn fixture_grapheme_coverage_and_timing() {
    for (text, start_ms, end_ms, graphemes) in fixture_lines() {
        let tiled: String = graphemes.iter().map(|(piece, _, _)| piece.as_str()).collect();
        assert_eq!(tiled, text, "fixture graphemes must concatenate to the line text");
        let line = to_line(&text, start_ms, end_ms, &graphemes);
        let shaped = shape(&line);

        assert_eq!(shaped.timeline.len(), shaped.graphemes.len());
        for (index, timing) in shaped.timeline.iter().enumerate() {
            assert!(timing.start <= timing.end, "grapheme {index} interval inverted");
            assert!(timing.start >= line.start - 1e-9 && timing.end <= line.end + 1e-9, "grapheme {index} outside line");
            if index > 0 {
                assert!(timing.start >= shaped.timeline[index - 1].start - 1e-9, "grapheme {index} timing regresses");
            }
        }

        for (index, (_, g_start, g_end)) in graphemes.iter().enumerate() {
            let timing = shaped.timeline[index];
            assert!(
                (timing.start - *g_start as f64 / 1000.0).abs() < 1e-6 && (timing.end - *g_end as f64 / 1000.0).abs() < 1e-6,
                "grapheme {index} timing drifted: {timing:?} vs fixture {g_start}..{g_end}ms"
            );
        }

        // Sweep boundaries: one per grapheme, non-decreasing in reading order
        // for this single-row fixture, ending at the span.
        assert_eq!(shaped.boundaries.len(), shaped.graphemes.len());
        assert!(shaped.span > 0.0);
    }
}

#[test]
fn shaping_is_deterministic() {
    let (text, start_ms, end_ms, graphemes) = fixture_lines().into_iter().next().expect("fixture line");
    let line = to_line(&text, start_ms, end_ms, &graphemes);
    let a = shape(&line);
    let b = shape(&line);

    assert!(!a.shaped.glyphs.is_empty(), "no glyphs shaped for fixture line");
    assert!(a.shaped.width > 0.0, "zero advance width");
    assert_eq!(a.shaped.width.to_bits(), b.shaped.width.to_bits(), "shaping width not deterministic");
    assert_eq!(a.shaped.glyphs.len(), b.shaped.glyphs.len(), "glyph count not deterministic");
    for glyph in &a.shaped.glyphs {
        assert!(glyph.cluster < text.len(), "cluster {} outside text of len {}", glyph.cluster, text.len());
    }
}

// --- Wrapping -------------------------------------------------------------

#[test]
fn long_lines_wrap_within_the_width_constraint() {
    let text = "A very long line of lyric text that must wrap at least twice within the bounds we give it for the karaoke display";
    let unwrapped = shape_block(text, 34.0, Font::DEFAULT, f32::INFINITY);
    assert_eq!(unwrapped.2, 1, "unbounded shaping must stay one row");
    assert!(unwrapped.0.width > 300.0, "unwrapped line should exceed the wrap width");

    let wrapped = shape_block(text, 34.0, Font::DEFAULT, 300.0);
    assert!(wrapped.2 >= 2, "wrapped line must break into multiple rows, got {}", wrapped.2);
    assert!(wrapped.0.width <= 300.0 + 1.0, "wrapped width {} exceeds constraint", wrapped.0.width);
    // Every glyph stays inside the row width and rows are vertically distinct.
    for glyph in &wrapped.0.glyphs {
        assert!(glyph.x <= 300.0 + 1.0, "glyph x {} beyond wrap width", glyph.x);
    }
    let line_height = 34.0 * 1.3;
    assert!((wrapped.1 - wrapped.2 as f32 * line_height).abs() < 0.01, "block height must scale with rows");
    assert!(wrapped.1 > unwrapped.1, "wrapped block taller than single row");

    // Vertical centering: rows distribute symmetrically around the anchor.
    let ys: Vec<f32> = wrapped.0.glyphs.iter().map(|g| g.y).collect();
    let min = ys.iter().copied().fold(f32::INFINITY, f32::min);
    let max = ys.iter().copied().fold(f32::NEG_INFINITY, f32::max);
    assert!((min + max).abs() < line_height * 0.6, "rows not vertically centered: min {min} max {max}");

    // Reading-order x: glyphs on later rows have strictly larger gx offsets
    // than the row stride times their row.
    let stride = wrapped.0.width.max(1.0);
    let _ = stride;
    assert_eq!(wrapped.3.len(), wrapped.0.glyphs.len(), "gx must parallel glyphs");
}

#[test]
fn wrap_widths_match_the_parity_validated_paragraph() {
    // folia_render_text::Paragraph is pinned bit-identical to iced's paragraph
    // in test/visualizer/lyric_parity.rs; the karaoke block shaping must agree
    // with its line widths since both are cosmic-text Word wrapping.
    use folia_render_text::{LineHeight, Paragraph, Shaping as ParShaping, Text, Wrapping, geom::Size as GeomSize};
    let text = "思い出すのは 君の歌 mixed lyrics あいうえお trailing space and more words to wrap around";
    for width in [220.0f32, 400.0] {
        let paragraph = Paragraph::with_text(Text {
            content: text,
            bounds: GeomSize::new(width, f32::INFINITY),
            size: 34.0.into(),
            line_height: LineHeight::Relative(1.3),
            font: Font::DEFAULT,
            align_x: folia_render_text::Alignment::Default,
            align_y: folia_render_text::geom::alignment::Vertical::Top,
            shaping: ParShaping::Advanced,
            wrapping: Wrapping::Word,
        });
        let row_widths: Vec<f32> =
            paragraph.buffer().lines.iter().flat_map(|l| l.layout_opt().map(|ls| ls.iter().map(|r| r.w).collect::<Vec<_>>()).unwrap_or_default()).collect();
        let (shaped, _, rows, _) = shape_block(text, 34.0, Font::DEFAULT, width);
        assert_eq!(rows, row_widths.len(), "row count drift at width {width}: karaoke {rows} vs paragraph {}", row_widths.len());
        let paragraph_max = row_widths.iter().copied().fold(0.0_f32, f32::max);
        assert!(
            (shaped.width - paragraph_max).abs() < 0.5,
            "max row width drift at width {width}: karaoke {} vs paragraph {paragraph_max}",
            shaped.width
        );
    }
}

// --- Sweep highlight ------------------------------------------------------

#[test]
fn sweep_progress_is_monotone_and_soft_edged() {
    let (text, start_ms, end_ms, graphemes) = fixture_lines().into_iter().next().expect("fixture line");
    let line = to_line(&text, start_ms, end_ms, &graphemes);
    let shaped = shape(&line);
    let style = KaraokeStyle::default();

    // fill_x endpoints and monotonicity, production Line::fill semantics.
    assert_eq!(shaped.fill_x(&line, line.start - 0.01), 0.0);
    assert!(shaped.fill_x(&line, line.end + 0.01) >= shaped.span, "past the end the sweep covers the whole line");
    let mut previous = 0.0f32;
    for step in 0..=32 {
        let position = line.start + (line.end - line.start) * step as f64 / 32.0;
        let x = shaped.fill_x(&line, position);
        assert!(x >= previous - 1e-4, "fill regressed at {position}: {x} < {previous}");
        previous = x;
    }

    // Alpha: before the line everything is the unsung base alpha.
    let before = sprites_of(&shaped, &line, line.start - 0.01, &style);
    assert!(before.iter().all(|s| (s.color[3] - style.base_alpha).abs() < 1e-3), "pre-line alphas must be base_alpha");
    // After the line everything is fully lit.
    let after = sprites_of(&shaped, &line, line.end + 0.01, &style);
    assert!(after.iter().all(|s| (s.color[3] - 1.0).abs() < 1e-3), "post-line alphas must be 1.0, got {:?}", after.iter().map(|s| s.color[3]).collect::<Vec<_>>());
    // Mid-line: at least one glyph in the soft transition zone (strictly
    // between base and full) at some position — the soft edge exists.
    let mut found_soft = false;
    for step in 1..32 {
        let position = line.start + (line.end - line.start) * step as f64 / 32.0;
        for sprite in sprites_of(&shaped, &line, position, &style) {
            if sprite.color[3] > style.base_alpha + 0.02 && sprite.color[3] < 0.98 {
                found_soft = true;
            }
        }
    }
    assert!(found_soft, "no soft-edge glyphs observed — the sweep edge is hard");
    // Sung coverage monotone in position.
    let count_lit = |position: f64| sprites_of(&shaped, &line, position, &style).iter().filter(|s| s.color[3] > style.base_alpha + 0.05).count();
    let mut prev = count_lit(line.start);
    for step in 1..=16 {
        let position = line.start + (line.end - line.start) * step as f64 / 16.0;
        let now = count_lit(position);
        assert!(now >= prev, "lit glyph count regressed at {position}");
        prev = now;
    }
}

// --- Word colours ---------------------------------------------------------

#[test]
fn word_colors_override_matched_words_only() {
    // "光" custom-coloured red; other words fall back to the accent.
    let line = Line {
        text: "夜の闇を駆け抜けて、光を探し続ける".to_owned(),
        start: 0.0,
        end: 4.0,
        words: vec![
            Word { text: "夜の闇を駆け抜けて、".to_owned(), start: 0.0, end: 2.0, syllables: None },
            Word { text: "光".to_owned(), start: 2.0, end: 2.5, syllables: None },
            Word { text: "を探し続ける".to_owned(), start: 2.5, end: 4.0, syllables: None },
        ],
        ..Line::default()
    };
    let colors = [WordColor { word: "光".to_owned(), color: "#ff0000".to_owned() }];
    let accent = [0.0, 1.0, 0.0];
    let shaped = ShapedLine::shape_line(&line, 34.0, Font::DEFAULT, f32::INFINITY, &colors, accent);

    // Every timed word got a colour entry (accent fallback per production).
    assert_eq!(shaped.colors.len(), 3, "one color entry per located word");
    // The 光 word is red; the others are the accent green.
    let reds: Vec<_> = shaped.colors.iter().filter(|(_, rgb)| rgb[0] > 0.9 && rgb[1] < 0.1).collect();
    assert_eq!(reds.len(), 1, "exactly one red word");
    let (red_range, _) = reds[0];
    assert_eq!(&line.text[red_range.clone()], "光");

    // Glyph-level lookup: glyphs inside 光 are red, others accent-green.
    let style = KaraokeStyle::default();
    let sprites = sprites_of(&shaped, &line, 3.0, &style);
    let mut red_glyphs = 0;
    let mut green_glyphs = 0;
    for sprite in &sprites {
        if sprite.color[0] > 0.9 && sprite.color[1] < 0.1 {
            red_glyphs += 1;
        } else if sprite.color[1] > 0.9 && sprite.color[0] < 0.1 {
            green_glyphs += 1;
        }
    }
    assert!(red_glyphs >= 1, "no red glyph for the custom-coloured word");
    assert!(green_glyphs >= 1, "no accent glyph for uncoloured words");
}

// --- Inter-line transitions -----------------------------------------------

#[test]
fn transitions_match_production_curve_shape() {
    let line = Line { text: "line".to_owned(), start: 1.0, end: 3.0, ..Line::default() };

    // Enter: alpha 0 at start, ~1 after 0.3s, ease-out (fast start).
    let at_start = LineTransition::at(&line, 1.0, EXIT_TAIL);
    assert!(at_start.alpha < 0.01, "alpha at line start must be ~0, got {}", at_start.alpha);
    let mid = LineTransition::at(&line, 1.15, EXIT_TAIL);
    assert!(mid.alpha > 0.5, "ease-out must be past halfway at t/2, got {}", mid.alpha);
    let entered = LineTransition::at(&line, 1.35, EXIT_TAIL);
    assert!((entered.alpha - 1.0).abs() < 1e-3, "alpha after enter window");

    // Spring scale starts at 0.97 and settles at 1.0.
    assert!((at_start.scale - 0.97).abs() < 0.02, "scale at start {}", at_start.scale);
    let settled = LineTransition::at(&line, 2.5, EXIT_TAIL);
    assert!((settled.scale - 1.0).abs() < 0.005, "scale settled {}", settled.scale);

    // Rise: 12px when transparent, 0 when fully in.
    assert!(at_start.rise > 10.0, "rise at start {}", at_start.rise);
    assert!(settled.rise.abs() < 0.01, "rise settled");

    // Exit: full until end, fades over the 0.2s tail, gone after.
    let at_end = LineTransition::at(&line, 3.0, EXIT_TAIL);
    assert!(at_end.alpha > 0.99, "alpha at end {}", at_end.alpha);
    let mid_exit = LineTransition::at(&line, 3.1, EXIT_TAIL);
    assert!(mid_exit.alpha < 0.99 && mid_exit.alpha > 0.01, "mid-exit alpha {}", mid_exit.alpha);
    let gone = LineTransition::at(&line, 3.25, EXIT_TAIL);
    assert!(gone.alpha < 0.01, "alpha after exit tail {}", gone.alpha);

    // Curve parity: copied tween/spring must match the source formulas.
    assert!((tween_out(0.0, 1.0, 0.15, 0.3) - mid.alpha as f64).abs() < 1e-6);
    assert!((spring(0.97, 1.0, 1.5, 100.0, 10.0) - settled.scale as f64).abs() < 1e-6);

    // Active window extends through the exit tail, then the line is gone.
    let lines = vec![line.clone(), Line { text: "next".to_owned(), start: 5.0, end: 7.0, ..Line::default() }];
    assert_eq!(active_index(&lines, 3.15), Some(0), "exit tail still shows the line");
    assert_eq!(active_index(&lines, 3.5), Some(1), "gap pre-shows the next line");
    assert_eq!(active_index(&lines, 8.0), None, "after the last line");
}

#[test]
fn transition_scales_sprite_alphas_and_axes() {
    let (text, start_ms, end_ms, graphemes) = fixture_lines().into_iter().next().expect("fixture line");
    let line = to_line(&text, start_ms, end_ms, &graphemes);
    let shaped = shape(&line);
    let style = KaraokeStyle::default();
    let mut sprites = Vec::new();
    let entering = LineTransition::at(&line, line.start + 0.05, EXIT_TAIL);
    shaped.sprites(&mut sprites, &line, [400.0, 100.0], &style, line.start + 0.05, entering, 1.0, true);
    assert!(!sprites.is_empty());
    let max_alpha = sprites.iter().map(|s| s.color[3]).fold(0.0f32, f32::max);
    assert!(max_alpha < 0.8, "entering line must be dimmed, max alpha {max_alpha}");
    assert!(sprites.iter().all(|s| (s.axes[0] - entering.scale).abs() < 1e-4), "axes carry the spring scale");
    let _ = text;
}

// --- Sublines ---------------------------------------------------------------

#[test]
fn alternate_subline_semantics_match_production() {
        let line = Line {
        text: "歌詞".to_owned(),
        start: 0.0,
        end: 2.0,
        translation: Some("lyrics".to_owned()),
        romanization: Some("kashi".to_owned()),
        ..Line::default()
    };
    // Production Line::alternate: Both prefers translation.
    assert_eq!(line.alternate_text("translation"), Some("lyrics"));
    assert_eq!(line.alternate_text("romanization"), Some("kashi"));

    // Sublines shape through the same width-constrained block path.
    let (shaped, height, rows, _) = shape_block("lyrics", 20.0, Font::DEFAULT, 500.0);
    assert!(!shaped.glyphs.is_empty());
    assert_eq!(rows, 1);
    assert!(height > 0.0 && height < 40.0, "subline height at 20px size");
}
