//! Replicates `test/unit/stores/wallHandoffStore.test.ts` plus the pure
//! geometry of wallHandoff.ts and the bravais half of the handoff hook.

use folia_ui_rune::wall_handoff::*;

const TIMING: WallHandoffTiming = WallHandoffTiming {
    wave_ms: 780.0,
    fade_ms: 180.0,
    open_ms: 400.0,
    close_timeout_ms: 1200.0,
    wait_timeout_ms: 1600.0,
};

#[test]
fn into_lattice_closes_waits_for_both_flips_then_ends() {
    let (session, timer) = begin_wall_handoff(
        1,
        WallHandoffDirection::ToLattice,
        WallHandoffMode::Flip,
        Some(true),
        TIMING,
    );
    assert_eq!(session.phase, WallHandoffPhase::Closing);
    assert_eq!(session.see_through, Some(true));
    assert_eq!(timer, WallHandoffTimer::CloseTimeoutIn(1200.0));
    assert_eq!(
        resolve_wall_handoff_role(session.direction, WallHandoffSide::Home),
        WallHandoffRole::Out
    );
    assert_eq!(
        resolve_wall_handoff_role(session.direction, WallHandoffSide::Lattice),
        WallHandoffRole::In
    );

    // Home reports first: still closing, wave not started.
    let step = mark_home_ready(&session, Some((320.0, 240.0)), None, false, None, 100.0);
    let session = step.session.unwrap();
    assert_eq!(session.phase, WallHandoffPhase::Closing);
    assert!(!step.wave_started);

    // Lattice reports: the wave starts from the reported origin.
    let step = mark_lattice_ready(&session, 100.0);
    let session = step.session.unwrap();
    assert!(step.wave_started);
    assert_eq!(session.phase, WallHandoffPhase::Flipping);
    assert_eq!(session.origin, Some((320.0, 240.0)));
    assert_eq!(session.started_at, Some(100.0));
    assert_eq!(step.timer, WallHandoffTimer::FinishIn(780.0));

    // The wave timer ends the session outright (to-lattice).
    let end = wave_finished(&session);
    assert!(end.session.is_none());
}

#[test]
fn into_lattice_starts_wave_on_close_timeout() {
    let (session, _) = begin_wall_handoff(
        1,
        WallHandoffDirection::ToLattice,
        WallHandoffMode::Flip,
        Some(false),
        TIMING,
    );
    let step = mark_home_ready(&session, Some((10.0, 20.0)), None, false, None, 50.0);
    let session = step.session.unwrap();
    // Lattice never reports; the timeout fires.
    let step = close_timeout_fired(&session, 1200.0);
    let session = step.session.unwrap();
    assert_eq!(session.phase, WallHandoffPhase::Flipping);
    assert_eq!(session.origin, Some((10.0, 20.0)));
}

#[test]
fn into_lattice_fade_cross_fades_once_lattice_is_drawn() {
    let (session, _) = begin_wall_handoff(
        1,
        WallHandoffDirection::ToLattice,
        WallHandoffMode::Fade,
        Some(false),
        TIMING,
    );
    assert_eq!(session.phase, WallHandoffPhase::Closing);
    assert!(session.home_ready);
    let step = mark_lattice_ready(&session, 10.0);
    assert_eq!(step.session.unwrap().phase, WallHandoffPhase::Flipping);
    assert_eq!(step.timer, WallHandoffTimer::FinishIn(180.0));
}

#[test]
fn back_home_waits_flips_from_lattice_origin_opens_then_ends() {
    let (session, timer) = begin_wall_handoff(
        1,
        WallHandoffDirection::FromLattice,
        WallHandoffMode::Flip,
        None,
        TIMING,
    );
    assert_eq!(session.phase, WallHandoffPhase::Waiting);
    assert_eq!(timer, WallHandoffTimer::WaitTimeoutIn(1600.0));

    // Home reports ready; lattice peer supplies the origin.
    let step = mark_home_ready(&session, None, Some(true), false, Some((700.0, 300.0)), 200.0);
    let session = step.session.unwrap();
    assert!(step.wave_started);
    assert_eq!(session.phase, WallHandoffPhase::Flipping);
    assert_eq!(session.origin, Some((700.0, 300.0)));
    assert_eq!(session.see_through, Some(true));
    assert_eq!(step.timer, WallHandoffTimer::OpenIn(780.0));

    // The wave ends into opening, then opening finishes the session.
    let opening = wave_finished(&session);
    let session = opening.session.unwrap();
    assert_eq!(session.phase, WallHandoffPhase::Opening);
    assert_eq!(opening.timer, WallHandoffTimer::FinishIn(400.0));
}

