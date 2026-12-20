//! The per-cue assets and per-frame computation of the original `createMetaphorRuntime`,
//! minus the GPU. A cue's set — layout, shape plan, collisions, packed glyph geometry and the
//! atlas — is built once and kept while its cue or an adjacent one is on screen. Everything the
//! frame needs beyond that (shape instances, camera matrix, uniforms) is a pure function of
//! playback time.
//!
//! One deliberate simplification over the original, noted in `porting/metaphor-breakdown.md`:
//! sets are built synchronously rather than in idle time — the glyph cell cache makes rebuilds
//! cheap after the first cues, and background preparation is the planned optimization.

use std::collections::HashMap;
use std::sync::Arc;

use folia_core::{Line, Theme};

use super::Rng;
use super::camera::{self, Pose};
use super::figures::{self, NoteGlyph};
use super::glyphs::{self, Atlas, GLYPH_WORLD, GlyphSource, NOTE_PREFIX};
use super::layout::{self, Layout, Token};
use super::palette::{self, Palette};
use super::program::{self, Cue, Program};
use super::shapes::{self, Collision, Shape};

/// One cue's assets: everything the field pass draws for it.
pub struct CueSet {
    pub layout: Layout,
    pub shapes: Vec<Shape>,
    pub collisions: Vec<Collision>,
    /// Glyph vertices, fifteen floats each: center 3, offset 2, uv 2, time 2, meta 3, tint 3.
    pub vertices: Vec<f32>,
    pub indices: Vec<u32>,
    pub atlas: Atlas,
    pub tinted: bool,
}

pub const VERTEX_STRIDE: usize = 15;

/// Notes never end: the shader reads t1 <= -10000 as the serif-annotation path.
const NOTE_END: f64 = -100000.0;

/// Corners: left-bottom, right-bottom, right-top, left-top — the original's order.
const CORNERS: [[f64; 2]; 4] = [[-1.0, -1.0], [1.0, -1.0], [1.0, 1.0], [-1.0, 1.0]];

/// One quad's input to the geometry packer: a lyric glyph or a note glyph.
struct Entry {
    key: String,
    x: f64,
    y: f64,
    size: f64,
    rot: f64,
    t0: f64,
    t1: f64,
    accent: bool,
    tint: Option<usize>,
    seed: f64,
}

/// Pack the glyph entries into vertices and indices, mirroring the original geometry builder.
fn pack_glyphs(
    entries: &[Entry],
    atlas: &Atlas,
    tints: &[[f32; 3]],
    accent_fallback: [f32; 3],
) -> (Vec<f32>, Vec<u32>) {
    let count = entries.len();
    let mut vertices = vec![0.0f32; count * 4 * VERTEX_STRIDE];
    let mut indices = Vec::with_capacity(count * 6);
    for (index, glyph) in entries.iter().enumerate() {
        let half = glyph.size * GLYPH_WORLD / 2.0;
        let (cos, sin) = (glyph.rot.cos(), glyph.rot.sin());
        let rect = atlas.rects.get(&glyph.key).copied().unwrap_or([0.0, 0.0, 0.0, 0.0]);
        let tint = glyph.tint.and_then(|at| tints.get(at)).copied().unwrap_or(accent_fallback);
        let meta = [glyph.seed as f32, if glyph.accent { 1.0 } else { 0.0 }, glyph.size as f32];
        for (corner, [cx, cy]) in CORNERS.iter().enumerate() {
            let vertex = (index * 4 + corner) * VERTEX_STRIDE;
            let offset_x = (cx * cos - cy * sin) * half;
            let offset_y = (cx * sin + cy * cos) * half;
            let u = if *cx < 0.0 { rect[0] } else { rect[2] };
            let v = if *cy > 0.0 { rect[1] } else { rect[3] };
            let data: [f32; VERTEX_STRIDE] = [
                glyph.x as f32,
                glyph.y as f32,
                0.0,
                offset_x as f32,
                offset_y as f32,
                u,
                v,
                glyph.t0 as f32,
                glyph.t1 as f32,
                meta[0],
                meta[1],
                meta[2],
                tint[0],
                tint[1],
                tint[2],
            ];
            vertices[vertex..vertex + VERTEX_STRIDE].copy_from_slice(&data);
        }
        let base = (index * 4) as u32;
        indices.extend_from_slice(&[base, base + 1, base + 2, base, base + 2, base + 3]);
    }
    (vertices, indices)
}

