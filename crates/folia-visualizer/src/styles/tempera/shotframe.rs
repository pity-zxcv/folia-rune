// Original tempera/temperaShotFrame.ts: 单个 shot 的逐帧姿态 — 镜头位移与呼吸、shot 之间的
// 推入推出交接、逐字运动。Only absolute playback time is read; no state is held. In the Rust
// port the pixi mutations become a pure pose evaluation the renderer consumes.
use super::camera::{breath_weight, camera_breath, camera_frame};
use super::motion::{EnterInput, GlyphMotion, clamp01, ease_enter, ease_in_out, glyph_motion, shot_paced_duration};
use super::textview::GlyphView;
use super::types::Shot;

/// How light the furthest glyphs get: their opacity at depth 0.
const FAR_GLYPH_ALPHA: f64 = 0.5;
/// The floor of that fade at 歌词远近 2x, so the furthest glyphs stay readable.
const MIN_GLYPH_SHADE: f64 = 0.2;
/// Glyph parallax: share of the camera travel the nearest glyphs add on top, and the furthest give back.
const GLYPH_LEAD_NEAR: f64 = 0.5;
const GLYPH_LAG_FAR: f64 = 0.4;
/// The most a glyph's parallax may move it off its laid-out spot, as a share of the short side.
const GLYPH_PARALLAX_CAP: f64 = 0.07;

/// 移镜头: the four directions a shot's content can slide in; each shot picks one by its id.
const PAN_DIRECTIONS: [(f64, f64); 4] = [(0.0, -1.0), (0.0, 1.0), (-1.0, 0.0), (1.0, 0.0)];
/// How far back along its direction each shot starts (share of the height) and how long it takes to arrive.
const RISE_ENTER: f64 = 0.2;
const RISE_ENTER_SECONDS: f64 = 0.9;
/// The slow climb that follows, across the whole shot, as a share of the height.
const RISE_DRIFT: f64 = 0.18;

/// How long a finished shot keeps sliding out while the next one is already sliding in. The
/// overlap is the whole point: two compositions share the frame and the outgoing one carries
/// the eye into the incoming one instead of being cut away.
pub fn shot_handoff(shot: &Shot) -> f64 {
    shot_paced_duration(shot.end_time - shot.start_time, 0.3, 0.4, 1.1)
}

pub fn shot_exit(shot: &Shot, time: f64) -> f64 {
    clamp01((time - shot.end_time) / shot_handoff(shot))
}

/// The container-level pose of one shot at a time: position relative to its base, alpha,
/// scale, rotation, and the parallax offset the depth layers consume.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ShotPose {
    pub camera_x: f64,
    pub camera_y: f64,
    pub alpha: f64,
    pub scale: f64,
    pub rotation: f64,
    /// What the depth layers receive: camera travel scaled by the parallax strength.
    pub parallax_x: f64,
    pub parallax_y: f64,
}

/// One glyph's resolved pose for the frame, shadows and echoes included.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct GlyphPose {
    pub visible: bool,
    pub x: f64,
    pub y: f64,
    pub alpha: f64,
    pub scale_x: f64,
    pub scale_y: f64,
    pub rotation: f64,
    pub shadow_alpha: f64,
    /// Echo trail: `(x, y, alpha)` per echo, deepest first; empty when the trail is off.
    pub echoes: [(f64, f64, f64); 4],
    pub echo_count: usize,
}

pub struct ShotFrameInput<'a> {
    pub shot: &'a Shot,
    pub id_hash: u32,
    pub reveal_done_time: f64,
    pub time: f64,
    pub width: f64,
    pub height: f64,
    pub camera_intensity: f64,
    pub glyph_motion: f64,
    /// 'calm' | 'chaotic' | anything else for the default.
    pub animation_intensity: &'a str,
    /// 墨染奥行's share, 0..1: the camera pan, the parallax and the glyph depth scale with it.
    pub depth_mix: f64,
    pub depth_pan: f64,
    pub depth_of_field: f64,
    pub glyph_depth: f64,
    /// Motion echoes allocated for this scene: 2 with decor in motion, 0 otherwise.
    pub echo_count: usize,
}