#[test]
fn back_home_falls_back_to_fade_when_reduced() {
    let (session, _) = begin_wall_handoff(
        1,
        WallHandoffDirection::FromLattice,
        WallHandoffMode::Flip,
        None,
        TIMING,
    );
    let step = mark_home_ready(&session, None, Some(false), true, None, 100.0);
    let session = step.session.unwrap();
    assert_eq!(session.mode, WallHandoffMode::Fade);
    assert_eq!(session.phase, WallHandoffPhase::Flipping);
    assert_eq!(step.timer, WallHandoffTimer::FinishIn(180.0));
    // A fade has no opening phase: the wave ends the session.
    assert!(wave_finished(&session).session.is_none());
}

#[test]
fn back_home_gives_up_on_wait_timeout() {
    let (session, _) = begin_wall_handoff(
        1,
        WallHandoffDirection::FromLattice,
        WallHandoffMode::Flip,
        None,
        TIMING,
    );
    assert!(wait_timeout_fired(&session).session.is_none());
}

#[test]
fn late_home_ready_does_not_rewrite_to_lattice_wave() {
    let (session, _) = begin_wall_handoff(
        1,
        WallHandoffDirection::ToLattice,
        WallHandoffMode::Flip,
        Some(false),
        TIMING,
    );
    let step = mark_home_ready(&session, Some((10.0, 20.0)), None, false, None, 50.0);
    let session = step.session.unwrap();
    let step = close_timeout_fired(&session, 1200.0);
    let session = step.session.unwrap();
    // The wave already started; a late report changes nothing.
    let late = mark_home_ready(&session, Some((999.0, 999.0)), None, false, None, 1300.0);
    let after = late.session.unwrap();
    assert_eq!(after.origin, session.origin);
    assert_eq!(after.started_at, session.started_at);
}

// ---- App presentation ----

#[test]
fn presentation_keeps_home_and_visualizer_while_windows_close() {
    let (session, _) = begin_wall_handoff(
        1,
        WallHandoffDirection::ToLattice,
        WallHandoffMode::Flip,
        Some(true),
        TIMING,
    );
    let p = resolve_wall_handoff_presentation(Some(&session));
    assert!(p.keeps_home);
    assert!(!p.keeps_lattice);
    assert!(p.active);
    assert!(p.keeps_visualizer);
    assert!(p.lattice_opacity.is_none());

    let step = mark_home_ready(&session, Some((0.0, 0.0)), None, false, None, 10.0);
    let session = step.session.unwrap();
    let step = mark_lattice_ready(&session, 10.0);
    let session = step.session.unwrap();
    let p = resolve_wall_handoff_presentation(Some(&session));
    assert!(p.keeps_home);
    assert!(!p.keeps_visualizer);
}

#[test]
fn presentation_never_asks_for_visualizer_behind_solid_wall() {
    let (session, _) = begin_wall_handoff(
        1,
        WallHandoffDirection::ToLattice,
        WallHandoffMode::Flip,
        Some(false),
        TIMING,
    );
    assert!(!resolve_wall_handoff_presentation(Some(&session)).keeps_visualizer);
}

#[test]
fn presentation_back_home_keeps_lattice_until_wave_over() {
    let (session, _) = begin_wall_handoff(
        1,
        WallHandoffDirection::FromLattice,
        WallHandoffMode::Flip,
        None,
        TIMING,
    );
    let p = resolve_wall_handoff_presentation(Some(&session));
    assert!(p.keeps_lattice);
    assert!(!p.keeps_home);
    assert!(!p.keeps_visualizer);

    let step = mark_home_ready(&session, None, Some(true), false, None, 100.0);
    let session = step.session.unwrap();
    assert!(resolve_wall_handoff_presentation(Some(&session)).keeps_lattice);
    assert!(resolve_wall_handoff_presentation(Some(&session)).keeps_visualizer);

    let opening = wave_finished(&session);
    let session = opening.session.unwrap();
    let p = resolve_wall_handoff_presentation(Some(&session));
    assert!(!p.keeps_lattice);
    assert!(p.keeps_visualizer);
}