/// Byte offsets of each token inside the line text, scanning in order. Tokens tile the text,
/// so each is found at or after the cursor; a mismatch yields no offsets (and no keyword colors).
fn token_offsets(text: &str, tokens: &[Token]) -> Option<Vec<usize>> {
    let mut offsets = Vec::with_capacity(tokens.len());
    let mut cursor = 0usize;
    for token in tokens {
        if token.text.is_empty() {
            offsets.push(cursor);
            continue;
        }
        let at = text[cursor..].find(&token.text)? + cursor;
        offsets.push(at);
        cursor = at + token.text.len();
    }
    Some(offsets)
}

/// The original `collisionTimes`: sung cues collide on every third word onset (the first one
/// random among the first three, at most three collisions); interludes every few seconds.
fn collision_times(cue: &Cue, layout: &Layout, rng: &mut Rng) -> Vec<f64> {
    if cue.line_index >= 0 {
        let mut onsets: Vec<f64> = layout.words.iter().map(|word| word.t0).collect();
        onsets.sort_by(|a, b| a.total_cmp(b));
        onsets.dedup_by(|a, b| (*a - *b).abs() < 1e-9);
        // The original draws the random first index even when there are no onsets
        // (rng()*0), so empty lyric geometry does not shift the downstream stream.
        let first = (rng.next() * onsets.len().min(3) as f64) as usize;
        if onsets.is_empty() {
            return Vec::new();
        }
        return onsets
            .iter()
            .enumerate()
            .filter(|(index, _)| *index >= first && (index - first) % 3 == 0)
            .take(3)
            .map(|(_, onset)| *onset)
            .collect();
    }
    let mut times = Vec::new();
    let end = if cue.loop_seconds > 0.0 { cue.start + cue.loop_seconds } else { cue.end };
    let mut at = cue.start + shapes::COLLISION_APPROACH;
    while at < end - shapes::COLLISION_LIFE && times.len() < 12 {
        times.push(at);
        at += 5.0 + rng.next() * 4.0;
    }
    times
}

/// Per-song runtime: the compiled program, the shared glyph source and the live cue sets.
pub struct Runtime {
    pub program: Program,
    pub palette: Palette,
    seed: String,
    glyph_source: GlyphSource,
    sets: HashMap<usize, Arc<CueSet>>,
}

impl Runtime {
    pub fn new(
        lines: &[Line],
        seed: &str,
        title: &str,
        theme: &Theme,
        tuning: &crate::tuning::Values,
        intensity: u8,
    ) -> Self {
        let manifest = super::tuning::manifest();
        let program = program::compile_program(
            lines,
            &program::Options {
                seed,
                title,
                cut_pace: tuning.number(manifest, "cutPace") as f64,
                negative: tuning.flag(manifest, "negative"),
                transitions: tuning.flag(manifest, "transitions"),
                intensity,
            },
        );
        Runtime {
            program,
            palette: palette::resolve_palette(theme, tuning.flag(manifest, "flip")),
            seed: seed.to_owned(),
            glyph_source: GlyphSource::themed(theme, 300),
            sets: HashMap::new(),
        }
    }

    pub fn clear_sets(&mut self) {
        self.sets.clear();
    }

    /// The cue's set, building it when missing and dropping sets not adjacent to it.
    pub fn ensure_set(
        &mut self,
        cue_index: usize,
        lines: &[Line],
        theme: &Theme,
        tuning: &crate::tuning::Values,
        aspect: f64,
    ) -> Arc<CueSet> {
        if let Some(set) = self.sets.get(&cue_index) {
            return set.clone();
        }
        let set = Arc::new(self.build_set(cue_index, lines, theme, tuning, aspect));
        self.sets.insert(cue_index, set.clone());
        self.sets.retain(|index, _| (*index as i64 - cue_index as i64).abs() <= 1);
        set
    }