fn animation_scale(intensity: &str) -> f64 {
    match intensity {
        "calm" => 0.65,
        "chaotic" => 1.35,
        _ => 1.0,
    }
}

/// The shot-level pose: camera keyframes plus breath, hand-off push, pan drift.
pub fn shot_pose(input: &ShotFrameInput) -> ShotPose {
    let shot = input.shot;
    let duration = (shot.end_time - shot.start_time).max(0.001);
    let raw_progress = (input.time - shot.start_time) / duration;
    let scale = animation_scale(input.animation_intensity);
    let camera = input.camera_intensity * scale;
    let mut frame = camera_frame(shot, raw_progress);

    let weight = breath_weight(input.time, input.reveal_done_time, 1.2);
    if weight > 0.0 {
        let phase = (input.id_hash % 1024) as f64 / 1024.0 * std::f64::consts::TAU;
        let breath = camera_breath(input.time, phase);
        frame.x += breath.x * weight;
        frame.y += breath.y * weight;
        frame.scale += breath.scale * weight;
        frame.rotation += breath.rotation * weight;
    }

    // Hand-off: the shot arrives from upstream on its own flow vector and, once it is over,
    // keeps travelling downstream out of frame. Both shots run this at the same time during
    // the overlap, so the outgoing composition visibly pushes past the incoming one.
    let handoff = shot_handoff(shot);
    let span = input.width.max(input.height);
    // The arrival is front-loaded on purpose: the glyphs start revealing on the shot's own
    // timeline, so a slow entrance would expose type that is still off frame.
    let enter = ease_enter(clamp01((input.time - shot.start_time) / (handoff * 0.8)));
    let exit = ease_in_out(shot_exit(shot, input.time));
    let travel = exit * span * 0.55 - (1.0 - enter) * span * 0.32;
    // 移镜头: every shot slides in along one of four directions picked per shot, then keeps
    // drifting the same way until it hands off.
    let (pan_x, pan_y) = PAN_DIRECTIONS[((input.id_hash >> 5) % 4) as usize];
    let pan_enter = 1.0 - ease_enter(clamp01((input.time - shot.start_time) / RISE_ENTER_SECONDS));
    let pan = (pan_enter * RISE_ENTER + (0.5 - clamp01(raw_progress)) * RISE_DRIFT)
        * input.height
        * camera
        * input.depth_mix
        * input.depth_pan;
    let camera_x = frame.x * input.width * camera + shot.flow_angle.cos() * travel - pan_x * pan;
    let camera_y = frame.y * input.height * camera + shot.flow_angle.sin() * travel - pan_y * pan;
    let parallax = input.depth_mix * input.depth_of_field;
    ShotPose {
        camera_x,
        camera_y,
        // Opaque on the way in: this is a push, not a dissolve. Only the exit fades.
        alpha: 1.0 - exit,
        scale: (1.0 + (frame.scale - 1.0) * camera) * (1.0 - exit * 0.08),
        rotation: frame.rotation * camera,
        parallax_x: camera_x * parallax,
        parallax_y: camera_y * parallax,
    }
}