#[test]
fn presentation_fades_lattice_over_reduced_motion() {
    let (session, _) = begin_wall_handoff(
        1,
        WallHandoffDirection::ToLattice,
        WallHandoffMode::Fade,
        Some(false),
        TIMING,
    );
    let p = resolve_wall_handoff_presentation(Some(&session));
    assert_eq!(p.lattice_opacity, Some(LatticeOpacity { initial: Some(0.0), animate: 0.0 }));
    let step = mark_lattice_ready(&session, 10.0);
    let p = resolve_wall_handoff_presentation(step.session.as_ref());
    assert_eq!(p.lattice_opacity, Some(LatticeOpacity { initial: Some(0.0), animate: 1.0 }));

    let (session, _) = begin_wall_handoff(
        2,
        WallHandoffDirection::FromLattice,
        WallHandoffMode::Fade,
        None,
        TIMING,
    );
    let p = resolve_wall_handoff_presentation(Some(&session));
    assert_eq!(p.lattice_opacity, Some(LatticeOpacity { initial: None, animate: 1.0 }));
    let step = mark_home_ready(&session, None, Some(false), false, None, 10.0);
    let p = resolve_wall_handoff_presentation(step.session.as_ref());
    let opacity = p.lattice_opacity.unwrap();
    assert_eq!(opacity.animate, 0.0);
    assert!((p.fade_seconds - 0.18).abs() < 1e-9);

    let none = resolve_wall_handoff_presentation(None);
    assert!(!none.active && !none.keeps_home && !none.keeps_lattice);
}

// ---- wallHandoff.ts geometry ----

#[test]
fn handoff_delay_scales_with_distance_capped() {
    // pitch 40px: 80px away is 2 cells × 18ms = 36ms.
    let delay = get_wall_handoff_delay((100.0, 0.0), (20.0, 0.0), 40.0);
    assert!((delay - 36.0).abs() < 1e-9);
    // Far enough to hit the 420ms cap.
    let delay = get_wall_handoff_delay((5000.0, 0.0), (0.0, 0.0), 40.0);
    assert!((delay - WALL_HANDOFF_MAX_DELAY_MS).abs() < 1e-9);
}

#[test]
fn handoff_direction_splits_at_origin_x() {
    assert_eq!(get_wall_handoff_direction((99.0, 0.0), (100.0, 0.0)), -1);
    assert_eq!(get_wall_handoff_direction((100.0, 0.0), (100.0, 0.0)), 1);
    assert_eq!(get_wall_handoff_direction((101.0, 0.0), (100.0, 0.0)), 1);
}

#[test]
fn handoff_spot_flip_in_follows_flip_out() {
    let rect = WallHandoffRect { x: 100.0, y: 0.0, width: 40.0, height: 40.0 };
    let spot = get_wall_handoff_spot(&rect, (20.0, 20.0), 40.0);
    assert!((spot.in_at - spot.out_at - WALL_HANDOFF_FLIP_OUT_MS).abs() < 1e-9);
}

#[test]
fn align_to_pitch_picks_smallest_step() {
    assert!((align_to_pitch(0.0, 10.0, 40.0) - 10.0).abs() < 1e-9);
    // 30 into a 40-pitch grid is closer backwards: -10.
    assert!((align_to_pitch(0.0, 30.0, 40.0) - -10.0).abs() < 1e-9);
    // Exactly half a pitch goes forward.
    assert!((align_to_pitch(0.0, 20.0, 40.0) - -20.0).abs() < 1e-9);
    assert_eq!(align_to_pitch(0.0, 10.0, 0.0), 0.0);
}

