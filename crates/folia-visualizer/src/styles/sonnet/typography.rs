// Original sonnet/sonnetTypographyLayout.ts: the layout orchestration — measurement with a
// cross-scene memoised cache, per-kind font scales and verticality, variant seeds, then the
// flow/poster placement and the decoration copies the non-tableau shots pin behind the hero.
use std::collections::{HashMap, VecDeque};

use folia_render_text::cosmic_text::{Align, Attrs, Buffer, Family, Metrics, Shaping, Weight};
use folia_render_text::font_system;

use super::flow_layouts::{self, FlowBox, FlowCtx};
use super::poster_blocks::{self, PosterBox};
use super::roles;
use super::roles::SegmentRole;
use super::types::{ParagraphKind, SemanticSegment, ShotKind};
use crate::seed_hash::hash_seed;

const MEASURE_CACHE_LIMIT: usize = 20000;
const GLYPH_EM: f64 = 1000.0;

/// The shared measurement cache — same memoisation as the original, oldest-first eviction.
pub struct Measurer {
    cache: HashMap<String, f64>,
    order: VecDeque<String>,
}

impl Default for Measurer {
    fn default() -> Self {
        Self::new()
    }
}

impl Measurer {
    pub fn new() -> Self {
        Measurer { cache: HashMap::new(), order: VecDeque::new() }
    }

    /// Advance width of `text` in pixels at `font_size` for `weight`, through the same shaping
    /// path the renderer rasterises with, so layout and drawing never disagree.
    pub fn measure(&mut self, text: &str, weight: u16, font_size: f64) -> f64 {
        let key = format!("{}|{}|{}", weight, font_size, text);
        if let Some(cached) = self.cache.get(&key) {
            return *cached;
        }
        let width = measure_raw(if text.is_empty() { " " } else { text }, weight) * font_size / GLYPH_EM;
        if self.cache.len() >= MEASURE_CACHE_LIMIT {
            if let Some(oldest) = self.order.pop_front() {
                self.cache.remove(&oldest);
            }
        }
        self.order.push_back(key.clone());
        self.cache.insert(key, width);
        width
    }
}

/// Raw advance in units of GLYPH_EM through cosmic-text shaping.
fn measure_raw(text: &str, weight: u16) -> f64 {
    let mut fonts = font_system().write().unwrap_or_else(std::sync::PoisonError::into_inner);
    let system = &mut *fonts;
    let metrics = Metrics::new(GLYPH_EM as f32, GLYPH_EM as f32);
    let mut buffer = Buffer::new(system, metrics);
    let attrs = Attrs::new().weight(Weight(weight)).family(Family::SansSerif);
    let mut view = buffer.borrow_with(system);
    view.set_size(None, None);
    view.set_text(text, &attrs, Shaping::Advanced, Some(Align::Left));
    view.shape_until_scroll(true);
    let advance: f32 = view.layout_runs().flat_map(|run| run.glyphs.iter().map(|glyph| glyph.w)).sum();
    advance as f64
}

/// The segment's grapheme characters, aligned with `segment.graphemes` (both come from the same
/// ranges split, so they are the same length).
fn grapheme_chars(segment: &SemanticSegment) -> Vec<String> {
    folia_lyrics::graphemes(&segment.text).iter().map(|range| segment.text[range.clone()].to_string()).collect()
}

fn is_cjk(text: &str) -> bool {
    text.chars().any(|c| {
        ('\u{4e00}'..='\u{9fff}').contains(&c)
            || ('\u{3040}'..='\u{30ff}').contains(&c)
            || ('\u{ac00}'..='\u{d7af}').contains(&c)
    })
}

/// Non-CJK multi-grapheme segments in vertical slots are laid horizontally and rotated instead.
fn should_rotate_non_cjk(segment: &SemanticSegment, vertical: bool) -> bool {
    vertical
        && grapheme_chars(segment).iter().filter(|item| !item.trim().is_empty()).count() > 1
        && !is_cjk(&segment.text)
}

fn vertical_text(segment: &SemanticSegment) -> String {
    let chars = grapheme_chars(segment);
    if chars.is_empty() {
        segment.text.chars().map(|c| c.to_string()).collect::<Vec<_>>().join("\n")
    } else {
        chars.join("\n")
    }
}