/// 字号即远近: one glyph's pose — big glyphs sit in front and lead the camera, small ones sit
/// back, lag it and fade toward the paper.
pub fn glyph_pose(glyph: &GlyphView, camera_x: f64, camera_y: f64, input: &ShotFrameInput) -> GlyphPose {
    let motion = input.glyph_motion * animation_scale(input.animation_intensity);
    let enter_input = EnterInput {
        enter_x: glyph.enter_x,
        enter_y: glyph.enter_y,
        enter_rotation: glyph.enter_rotation,
        enter_scale: glyph.enter_scale,
    };
    let motion_input = GlyphMotion {
        start_time: glyph.start_time,
        settle_time: glyph.settle_time,
        end_time: glyph.end_time,
        rotation: glyph.rotation,
        enter_style: glyph.enter_style,
        release_time: glyph.release_time,
        tracking_x: glyph.tracking_x,
        tracking_y: glyph.tracking_y,
        input: &enter_input,
    };
    let frame = glyph_motion(&motion_input, input.time, motion);
    let cap = input.width.min(input.height) * GLYPH_PARALLAX_CAP;
    let glyph_depth = input.depth_mix * input.glyph_depth;
    let lead = (glyph.depth * (GLYPH_LEAD_NEAR + GLYPH_LAG_FAR) - GLYPH_LAG_FAR) * glyph_depth;
    // Capped: the layout never budgeted for this, so a big camera offset must not carry a
    // glyph off the frame.
    let depth_x = (camera_x * lead).clamp(-cap, cap);
    let depth_y = (camera_y * lead).clamp(-cap, cap);
    let shade = (1.0 - (1.0 - FAR_GLYPH_ALPHA) * (1.0 - glyph.depth) * glyph_depth).max(MIN_GLYPH_SHADE);
    let x = glyph.x + frame.x + depth_x;
    let y = glyph.y + frame.y + depth_y;

    // Echoes trail further back along the entrance vector the deeper they sit.
    let echo_visible = frame.visible && frame.echo_alpha > 0.004;
    let mut echoes = [(0.0, 0.0, 0.0); 4];
    let mut echo_count = 0;
    if echo_visible {
        for index in 0..input.echo_count.min(4) {
            let depth = 1.0 + index as f64 * 0.85;
            echoes[index] = (
                glyph.x + depth_x + frame.echo_x * depth,
                glyph.y + depth_y + frame.echo_y * depth,
                frame.echo_alpha * shade / (index as f64 + 1.4),
            );
            echo_count += 1;
        }
    }
    GlyphPose {
        visible: frame.visible,
        x,
        y,
        alpha: frame.alpha * shade,
        scale_x: frame.scale_x,
        scale_y: frame.scale_y,
        rotation: frame.rotation,
        shadow_alpha: frame.alpha * shade * 0.34,
        echoes,
        echo_count,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::styles::tempera::types::{CameraKey, DecorSpec, TemperaShotKind};

    fn shot() -> Shot {
        Shot {
            id: "s".to_string(),
            kind: TemperaShotKind::SightMark,
            start_time: 1.0,
            end_time: 5.0,
            lyric_end_time: 4.0,
            slices: Vec::new(),
            is_bridge: false,
            camera: CameraKey { x: 0.0, y: 0.0, zoom: 1.0, rotation: 0.0 },
            camera_end: CameraKey { x: 0.1, y: -0.05, zoom: 1.1, rotation: 0.02 },
            flow_angle: 0.0,
            decor: DecorSpec::default(),
        }
    }

    fn input(shot: &Shot, time: f64) -> ShotFrameInput<'_> {
        ShotFrameInput {
            shot,
            id_hash: 42,
            reveal_done_time: 3.0,
            time,
            width: 800.0,
            height: 500.0,
            camera_intensity: 1.0,
            glyph_motion: 1.0,
            animation_intensity: "normal",
            depth_mix: 1.0,
            depth_pan: 1.0,
            depth_of_field: 1.0,
            glyph_depth: 1.0,
            echo_count: 2,
        }
    }

    #[test]
    fn shot_arrives_off_frame_and_settles() {
        let shot = shot();
        let early = shot_pose(&input(&shot, 1.05));
        let settled = shot_pose(&input(&shot, 3.0));
        assert!(early.camera_x.abs() > settled.camera_x.abs() || early.alpha < 1.0, "arrival in progress");
        assert_eq!(settled.alpha, 1.0, "push not dissolve: fully opaque mid-shot");
    }

    #[test]
    fn exit_fades_and_travels() {
        let shot = shot();
        let exiting = shot_pose(&input(&shot, 5.5));
        assert!(exiting.alpha < 1.0 && exiting.alpha > 0.0, "mid-exit fade: {}", exiting.alpha);
        assert!(exiting.camera_x > 0.0, "travelling downstream along flow");
    }

    #[test]
    fn pan_direction_is_stable_per_shot() {
        let shot = shot();
        let a = shot_pose(&input(&shot, 1.2));
        let b = shot_pose(&input(&shot, 1.2));
        assert_eq!(a.camera_x, b.camera_x);
    }
}