#[test]
fn handoff_alignment_prefers_card_coincidence() {
    let home = WallHandoffRect { x: 100.0, y: 50.0, width: 240.0, height: 240.0 };
    let lattice = WallHandoffRect { x: 90.0, y: 60.0, width: 240.0, height: 240.0 };
    let aligned = resolve_wall_handoff_alignment(Some(&home), Some(&lattice), (0.0, 0.0), (0.0, 0.0), 40.0);
    assert_eq!(aligned, (10.0, -10.0));
    // No cards: grid lines align within half a pitch.
    let aligned = resolve_wall_handoff_alignment(None, None, (12.0, 8.0), (2.0, 3.0), 40.0);
    assert!((aligned.0 - 10.0).abs() < 1e-9);
    assert!((aligned.1 - 5.0).abs() < 1e-9);
}

#[test]
fn rects_intersect_edge_cases() {
    let a = WallHandoffRect { x: 0.0, y: 0.0, width: 10.0, height: 10.0 };
    let b = WallHandoffRect { x: 5.0, y: 5.0, width: 10.0, height: 10.0 };
    assert!(rects_intersect(&a, &b));
    let c = WallHandoffRect { x: 10.0, y: 0.0, width: 10.0, height: 10.0 };
    assert!(!rects_intersect(&a, &c));
}

// ---- bravais half of the handoff ----

#[test]
fn bravais_handoff_state_out_wall_closes_throughout() {
    // Into lattice, flip: home is out — seam and veil closed in every phase.
    for phase in [
        WallHandoffPhase::Closing,
        WallHandoffPhase::Flipping,
        WallHandoffPhase::Opening,
    ] {
        let state = resolve_bravais_wall_handoff_state(WallHandoffDirection::ToLattice, WallHandoffMode::Flip, phase);
        assert!(state.seam_closed);
        assert!(state.veil_on);
        assert!(!state.hold);
    }
    let flipping = resolve_bravais_wall_handoff_state(WallHandoffDirection::ToLattice, WallHandoffMode::Flip, WallHandoffPhase::Flipping);
    assert!(flipping.overlays_off);
    let closing = resolve_bravais_wall_handoff_state(WallHandoffDirection::ToLattice, WallHandoffMode::Flip, WallHandoffPhase::Closing);
    assert!(!closing.overlays_off);
}

#[test]
fn bravais_handoff_state_in_wall_holds_then_opens() {
    // Back home, flip: home is in — closed until opening, held while waiting.
    let waiting = resolve_bravais_wall_handoff_state(WallHandoffDirection::FromLattice, WallHandoffMode::Flip, WallHandoffPhase::Waiting);
    assert!(waiting.seam_closed && waiting.veil_on && waiting.hold && waiting.overlays_off);
    let flipping = resolve_bravais_wall_handoff_state(WallHandoffDirection::FromLattice, WallHandoffMode::Flip, WallHandoffPhase::Flipping);
    assert!(flipping.seam_closed && !flipping.hold);
    let opening = resolve_bravais_wall_handoff_state(WallHandoffDirection::FromLattice, WallHandoffMode::Flip, WallHandoffPhase::Opening);
    assert!(!opening.seam_closed && !opening.veil_on && !opening.overlays_off && !opening.hold);
}

#[test]
fn bravais_handoff_state_fade_does_nothing() {
    let state = resolve_bravais_wall_handoff_state(WallHandoffDirection::ToLattice, WallHandoffMode::Fade, WallHandoffPhase::Flipping);
    assert!(!state.seam_closed && !state.veil_on && !state.overlays_off && !state.hold);
}

#[test]
fn handoff_close_wait_combines_seam_veil_tilt() {
    // Closed wall, no veil, no tilt.
    assert_eq!(handoff_close_wait_ms(0.0, 0.0, false, false), 0.0);
    // Open seam: 0.36s tween.
    assert!((handoff_close_wait_ms(100.0, 0.0, false, false) - 360.0).abs() < 0.1);
    // Veil only: 200ms.
    assert!((handoff_close_wait_ms(0.0, 0.0, true, false) - 200.0).abs() < 1e-9);
    // Tilted: tween plus two slack frames = 394ms, longer than the veil.
    assert!((handoff_close_wait_ms(100.0, 5.0, true, false) - 394.0).abs() < 0.1);
    // Reduced motion: no waiting.
    assert_eq!(handoff_close_wait_ms(100.0, 5.0, true, true), 0.0);
}