/// One placed segment: measurements, timing phases and final position, exactly the fields the
/// original hands to the scene builder.
#[derive(Debug, Clone)]
pub struct TypographyPlacement {
    pub segment_index: usize,
    pub display_text: String,
    pub vertical_display_text: Option<String>,
    pub role: SegmentRole,
    pub font_scale: f64,
    pub measured_width: f64,
    pub measured_height: f64,
    pub x: f64,
    pub y: f64,
    pub rotation: f64,
    pub enter_x: f64,
    pub enter_y: f64,
    pub vertical: bool,
    pub layout_horizontal: bool,
    pub timing_phase: f64,
}

#[derive(Clone)]
struct WorkingBox {
    index: usize,
    is_hero: bool,
    is_semi_hero: bool,
    display_text: String,
    vertical_display_text: Option<String>,
    vertical_measured_width: Option<f64>,
    vertical_measured_height: Option<f64>,
    vertical_font_scale: Option<f64>,
    font_scale: f64,
    vertical: bool,
    layout_horizontal: bool,
    rotation: f64,
    measured_width: f64,
    measured_height: f64,
    timing_phase: f64,
    x: f64,
    y: f64,
    enter_x: f64,
    enter_y: f64,
    role: Option<SegmentRole>,
}

/// The full typography layout for one shot: measurement, roles, placement and decorations.
/// `lines` are the paragraph's lines, each a list of semantic segments in display order.
#[allow(clippy::too_many_arguments)]
pub fn resolve_typography_layout(
    measurer: &mut Measurer,
    lines: &[Vec<SemanticSegment>],
    shot_kind: ShotKind,
    _paragraph_kind: ParagraphKind,
    width: f64,
    height: f64,
    base_font_size: f64,
    font_weight: Option<u16>,
) -> Vec<TypographyPlacement> {
    let segments: Vec<&SemanticSegment> = lines.iter().flatten().collect();
    if segments.is_empty() {
        return Vec::new();
    }
    let mut offset = 0usize;
    let mut hero_indices: Vec<usize> = Vec::new();
    let mut semi_hero_indices: Vec<usize> = Vec::new();
    for line_segs in lines {
        let refs: Vec<SemanticSegment> = line_segs.clone();
        let local_hero = roles::hero_index(&refs);
        hero_indices.push(offset + local_hero);
        for local in roles::semi_hero_indices(&refs, local_hero) {
            semi_hero_indices.push(offset + local);
        }
        offset += line_segs.len();
    }
    let owned: Vec<SemanticSegment> = segments.iter().map(|s| (*s).clone()).collect();
    let hero_index = roles::hero_index(&owned);
    let midpoints: Vec<f64> = owned.iter().map(|segment| (segment.start_time + segment.end_time) / 2.0).collect();
    let timeline_start = midpoints.iter().copied().fold(f64::INFINITY, f64::min);
    let timeline_end = midpoints.iter().copied().fold(f64::NEG_INFINITY, f64::max);
    let timeline_duration = timeline_end - timeline_start;
    let phases: Vec<f64> = midpoints
        .iter()
        .enumerate()
        .map(|(index, midpoint)| {
            if timeline_duration > 0.001 {
                (midpoint - timeline_start) / timeline_duration
            } else {
                index as f64 / (segments.len() - 1).max(1) as f64
            }
        })
        .collect();
    let hero_phase = phases.get(hero_index).copied().unwrap_or(0.5);
    let layout_variant_seed: usize = owned.iter().map(|seg| seg.text.trim().len().max(1)).sum::<usize>() + owned.len();
    let poster_layout_seed =
        hash_seed(&owned.iter().map(|segment| segment.text.clone()).collect::<Vec<_>>().join("\u{241f}"));
    let mut editorial_variant = (layout_variant_seed % 5) as u32;
    let ribbon_variant = (layout_variant_seed % 3) as u32;
    let tableau_variant = (layout_variant_seed % 4) as u32;
    let collage_variant = (layout_variant_seed % 3) as u32;
    let mut secondary_hero_index: i64 = -1;
    if editorial_variant == 3 && owned.len() > 2 {
        let mut best_score = f64::NEG_INFINITY;
        for (index, segment) in owned.iter().enumerate() {
            if index == hero_index || !segment.is_word_like || roles::visible_length(segment) == 0 {
                continue;
            }
            let distance_bonus = if (index as i64 - hero_index as i64).abs() > 1 { 50.0 } else { 0.0 };
            let score = roles::hero_score(segment) + distance_bonus;
            if score > best_score {
                best_score = score;
                secondary_hero_index = index as i64;
            }
        }
        if secondary_hero_index == -1 {
            editorial_variant = 0;
        }
    } else if editorial_variant == 3 {
        editorial_variant = 0;
    } else if editorial_variant == 4 && owned.len() < 2 {
        editorial_variant = 2;
    }
    let mut boxes: Vec<WorkingBox> = Vec::with_capacity(owned.len());
    for (index, segment) in owned.iter().enumerate() {
        let is_hero = hero_indices.contains(&index)
            || (index as i64 == secondary_hero_index
                && shot_kind == ShotKind::EditorialColumn
                && editorial_variant == 3);
        let is_semi_hero = semi_hero_indices.contains(&index) && !is_hero;
        let is_emphasized = is_hero || is_semi_hero;
        let hero_font_scale: f64;
        let support_font_scale: f64;
        let mut vertical = false;
        let mut rotation = 0.0f64;
        match shot_kind {
            ShotKind::EditorialColumn => {
                if editorial_variant == 3 {
                    hero_font_scale = 3.8;
                    support_font_scale = 1.3;
                } else if editorial_variant == 4 {
                    hero_font_scale = 4.2;
                    support_font_scale = 1.25;
                    vertical = is_emphasized;
                } else {
                    hero_font_scale = if editorial_variant == 2 { 3.2 } else { 4.0 };
                    support_font_scale = 1.2;
                    vertical = is_emphasized && editorial_variant != 2;
                }
            }
            ShotKind::TypeImpact => {
                hero_font_scale = 5.5;
                support_font_scale = 1.5;
            }
            ShotKind::FragmentCollage => {
                hero_font_scale = 3.2;
                support_font_scale = 1.35;
                vertical = is_semi_hero || index % 4 == 0;
            }
            ShotKind::TrackingRibbon => {
                hero_font_scale = 3.5;
                support_font_scale = 1.5;
            }
            ShotKind::MaskReveal => {
                hero_font_scale = 4.5;
                support_font_scale = 1.6;
                vertical = is_emphasized;
            }
            ShotKind::PosterBlocks => {
                hero_font_scale = 4.4;
                support_font_scale = 1.15;
            }
            _ => {
                hero_font_scale = 3.0;
                support_font_scale = 1.15;
                vertical = is_emphasized && (tableau_variant == 0 || tableau_variant == 1);
            }
        }
        let mut font_scale = if is_hero {
            hero_font_scale
        } else if is_semi_hero {
            (support_font_scale * 1.35).max(hero_font_scale * 0.72)
        } else {
            support_font_scale
        };
        let rotates_non_cjk = should_rotate_non_cjk(segment, vertical);
        if rotates_non_cjk {
            vertical = false;
            rotation += std::f64::consts::PI / 2.0;
        }
        let display_text = if vertical { vertical_text(segment) } else { segment.text.clone() };
        let render_role = if is_hero {
            SegmentRole::Hero
        } else if is_semi_hero {
            SegmentRole::SemiHero
        } else {
            SegmentRole::Support
        };
        let render_weight = roles::role_font_weight(font_weight, render_role);
        let mut target_font_size = base_font_size * font_scale;
        let horizontal_advance = if rotates_non_cjk {
            grapheme_chars(segment)
                .iter()
                .filter(|item| !item.trim().is_empty())
                .map(|item| measurer.measure(item, render_weight, target_font_size).max(target_font_size * 0.2))
                .sum()
        } else {
            measurer.measure(&display_text, render_weight, target_font_size)
        };
        let mut measured_width = if rotates_non_cjk { target_font_size * 1.2 } else { horizontal_advance };
        let mut measured_height = if rotates_non_cjk { horizontal_advance } else { target_font_size * 1.2 };
        if vertical {
            let column_chars: Vec<String> = {
                let chars = grapheme_chars(segment);
                if chars.is_empty() { segment.text.chars().map(|c| c.to_string()).collect() } else { chars }
            };
            let glyph_advances: Vec<f64> = column_chars
                .iter()
                .filter(|c| !c.trim().is_empty())
                .map(|c| measurer.measure(c, render_weight, target_font_size).max(target_font_size * 0.2))
                .collect();
            measured_width = glyph_advances.iter().copied().fold(0.0f64, f64::max).max(if glyph_advances.is_empty() {
                target_font_size
            } else {
                0.0
            });
            if glyph_advances.is_empty() {
                measured_width = target_font_size;
            }
            measured_height = column_chars.len().max(1) as f64 * target_font_size * 0.9;
        }
        let max_w = width * 0.82;
        let max_h = height * 0.82;
        let mut fit_scale = 1.0f64;
        if measured_width > max_w {
            fit_scale = fit_scale.min(max_w / measured_width);
        }
        if measured_height > max_h {
            fit_scale = fit_scale.min(max_h / measured_height);
        }
        if fit_scale < 1.0 {
            target_font_size *= fit_scale;
            font_scale *= fit_scale;
            measured_width *= fit_scale;
            measured_height *= fit_scale;
        }
        let mut poster_vertical_display_text = None;
        let mut poster_vertical_measured_width = None;
        let mut poster_vertical_measured_height = None;
        let mut poster_vertical_font_scale = None;
        if shot_kind == ShotKind::PosterBlocks && is_cjk(&segment.text) {
            let column_chars: Vec<String> = {
                let chars = grapheme_chars(segment);
                if chars.is_empty() { segment.text.chars().map(|c| c.to_string()).collect() } else { chars }
            };
            let glyph_advances: Vec<f64> = column_chars
                .iter()
                .filter(|c| !c.trim().is_empty())
                .map(|c| measurer.measure(c, render_weight, target_font_size).max(target_font_size * 0.2))
                .collect();
            let mut column_width = if glyph_advances.is_empty() {
                target_font_size
            } else {
                glyph_advances.iter().copied().fold(0.0f64, f64::max)
            };
            let mut column_height = column_chars.len().max(1) as f64 * target_font_size * 0.9;
            let vertical_fit = (max_w / column_width).min(max_h / column_height).min(1.0);
            column_width *= vertical_fit;
            column_height *= vertical_fit;
            poster_vertical_display_text = Some(vertical_text(segment));
            poster_vertical_measured_width = Some(column_width);
            poster_vertical_measured_height = Some(column_height);
            poster_vertical_font_scale = Some(font_scale * vertical_fit);
        }
        boxes.push(WorkingBox {
            index,
            is_hero,
            is_semi_hero,
            display_text,
            vertical_display_text: poster_vertical_display_text,
            vertical_measured_width: poster_vertical_measured_width,
            vertical_measured_height: poster_vertical_measured_height,
            vertical_font_scale: poster_vertical_font_scale,
            font_scale,
            vertical,
            layout_horizontal: true,
            rotation,
            measured_width,
            measured_height,
            timing_phase: phases[index],
            x: 0.0,
            y: 0.0,
            enter_x: 0.0,
            enter_y: 0.0,
            role: None,
        });
        let _ = hero_phase;
    }
    if hero_index < boxes.len() {
        if shot_kind == ShotKind::PosterBlocks {
            let mut poster_boxes: Vec<PosterBox> = boxes
                .iter()
                .map(|bx| {
                    let mut pb = PosterBox::blank();
                    pb.is_hero = bx.is_hero;
                    pb.is_semi_hero = bx.is_semi_hero;
                    pb.vertical_measured_width = bx.vertical_measured_width;
                    pb.vertical_measured_height = bx.vertical_measured_height;
                    pb.vertical_font_scale = bx.vertical_font_scale;
                    pb.font_scale = bx.font_scale;
                    pb.measured_width = bx.measured_width;
                    pb.measured_height = bx.measured_height;
                    pb
                })
                .collect();
            poster_blocks::layout_poster_blocks(&mut poster_boxes, width, height, base_font_size, poster_layout_seed);
            for (bx, pb) in boxes.iter_mut().zip(poster_boxes.iter()) {
                bx.font_scale = pb.font_scale;
                bx.measured_width = pb.measured_width;
                bx.measured_height = pb.measured_height;
                bx.x = pb.x;
                bx.y = pb.y;
                bx.rotation = pb.rotation;
                bx.vertical = pb.vertical;
                if pb.use_vertical_text {
                    bx.display_text = bx.vertical_display_text.clone().unwrap_or_else(|| bx.display_text.clone());
                }
                bx.layout_horizontal = pb.layout_horizontal;
                bx.enter_x = pb.enter_x;
                bx.enter_y = pb.enter_y;
            }
        } else {
            let (flow_gap, stack_gap) = flow_layouts::flow_gaps(base_font_size);
            let mut flow_boxes: Vec<FlowBox> = boxes
                .iter()
                .map(|bx| FlowBox {
                    index: bx.index,
                    is_hero: bx.is_hero,
                    is_semi_hero: bx.is_semi_hero,
                    font_scale: bx.font_scale,
                    measured_width: bx.measured_width,
                    measured_height: bx.measured_height,
                    vertical: bx.vertical,
                    layout_horizontal: bx.layout_horizontal,
                    rotation: bx.rotation,
                    x: bx.x,
                    y: bx.y,
                    enter_x: bx.enter_x,
                    enter_y: bx.enter_y,
                })
                .collect();
            {
                let mut ctx = FlowCtx { boxes: &mut flow_boxes, hero_index, width, height, flow_gap, stack_gap };
                match shot_kind {
                    ShotKind::QuietTableau => flow_layouts::layout_quiet_tableau(&mut ctx, tableau_variant),
                    ShotKind::TrackingRibbon => flow_layouts::layout_tracking_ribbon(&mut ctx, ribbon_variant),
                    ShotKind::EditorialColumn => {
                        flow_layouts::layout_editorial_column(&mut ctx, editorial_variant, secondary_hero_index)
                    }
                    ShotKind::FragmentCollage => flow_layouts::layout_fragment_collage(&mut ctx, collage_variant),
                    _ => flow_layouts::layout_cross_stack(&mut ctx),
                }
            }
            for (bx, fb) in boxes.iter_mut().zip(flow_boxes.iter()) {
                bx.font_scale = fb.font_scale;
                bx.x = fb.x;
                bx.y = fb.y;
                bx.enter_x = fb.enter_x;
                bx.enter_y = fb.enter_y;
            }
        }
        let hero_box = &mut boxes[hero_index];
        hero_box.enter_x = 0.0;
        hero_box.enter_y = height * 0.15;
        let mut decorations: Vec<WorkingBox> = Vec::new();
        if shot_kind != ShotKind::QuietTableau && shot_kind != ShotKind::PosterBlocks {
            let hero_positions: Vec<(f64, f64, f64)> =
                boxes.iter().filter(|b| b.is_hero).map(|b| (b.x, b.y, b.font_scale)).collect();
            let hero_sources: Vec<WorkingBox> = boxes.iter().filter(|b| b.is_hero).cloned().collect();
            for (idx, h_box) in hero_sources.iter().enumerate() {
                let mut decoration = h_box.clone();
                decoration.is_hero = false;
                decoration.is_semi_hero = false;
                decoration.role = Some(SegmentRole::Decoration);
                decoration.font_scale = (h_box.font_scale * 3.5).clamp(2.8, 5.5);
                decoration.vertical = false;
                decoration.x = h_box.x - width * (0.1 - idx as f64 * 0.03);
                decoration.y = h_box.y - height * (0.05 - idx as f64 * 0.02);
                decoration.rotation = -0.15 + if idx % 2 == 0 { 0.0 } else { 0.05 };
                decoration.enter_x = -width * 0.05;
                decoration.enter_y = -height * 0.05;
                decorations.push(decoration);
            }
            if boxes.len() > 1 && !hero_positions.is_empty() {
                let last = boxes.last().expect("nonempty");
                let source = if last.is_hero { boxes[0].clone() } else { last.clone() };
                let mut decoration = source;
                decoration.is_hero = false;
                decoration.is_semi_hero = false;
                decoration.role = Some(SegmentRole::Decoration);
                decoration.font_scale = (hero_positions[0].2 * 2.2).clamp(1.8, 3.5);
                decoration.vertical = false;
                decoration.x = hero_positions[0].0 + width * 0.25;
                decoration.y = hero_positions[0].1 + height * 0.15;
                decoration.rotation = 0.08;
                decoration.enter_x = width * 0.05;
                decoration.enter_y = height * 0.05;
                decorations.push(decoration);
            }
        }
        // The original unshifts decorations in front: they render first, behind everything.
        decorations.append(&mut boxes);
        boxes = decorations;
    }
    boxes
        .iter()
        .map(|bx| TypographyPlacement {
            segment_index: bx.index,
            display_text: bx.display_text.clone(),
            vertical_display_text: bx.vertical_display_text.clone(),
            role: bx.role.unwrap_or(if bx.is_hero {
                SegmentRole::Hero
            } else if bx.is_semi_hero {
                SegmentRole::SemiHero
            } else {
                SegmentRole::Support
            }),
            font_scale: bx.font_scale,
            measured_width: bx.measured_width,
            measured_height: bx.measured_height,
            x: bx.x,
            y: bx.y,
            rotation: bx.rotation,
            enter_x: bx.enter_x,
            enter_y: bx.enter_y,
            vertical: bx.vertical,
            layout_horizontal: bx.layout_horizontal,
            timing_phase: bx.timing_phase,
        })
        .collect()
}
