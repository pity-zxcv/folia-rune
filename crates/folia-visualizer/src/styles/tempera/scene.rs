// Original tempera/temperaSceneBuilder.ts, redesigned onto the Rust data layer: assembles
// one bounded paragraph scene — per shot, the composition blocks, the laid-out glyph views,
// the fragment/watermark decor and the frame bookkeeping (reveal completion, id hash). The
// pixi container stack becomes documented layer ordering the renderer mirrors; playback-time
// mutation stays in shotframe.
use crate::seed_hash::hash_seed;

use super::blocks::Blocks;
use super::compositions::{CompCtx, draw_composition};
use super::layout::{is_layout_segment, resolve_layout};
use super::palette::Palette;
use super::program::compile;
use super::textview::{
    FragmentView, GlyphView, WatermarkView, build_fragment_views, build_text_views, build_watermark, segment_colors,
};
use super::types::{Paragraph, Program, Shot};

/// Everything the renderer and the frame solver need for one shot.
pub struct ShotScene {
    pub shot: Shot,
    pub blocks: Blocks,
    pub glyphs: Vec<GlyphView>,
    pub fragments: Vec<FragmentView>,
    pub watermark: Option<WatermarkView>,
    pub base_font_size: f64,
    pub reveal_done_time: f64,
    /// `hash_seed(shot.id)`, hashed once here: the frame picks the breath phase and pan
    /// direction off it.
    pub id_hash: u32,
    /// `sceneSeed + shotIndex * 97`: composition, layout and image picks share this original seed.
    pub shot_seed: u32,
}

/// One compiled paragraph, fully resolved: shots carry finished meshes plus motion metadata.
pub struct ParagraphScene {
    pub paragraph: Paragraph,
    pub shots: Vec<ShotScene>,
    pub width: f64,
    pub height: f64,
}

pub struct SceneOptions<'a> {
    pub width: f64,
    pub height: f64,
    pub lyrics_font_scale: f64,
    pub font: folia_visualizer_core::core::Font,
    pub show_decor: bool,
    pub settle_stretch: f64,
    pub word_colors: &'a [folia_core::WordColor],
    /// Non-null only in gradient colour mode; tone fills become four-colour ramps.
    pub gradient: Option<super::compositions::GradientInfo>,
    /// 'calm' | 'chaotic' | anything else — affects nothing here, but kept for parity.
    pub static_mode: bool,
}

/// How far the bleed margin extends past the viewport: compositions travel along the flow
/// vector for the whole shot, so full-bleed shapes must not expose the background. Matches
/// the original buildTemperaBlocks margin.
fn bleed_for(width: f64, height: f64) -> f64 {
    width.max(height) * 0.4
}

/// Builds every shot of one paragraph. Seeds chain exactly like the original:
/// `sceneSeed = hash(programSeed:paragraphId)`, `shotSeed = sceneSeed + shotIndex * 97`.
pub fn build_paragraph_scene(
    program: &Program,
    paragraph_index: usize,
    palette: &Palette,
    options: &SceneOptions,
) -> ParagraphScene {
    let paragraph = program.paragraphs[paragraph_index].clone();
    let scene_seed = hash_seed(&format!("{}:{}", program.seed, paragraph.id));
    let (width, height) = (options.width, options.height);

    let shots = paragraph
        .shots
        .iter()
        .enumerate()
        .map(|(shot_index, shot)| {
            let shot_seed = scene_seed.wrapping_add((shot_index as u32).wrapping_mul(97));

            // The slice's lines and their layout-eligible segments, in lyric order.
            let lines_segments: Vec<Vec<&super::types::Segment>> = shot
                .slices
                .iter()
                .map(|slice| {
                    program
                        .lines
                        .iter()
                        .find(|line| line.source_index == slice.line_index)
                        .map(|line| {
                            line.segments[slice.segment_start..slice.segment_end.min(line.segments.len())]
                                .iter()
                                .filter(|segment| is_layout_segment(segment))
                                .collect::<Vec<_>>()
                        })
                        .unwrap_or_default()
                })
                .filter(|segments| !segments.is_empty())
                .collect();

            // 关键字着色: the theme's wordColors matched once per line and handed to the
            // typesetter as a per-segment lookup.
            let full_texts: Vec<String> = shot
                .slices
                .iter()
                .filter_map(|slice| program.lines.iter().find(|line| line.source_index == slice.line_index))
                .map(|line| line.line.text.clone())
                .collect();
            let colors = segment_colors(&lines_segments, &full_texts, options.word_colors);

            let max_graphemes = lines_segments
                .iter()
                .map(|segments| segments.iter().map(|segment| segment.graphemes.len()).sum::<usize>())
                .max()
                .unwrap_or(3)
                .max(3);
            let base_font_size =
                ((width / (max_graphemes as f64 * 1.05).max(5.0)) * 1.5).clamp(34.0, 150.0) * options.lyrics_font_scale;

            // Composition blocks: meshes plus animation metadata.
            let mut blocks = Blocks::new(width, height, shot.flow_angle);
            {
                let mut ctx = CompCtx {
                    kind: shot.kind,
                    palette,
                    width,
                    height,
                    seed: shot_seed,
                    show_decor: options.show_decor,
                    bleed: bleed_for(width, height),
                    flow_angle: shot.flow_angle,
                    gradient: options.gradient.as_ref().map(|gradient| super::compositions::GradientInfo {
                        colors: gradient.colors.clone(),
                        angle: gradient.angle,
                    }),
                    decor: shot.decor.clone(),
                    blocks: &mut blocks,
                };
                draw_composition(&mut ctx);
            }

            let placements = resolve_layout(
                &lines_segments,
                shot.kind,
                width,
                height,
                base_font_size,
                options.font,
                shot_seed,
                options.settle_stretch,
                Some(&colors),
            );
            let glyphs = build_text_views(&placements, palette.ink);

            let watermark = if options.show_decor {
                shot.decor
                    .watermark
                    .as_ref()
                    .and_then(|watermark| build_watermark(watermark, base_font_size, width, height))
            } else {
                None
            };
            let fragments = if options.show_decor {
                build_fragment_views(&shot.decor.fragments, base_font_size, width, height)
            } else {
                Vec::new()
            };

            // A bridge shot has no type to reveal, so the camera breath may start
            // immediately — an instrumental gap should not hold a rigid frame.
            let reveal_done_time = if glyphs.is_empty() {
                shot.start_time
            } else {
                glyphs.iter().map(|glyph| glyph.settle_time).fold(0.0f64, f64::max)
            };

            ShotScene {
                shot: shot.clone(),
                blocks,
                glyphs,
                fragments,
                watermark,
                base_font_size,
                reveal_done_time,
                id_hash: hash_seed(&shot.id),
                shot_seed,
            }
        })
        .collect();

    ParagraphScene { paragraph, shots, width, height }
}

