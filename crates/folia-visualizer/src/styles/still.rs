// Still (静止): the previous, current and next lines as static text under a vignette; redrawn only when the line changes.

use std::cell::Cell;

use folia_core::{Line, Lyrics, Theme};
use folia_visualizer_core::core::font::Weight;
use folia_visualizer_core::canvas::{Cache, Frame, Geometry, Path, Stroke, Text};
use folia_visualizer_core::core::{Color, Font, Point, Size, Vector};

use crate::{Scene, SceneState, color, measure};

const MAX_WIDTH: f32 = 896.0;
const SIDE_PADDING: f32 = 48.0;
const BOTTOM_PADDING: f32 = 64.0;
const GAP: f32 = 32.0;
const EMPTY_HEIGHT: f32 = 80.0;
const VIGNETTE_RINGS: usize = 48;

/// What a frame showed: the line index, canvas size and font scale (as bits).
type FrameKey = (Option<usize>, u32, u32, u32, u64, bool);

/// Geometry of the last drawn frame and what it showed.
#[derive(Default)]
pub struct StillCache {
    cache: Cache,
    key: Cell<Option<FrameKey>>,
}

/// One text block: content, pixel size, weight, colour and opacity.
struct Block<'a> {
    content: &'a str,
    size: f32,
    font: Font,
    color: Color,
    gap_above: f32,
}

/// Draws into `target`, redrawing only when the line, the size or the font scale changes.
pub fn draw(scene: &Scene<'_>, state: &SceneState, target: Size) -> Geometry {
    let index = current_index(scene.lyrics, scene.time);
    let key = Some((
        index,
        target.width.to_bits(),
        target.height.to_bits(),
        scene.font_scale.to_bits(),
        scene.layout_key(),
        scene.daylight,
    ));
    if state.still.key.replace(key) != key {
        state.still.cache.clear();
    }
    state.still.cache.draw( target, |frame| scene.paint(state, frame, target))
}

/// The vignette and the lines, laid out on a stage of `size`.
pub(crate) fn draw_stage(scene: &Scene<'_>, frame: &mut Frame, size: Size) {
    vignette(frame, size, scene.daylight);
    draw_lines(frame, scene, current_index(scene.lyrics, scene.time), size);
}

/// The line on screen: the latest one that has started, or the first before any has.
fn current_index(lyrics: &Lyrics, time: f64) -> Option<usize> {
    if lyrics.lines.is_empty() {
        return None;
    }
    Some(lyrics.line_at(time).unwrap_or(0))
}

fn draw_lines(frame: &mut Frame, scene: &Scene<'_>, index: Option<usize>, size: Size) {
    let Some(index) = index else { return };
    let max_width = (size.width - SIDE_PADDING * 2.0).clamp(1.0, MAX_WIDTH);
    let lines: Vec<Option<&Line>> = [-1_isize, 0, 1]
        .iter()
        .map(|offset| index.checked_add_signed(*offset).and_then(|i| scene.lyrics.lines.get(i)))
        .collect();

    let groups: Vec<Vec<Block<'_>>> = lines
        .iter()
        .enumerate()
        .map(|(slot, line)| line.map(|line| blocks(line, slot == 1, scene)).unwrap_or_default())
        .collect();
    let heights: Vec<f32> = groups
        .iter()
        .map(|group| {
            if group.is_empty() {
                return EMPTY_HEIGHT;
            }
            group
                .iter()
                .map(|block| block.gap_above + measure(block.content, block.size, block.font, max_width).height)
                .sum()
        })
        .collect();

    let total: f32 = heights.iter().sum::<f32>() + GAP * 2.0;
    let mut y = (size.height - BOTTOM_PADDING - total) / 2.0;
    for (group, height) in groups.iter().zip(&heights) {
        let mut block_y = y;
        for block in group {
            block_y += block.gap_above;
            frame.fill_text(Text {
                content: block.content.to_owned(),
                position: Point::new(size.width / 2.0, block_y),
                max_width,
                color: block.color,
                size: block.size.into(),
                font: block.font,
                align_x: folia_visualizer_core::core::text::Alignment::Center,
                align_y: folia_visualizer_core::core::alignment::Vertical::Top,
                ..Text::default()
            });
            block_y += measure(block.content, block.size, block.font, max_width).height;
        }
        y += height + GAP;
    }
}

/// The line's text and translation with the original sizes: 2.5rem / 1.5rem current, 1.875rem / 1.25rem around it.
fn blocks<'a>(line: &'a Line, current: bool, scene: &Scene<'_>) -> Vec<Block<'a>> {
    let theme: &Theme = scene.theme;
    let scale = scene.font_scale;
    let (text_size, text_weight, text_alpha) =
        if current { (40.0, Weight::Bold, 1.0) } else { (30.0, Weight::Semibold, 0.3) };
    let (sub_size, sub_weight, sub_alpha, sub_gap) =
        if current { (24.0, Weight::Medium, 0.8, 12.0) } else { (20.0, Weight::Normal, 0.3, 8.0) };

    let mut blocks = Vec::with_capacity(2);
    if !line.text.is_empty() {
        let color = color(theme.primary, text_alpha);
        blocks.push(Block {
            content: &line.text,
            size: text_size * scale,
            font: scene.typography.font(font(text_weight)),
            color,
            gap_above: 0.0,
        });
    }
    if let Some(translation) = line
        .translation
        .as_deref()
        .map(str::trim)
        .filter(|text| !text.is_empty())
        .filter(|_| !scene.typography.hide_subtitle)
    {
        let color = color(theme.secondary, sub_alpha);
        blocks.push(Block {
            content: translation,
            size: sub_size * scale * scene.typography.subtitle_scale,
            font: scene.typography.subtitle.unwrap_or_else(|| scene.typography.font(font(sub_weight))),
            color,
            gap_above: sub_gap,
        });
    }
    blocks
}

fn font(weight: Weight) -> Font {
    Font { weight, ..Font::DEFAULT }
}

pub fn manifest() -> crate::tuning::Manifest {
    crate::tuning::Manifest::plain("still_tuning", &[], &[])
}

/// `radial-gradient(ellipse at center, transparent, #000)`: 65% opacity at night, 30% in daylight.
fn vignette_opacity(daylight: bool) -> f32 {
    if daylight { 0.30 } else { 0.65 }
}

fn vignette(frame: &mut Frame, size: Size, daylight: bool) {
    let reach = std::f32::consts::SQRT_2;
    let step = reach / VIGNETTE_RINGS as f32;
    frame.with_save(|frame| {
        frame.translate(Vector::new(size.width / 2.0, size.height / 2.0));
        frame.scale_nonuniform(Vector::new(size.width / 2.0, size.height / 2.0));
        for ring in 0..VIGNETTE_RINGS {
            let radius = (ring as f32 + 0.5) * step;
            let alpha = radius / reach * vignette_opacity(daylight);
            let stroke = Stroke::default().with_width(step).with_color(Color { a: alpha, ..Color::BLACK });
            frame.stroke(&Path::circle(Point::ORIGIN, radius), stroke);
        }
    });
}

#[cfg(test)]
mod tests {
    use super::vignette_opacity;

    #[test]
    fn daylight_switches_the_vignette_opacity() {
        assert_eq!(vignette_opacity(false), 0.65);
        assert_eq!(vignette_opacity(true), 0.30);
    }
}