    fn build_set(
        &mut self,
        cue_index: usize,
        lines: &[Line],
        theme: &Theme,
        tuning: &crate::tuning::Values,
        aspect: f64,
    ) -> CueSet {
        let cue = &self.program.cues[cue_index];
        let mut rng = Rng::seeded(&format!("metaphor:{}:{}", self.seed, cue_index));
        let manifest = super::tuning::manifest();
        let line = if cue.line_index >= 0 { lines.get(cue.line_index as usize) } else { None };
        let tokens = match line {
            Some(line) => layout::build_tokens(line),
            None if !cue.text.is_empty() => layout::build_text_tokens(&cue.text, cue.start - 10.0),
            _ => Vec::new(),
        };
        let grapheme_texts: Vec<Vec<String>> = tokens.iter().map(|token| split_token_graphemes(token)).collect();
        let keyword = tuning.flag(manifest, "keywordColors");
        let tint_colors: Vec<Option<folia_core::Rgb>> = if keyword {
            line.map(|line| self.keyword_tints(&line.text, &tokens, theme)).unwrap_or_default()
        } else {
            Vec::new()
        };
        // Per-token tint table indices, deduplicated by color.
        let mut table: Vec<[f32; 3]> = Vec::new();
        let mut tints: Vec<Option<usize>> = Vec::with_capacity(tokens.len());
        for index in 0..tokens.len() {
            let tint = tint_colors.get(index).copied().flatten();
            tints.push(tint.map(|rgb| {
                let color = palette::keyword_color(rgb, &self.palette);
                table.iter().position(|entry| *entry == color).unwrap_or_else(|| {
                    table.push(color);
                    table.len() - 1
                })
            }));
        }
        let accents: Vec<bool> =
            tokens.iter().enumerate().map(|(index, token)| !token.space && tints[index].is_some()).collect();
        let layout = if tokens.iter().any(|token| !token.space) {
            let source = std::cell::RefCell::new(&mut self.glyph_source);
            let measure = |text: &str| source.borrow_mut().measure(text);
            let mut input = layout::LayoutInput {
                tokens: &tokens,
                composition: cue.composition,
                grapheme_texts: &grapheme_texts,
                measure: &measure,
                rng,
                accents: &accents,
                tints: &tints,
            };
            let layout = layout::build_layout(&mut input);
            // The rng stream continues where the layout left it, as in the original.
            rng = input.rng;
            layout
        } else {
            Layout {
                composition: layout::Composition::Block,
                glyphs: Vec::new(),
                words: Vec::new(),
                bounds: camera::EMPTY_STAGE,
            }
        };
        let interlude = cue.line_index < 0;
        let amount = tuning.number(manifest, "blobs") as f64;
        let blobs = shapes::plan_shapes(&layout.bounds, &mut rng, amount, interlude);
        let times = collision_times(cue, &layout, &mut rng);
        let collisions = shapes::plan_collisions(&layout.bounds, &mut rng, &times, amount, interlude);
        // The rng stream continues in the original's order: backdrop, then figures.
        let backdrop = figures::plan_backdrop(
            layout.bounds,
            &mut rng,
            amount,
            interlude,
            (cue.line_index + 1).max(0) as usize,
            cue.sing_start,
        );
        let planned = figures::plan_figures(layout.bounds, &mut rng, amount, interlude, aspect);
        // Backdrop halftone at the bottom, line art on top; droplet parents shift with the join.
        let shapes = shapes::join_shapes(&[&backdrop.shapes, &blobs, &planned.shapes]);
        let note_list: Vec<_> = backdrop.notes.iter().chain(planned.notes.iter()).cloned().collect();
        let notes: Vec<NoteGlyph> = {
            let source = std::cell::RefCell::new(&mut self.glyph_source);
            figures::layout_notes(&note_list, &mut |char| source.borrow_mut().measure(&format!("{NOTE_PREFIX}{char}")))
        };
        // Lyric glyphs first, then the notes (appearing at their born, ending never).
        let mut entries: Vec<Entry> = layout
            .glyphs
            .iter()
            .map(|glyph| Entry {
                key: glyph.cluster.clone(),
                x: glyph.x,
                y: glyph.y,
                size: glyph.size,
                rot: glyph.rot,
                t0: glyph.t0,
                t1: glyph.t1,
                accent: glyph.accent,
                tint: glyph.tint,
                seed: glyph.seed,
            })
            .collect();
        entries.extend(notes.iter().map(|note| Entry {
            key: format!("{NOTE_PREFIX}{}", note.key),
            x: note.x,
            y: note.y,
            size: note.size,
            rot: note.rot,
            t0: cue.start + note.born,
            t1: NOTE_END,
            accent: false,
            tint: None,
            seed: rng.next(),
        }));
        let chars: Vec<String> = entries.iter().map(|entry| entry.key.clone()).collect();
        let atlas = glyphs::build_atlas(&mut self.glyph_source, &chars);
        let (vertices, indices) = pack_glyphs(&entries, &atlas, &table, self.palette.accent);
        let tinted = layout.glyphs.iter().any(|glyph| glyph.accent);
        CueSet { layout, shapes, collisions, vertices, indices, atlas, tinted }
    }

