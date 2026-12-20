// Original tempera/temperaBlocks.ts: the block collection a composition drawer fills, plus
// the absolute-time motion that drives it. The port bakes group transforms into the mesh at
// build time — meshes are static — so the runtime pose is exactly translate / scale / rotate /
// alpha, applied per vertex at frame emission in the view.
use crate::seed_hash::hash01;

use super::motion::{clamp01, ease_enter, ease_in_out, shot_paced_duration};
use super::tgart::Mesh;

/// One composition block: a finished static mesh plus its entrance/motion metadata.
/// `delay`/`span` are fractions of the shot duration, resolved to seconds at update time.
#[derive(Default)]
pub struct Block {
    pub mesh: Mesh,
    pub base_x: f64,
    pub base_y: f64,
    pub base_alpha: f64,
    pub enter_dx: f64,
    pub enter_dy: f64,
    pub delay: f64,
    pub span: f64,
    /// Slow deterministic float once the item has landed; replaces the old audio pulse.
    pub drift: bool,
    pub drift_phase: f64,
    /// Opens the node horizontally from its pivot, used for hatch density reveals.
    pub grow: bool,
    /// Pivot the grow/drift scaling acts about — the shape's own centre, baked at build time.
    pub pivot: (f64, f64),
}

impl Block {
    pub fn new(mesh: Mesh) -> Self {
        Block { base_alpha: 1.0, span: 0.45, ..Block::default() }.with_mesh(mesh)
    }

    fn with_mesh(mut self, mesh: Mesh) -> Self {
        self.mesh = mesh;
        self
    }
}

/// What the composition context hands the drawer's `add`: port of TemperaBlockOptions.
#[derive(Default, Clone, Copy)]
pub struct BlockOptions {
    pub alpha: Option<f64>,
    pub enter_dx: Option<f64>,
    pub enter_dy: Option<f64>,
    pub delay: Option<f64>,
    pub span: Option<f64>,
    pub drift: bool,
    pub grow: bool,
}

/// The collection built for one shot.
pub struct Blocks {
    pub items: Vec<Block>,
    /// Direction the whole composition travels in; shared with the camera and transitions.
    pub flow_angle: f64,
    /// Per-item stagger distance only; the bulk of the hand-off travel belongs to the shot
    /// container, which moves the type along with the graphics.
    pub carry: f64,
}

impl Blocks {
    pub fn new(width: f64, height: f64, flow_angle: f64) -> Self {
        Blocks { items: Vec::new(), flow_angle, carry: width.max(height) * 0.09 }
    }

    /// The composition context's `add`: register a finished mesh with its motion metadata.
    pub fn add(&mut self, mesh: Mesh, options: BlockOptions, seed: u32) {
        // The original pivots only hatch fills and disc/ring fields on themselves; every
        // other node keeps pivot (0,0), so drift and grow act about the frame origin.
        let pivot = mesh.pivot.unwrap_or((0.0, 0.0));
        let index = self.items.len();
        self.items.push(Block {
            mesh,
            base_x: 0.0,
            base_y: 0.0,
            base_alpha: options.alpha.unwrap_or(1.0),
            enter_dx: options.enter_dx.unwrap_or(0.0),
            enter_dy: options.enter_dy.unwrap_or(0.0),
            delay: options.delay.unwrap_or(0.0),
            span: options.span.unwrap_or(0.45),
            drift: options.drift,
            drift_phase: hash01(seed, index as u32, 173) * std::f64::consts::TAU,
            grow: options.grow,
            pivot,
        });
    }
}

/// One resolved frame pose for a block, applied per vertex at emission.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BlockPose {
    pub alpha: f64,
    pub visible: bool,
    pub translate_x: f64,
    pub translate_y: f64,
    pub scale_x: f64,
    pub scale_y: f64,
    pub rotation: f64,
}

/// Per-item schedule in seconds, compressed into the lyric's pace budget so short shots
/// compress the whole stagger instead of dropping the late items.
fn schedule(items: &[Block], pace_duration: f64) -> Vec<(f64, f64)> {
    let budget = pace_duration.max(0.5);
    items
        .iter()
        .map(|item| {
            let raw_delay = shot_paced_duration(pace_duration, item.delay, 0.0, 1.4);
            let raw_span = shot_paced_duration(pace_duration, item.span, 0.7, 2.6);
            let compress = (budget / (raw_delay + raw_span)).min(1.0);
            (raw_delay * compress, raw_span * compress)
        })
        .collect()
}

