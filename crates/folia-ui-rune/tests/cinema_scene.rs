//! The cinema scene state machine against cinemaScene.ts semantics.

use folia_ui_rune::cinema_scene::*;

fn input(dt: f64, running: bool) -> FrameInput {
    FrameInput {
        dt,
        running,
        power: 0.5,
        bass: 0.5,
        lights_up: false,
        still: false,
        curtains_on_pause: true,
        cove: [1.0, 0.5, 0.25],
        camera_position: [0.0, 4.0, 18.0],
        camera_fov_deg: 36.0,
        buffer_height: 800.0,
    }
}

#[test]
fn changeover_only_progresses_while_running() {
    let mut state = CinemaSceneState::new();
    state.set_reel_lights(&[[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]], true);
    assert_eq!(state.update(&input(0.5, false)).change, 1.0, "paused: change snaps to 1");
    state.set_reel_lights(&[[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]], true);
    let first = state.update(&input(0.5, true)).change;
    assert!((first - 0.5 / 1.7).abs() < 1e-9, "change {first}");
}

#[test]
fn first_screen_sample_is_taken_as_it_is() {
    let mut state = CinemaSceneState::new();
    // No reel lights at all: everything black. The first live sample must appear at full
    // weight immediately (live starts at the target, not eased from black).
    state.set_screen_light(Some(&[[0.5, 0.0, 0.0], [0.0, 0.5, 0.0], [0.0, 0.0, 0.5]]));
    let uniforms = state.update(&input(1.0 / 60.0, true));
    // live_weight eases toward 1 at rate 2 — after one frame it is small, but live itself
    // already sits at the target, so the screen light is dominated by the sample colours.
    assert!(uniforms.screen_l[0] > uniforms.screen_l[1], "red third dominates: {:?}", uniforms.screen_l);
}

#[test]
fn beam_gain_held_against_bright_covers() {
    let mut state = CinemaSceneState::new();
    state.set_reel_lights(&[[0.1, 0.1, 0.1], [0.1, 0.1, 0.1], [0.1, 0.1, 0.1]], false);
    let dim = state.update(&input(1.0 / 60.0, true)).beam_gain;
    let mut state = CinemaSceneState::new();
    state.set_reel_lights(&[[1.0, 1.0, 1.0], [1.0, 1.0, 1.0], [1.0, 1.0, 1.0]], false);
    let bright = state.update(&input(1.0 / 60.0, true)).beam_gain;
    assert!(bright < dim, "bright cover dims the beam: {bright} vs {dim}");
}

#[test]
fn day_washes_screen_light_out() {
    // lightsUp brings the house lights up over time; the screen's light gains the flat
    // day term (day * 0.32) and the house uniform rises toward 1.7.
    let mut state = CinemaSceneState::new();
    state.set_reel_lights(&[[0.5, 0.5, 0.5], [0.5, 0.5, 0.5], [0.5, 0.5, 0.5]], false);
    let mut frame = input(0.1, true);
    frame.lights_up = true;
    let mut last = state.update(&frame);
    for _ in 0..200 {
        last = state.update(&frame);
    }
    assert!(last.day > 0.9, "day {}", last.day);
    assert!(last.house > 1.5, "house {}", last.house);
}

#[test]
fn curtains_open_close_poses_tracked() {
    let mut state = CinemaSceneState::new();
    // A long pause with curtainsOnPause closes the curtains; poses move and dirty flags fire.
    let mut frame = input(0.1, false);
    frame.curtains_on_pause = true;
    let mut dirty_seen = false;
    for _ in 0..120 {
        state.update(&frame);
        dirty_seen |= state.curtains_dirty;
    }
    assert!(dirty_seen, "curtains moved during the intermission");
    let (left, _right) = state.curtain_poses();
    assert!(left.top > 0.5, "left curtain mostly closed: {}", left.top);
}

#[test]
fn focus_is_distance_to_screen_centre() {
    let mut state = CinemaSceneState::new();
    let uniforms = state.update(&input(1.0 / 60.0, true));
    // camera at (0, 4, 18), screen centre y 4.885: hypot(0, -0.885, 18).
    let expected = (0.885_f64.powi(2) + 18.0_f64.powi(2)).sqrt();
    assert!((uniforms.focus - expected).abs() < 1e-9);
}