/// Compiles the program and builds every paragraph scene in one pass — the entry the view
/// calls when the lyric or the viewport changes.
pub fn build_scene(
    lines: &[folia_core::Line],
    seed: &str,
    whole_line: bool,
    palette: &Palette,
    options: &SceneOptions,
) -> (Program, Vec<ParagraphScene>) {
    let program = compile(lines, seed, whole_line);
    let scenes =
        (0..program.paragraphs.len()).map(|index| build_paragraph_scene(&program, index, palette, options)).collect();
    (program, scenes)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::styles::tempera::palette::{ColorMode, resolve_palette};
    use folia_core::{Line, Theme};

    fn lyric(text: &str, start: f64, end: f64) -> Line {
        let count = text.chars().count().max(1) as f64;
        let step = (end - start) / count;
        let words: Vec<folia_core::Word> = text
            .chars()
            .enumerate()
            .map(|(index, ch)| folia_core::Word {
                text: ch.to_string(),
                start: start + index as f64 * step,
                end: start + (index as f64 + 1.0) * step,
                syllables: None,
            })
            .collect();
        Line { words, start, end, text: text.to_owned(), ..Line::default() }
    }

    fn options<'a>(word_colors: &'a [folia_core::WordColor]) -> SceneOptions<'a> {
        SceneOptions {
            width: 800.0,
            height: 500.0,
            lyrics_font_scale: 1.0,
            font: folia_visualizer_core::core::Font::DEFAULT,
            show_decor: true,
            settle_stretch: 0.5,
            word_colors,
            gradient: None,
            static_mode: false,
        }
    }

    #[test]
    fn scene_builds_shots_with_blocks_and_glyphs() {
        let lines = vec![lyric("夜を駆ける", 0.0, 3.0), lyric("朝が来る", 4.0, 7.0)];
        let palette = resolve_palette(&Theme::MIDNIGHT, ColorMode::Mono, &[]);
        let (_program, scenes) = build_scene(&lines, "test-seed", false, &palette, &options(&[]));
        assert!(!scenes.is_empty(), "at least one paragraph");
        let total_shots: usize = scenes.iter().map(|scene| scene.shots.len()).sum();
        assert!(total_shots > 0, "shots exist");
        let first = &scenes[0].shots[0];
        assert!(!first.glyphs.is_empty(), "lyric glyphs laid out");
        assert!(first.reveal_done_time > 0.0);
    }

    #[test]
    fn scenes_are_deterministic() {
        let lines = vec![lyric("夜を駆ける", 0.0, 3.0)];
        let palette = resolve_palette(&Theme::MIDNIGHT, ColorMode::Mono, &[]);
        let (_p1, a) = build_scene(&lines, "seed", false, &palette, &options(&[]));
        let (_p2, b) = build_scene(&lines, "seed", false, &palette, &options(&[]));
        assert_eq!(a[0].shots[0].id_hash, b[0].shots[0].id_hash);
        assert_eq!(a[0].shots[0].glyphs.len(), b[0].shots[0].glyphs.len());
        assert_eq!(a[0].shots[0].base_font_size, b[0].shots[0].base_font_size);
    }

    #[test]
    fn keyword_colors_reach_the_glyph_views() {
        let lines = vec![lyric("光の中へ", 0.0, 3.0)];
        let palette = resolve_palette(&Theme::MIDNIGHT, ColorMode::Mono, &[]);
        let word_colors = [folia_core::WordColor { word: "光".to_string(), color: "#ff0000".to_string() }];
        let (_program, scenes) = build_scene(&lines, "seed", false, &palette, &options(&word_colors));
        let glyphs = &scenes[0].shots[0].glyphs;
        assert!(
            glyphs.iter().any(|glyph| glyph.layer == super::super::textview::GlyphLayer::Keyword),
            "keyword glyph surfaced"
        );
    }
}