/// Drives block motion from absolute time so seeks render the same frame. There is no exit
/// ramp: the shot container owns the hand-off slide, so the outgoing composition leaves as
/// one piece with its own type still attached to it.
pub fn update_time(blocks: &Blocks, time: f64, shot_start: f64, shot_end: f64, lyric_end: f64) -> Vec<BlockPose> {
    let duration = (shot_end - shot_start).max(0.2);
    let pace_duration = (lyric_end - shot_start).max(0.2);
    let progress = clamp01((time - shot_start) / duration);
    // A steady creep along the flow vector for the whole shot; the camera rides the same
    // axis, so the frame is always already moving when the next composition arrives.
    let creep = ease_in_out(progress) * blocks.carry * 0.35;
    let flow_x = blocks.flow_angle.cos();
    let flow_y = blocks.flow_angle.sin();
    let timing = schedule(&blocks.items, pace_duration);
    blocks
        .items
        .iter()
        .enumerate()
        .map(|(index, item)| {
            let (delay, span) = timing[index];
            let enter = ease_enter(clamp01((time - shot_start - delay) / span.max(1e-9)));
            let behind = (1.0 - enter) * blocks.carry - creep;
            let translate_x = item.base_x + item.enter_dx * (1.0 - enter) - flow_x * behind;
            let translate_y = item.base_y + item.enter_dy * (1.0 - enter) - flow_y * behind;
            // A slow float replaces the old audio pulse: deterministic, seek-safe, keeping
            // decor from looking frozen once the shot has settled.
            let float = if item.drift { 1.0 + (time * 0.5 + item.drift_phase).sin() * 0.02 } else { 1.0 };
            let scale_x = if item.grow { enter.max(0.0001) * float } else { float };
            let rotation = if item.drift { (time * 0.33 + item.drift_phase).sin() * 0.012 } else { 0.0 };
            BlockPose {
                alpha: item.base_alpha * enter,
                visible: enter > 0.001,
                translate_x,
                translate_y,
                scale_x,
                scale_y: float,
                rotation,
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::styles::tempera::tgart::fill_polygon;

    fn rect_mesh() -> Mesh {
        let mut mesh = Mesh::default();
        fill_polygon(
            &mut mesh,
            &[(0.0, 0.0), (10.0, 0.0), (10.0, 10.0), (0.0, 10.0)],
            &[],
            &crate::styles::tempera::tgart::Fill::Solid([1.0, 1.0, 1.0, 1.0]),
        );
        mesh
    }

    #[test]
    fn items_enter_over_their_span() {
        let mut blocks = Blocks::new(800.0, 500.0, std::f64::consts::FRAC_PI_2);
        blocks.add(rect_mesh(), BlockOptions { delay: Some(0.2), ..BlockOptions::default() }, 7);
        let early = update_time(&blocks, 0.1, 0.0, 4.0, 3.0);
        let late = update_time(&blocks, 3.5, 0.0, 4.0, 3.0);
        assert!(early[0].alpha < 0.05 || !early[0].visible, "not yet entered: {}", early[0].alpha);
        assert!(late[0].alpha > 0.9, "fully entered: {}", late[0].alpha);
    }

    #[test]
    fn blocks_travel_against_the_flow() {
        let mut blocks = Blocks::new(800.0, 500.0, std::f64::consts::FRAC_PI_2);
        blocks.add(rect_mesh(), BlockOptions::default(), 7);
        let poses = update_time(&blocks, 0.05, 0.0, 4.0, 3.0);
        // Early in the entrance the block sits displaced along the flow axis, sliding home.
        assert!(poses[0].translate_y.abs() > 1.0, "flow displacement present: {}", poses[0].translate_y);
    }

    #[test]
    fn grow_opens_from_zero_scale() {
        let mut blocks = Blocks::new(800.0, 500.0, 0.0);
        blocks.add(rect_mesh(), BlockOptions { grow: true, ..BlockOptions::default() }, 7);
        let poses = update_time(&blocks, 0.02, 0.0, 4.0, 3.0);
        assert!(poses[0].scale_x < 0.3, "grow starts closed: {}", poses[0].scale_x);
    }

    #[test]
    fn poses_are_deterministic_in_time() {
        let mut blocks = Blocks::new(800.0, 500.0, 0.7);
        blocks.add(rect_mesh(), BlockOptions { drift: true, ..BlockOptions::default() }, 7);
        assert_eq!(update_time(&blocks, 2.0, 0.0, 4.0, 3.0), update_time(&blocks, 2.0, 0.0, 4.0, 3.0));
    }
}