    /// Per-token keyword colors, mirroring the original `keywordTints`: phrase ranges over the
    /// line text mapped to the tokens they overlap.
    fn keyword_tints(&self, text: &str, tokens: &[Token], theme: &Theme) -> Vec<Option<folia_core::Rgb>> {
        let ranges = folia_core::word_color_ranges(text, &theme.word_colors);
        let none = vec![None; tokens.len()];
        if ranges.is_empty() {
            return none;
        }
        let Some(offsets) = token_offsets(text, tokens) else { return none };
        let mut out = none;
        let mut range_index = 0usize;
        for (index, token) in tokens.iter().enumerate() {
            if token.space {
                continue;
            }
            let start = offsets[index];
            let end = start + token.text.len();
            while range_index < ranges.len() && ranges[range_index].range.end <= start {
                range_index += 1;
            }
            if let Some(range) = ranges.get(range_index)
                && range.range.start < end
            {
                out[index] = Some(range.color);
            }
        }
        out
    }
}

/// A token's per-grapheme texts, in the same order as its chars.
fn split_token_graphemes(token: &Token) -> Vec<String> {
    folia_lyrics::graphemes(&token.text).iter().map(|range| token.text[range.clone()].to_owned()).collect()
}

/// The camera matrix: perspective projection × view. The camera sits at (x, y, distance) rolled
/// around the view axis, looking straight at the plane — mirroring the original's three.js setup
/// with WebGPU's z in 0..1.
pub fn view_proj(pose: &Pose, aspect: f32) -> [[f32; 4]; 4] {
    let fov = (pose.fov as f32).to_radians();
    let near = 0.05f32;
    let far = 400.0f32;
    let f = 1.0 / (fov / 2.0).tan();
    // Column-major projection, WebGPU depth.
    let proj = [
        [f / aspect, 0.0, 0.0, 0.0],
        [0.0, f, 0.0, 0.0],
        [0.0, 0.0, far / (near - far), -1.0],
        [0.0, 0.0, near * far / (near - far), 0.0],
    ];
    let (x, y, distance) = (pose.x as f32, pose.y as f32, pose.distance as f32);
    let (c, s) = ((pose.roll as f32).cos(), (pose.roll as f32).sin());
    // view = R_z(-roll) × T(-position), row-major math stored column-major.
    let view =
        [[c, -s, 0.0, 0.0], [s, c, 0.0, 0.0], [0.0, 0.0, 1.0, 0.0], [-c * x - s * y, s * x - c * y, -distance, 1.0]];
    multiply(&proj, &view)
}

fn multiply(a: &[[f32; 4]; 4], b: &[[f32; 4]; 4]) -> [[f32; 4]; 4] {
    // Column-major matrices: out = a × b.
    let mut out = [[0.0f32; 4]; 4];
    for column in 0..4 {
        for row in 0..4 {
            out[column][row] = (0..4).map(|k| a[k][row] * b[column][k]).sum();
        }
    }
    out
}
