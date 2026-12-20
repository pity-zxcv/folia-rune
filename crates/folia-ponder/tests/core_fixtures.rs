//! Ponder core fixtures replicating upstream `test/unit/ponder/*` vectors: compile ordering and
//! keyframe semantics, keyframe seeking dead zones, anchor resolution geometry and cycles, focus
//! beats, stage layout, rect fitting, seen-record serialization, hint gating, index filtering.
#![allow(clippy::unwrap_used)]

use std::collections::BTreeMap;

use folia_ponder::*;
use serde_json::json;

fn scene(steps: Vec<PonderStep>) -> PonderSceneScript {
    PonderSceneScript { id: "test-scene".into(), title_key: "ponder.scenes.test".into(), anchors: BTreeMap::new(), steps }
}

fn cursor(id: &str, duration_ms: f64) -> PonderStep {
    serde_json::from_value(json!({ "kind": "cursor", "id": id, "to": { "anchor": "x" }, "durationMs": duration_ms })).unwrap()
}

fn caption(id: &str, duration_ms: f64, with_previous: bool) -> PonderStep {
    serde_json::from_value(json!({
        "kind": "caption", "id": id, "textKey": "k", "durationMs": duration_ms, "withPrevious": with_previous
    }))
    .unwrap()
}

fn pause(id: &str) -> PonderStep {
    serde_json::from_value(json!({ "kind": "pause", "id": id })).unwrap()
}

fn at(plan: &PonderTimelinePlan, id: &str) -> f64 {
    plan.entries.iter().find(|entry| entry.step.id() == id).map(|entry| entry.at_ms).unwrap_or(-1.0)
}

/* ---- compilePonderTimeline.test.ts ---- */

#[test]
fn sequential_steps_join_head_to_tail() {
    let plan = compile_ponder_scene(&scene(vec![cursor("a", 200.0), cursor("b", 300.0)]));
    assert_eq!(at(&plan, "a"), 0.0);
    assert_eq!(at(&plan, "b"), 200.0);
    assert_eq!(plan.total_ms, 500.0);
}

#[test]
fn with_previous_starts_with_prior_step_without_pushing_later_back() {
    let plan = compile_ponder_scene(&scene(vec![cursor("a", 200.0), caption("cap", 900.0, true), cursor("b", 100.0)]));
    assert_eq!(at(&plan, "cap"), 0.0);
    assert_eq!(at(&plan, "b"), 200.0);
}

#[test]
fn longer_parallel_step_still_counts_into_total() {
    let plan = compile_ponder_scene(&scene(vec![cursor("a", 200.0), caption("cap", 900.0, true)]));
    assert_eq!(plan.total_ms, 900.0);
}

#[test]
fn with_previous_first_step_degenerates_to_zero() {
    let plan = compile_ponder_scene(&scene(vec![caption("cap", 400.0, true)]));
    assert_eq!(at(&plan, "cap"), 0.0);
    assert_eq!(plan.total_ms, 400.0);
}

#[test]
fn pause_dwells_default_and_counts() {
    let plan = compile_ponder_scene(&scene(vec![cursor("a", 200.0), pause("hold")]));
    assert_eq!(plan.total_ms, 200.0 + PONDER_DEFAULT_DWELL_MS);
}

#[test]
fn pause_is_always_keyframe_explicit_marks_others_never() {
    let mut explicit = cursor("b", 200.0);
    if let PonderStep::Cursor { keyframe, .. } = &mut explicit {
        *keyframe = Some(true);
    }
    let hold: PonderStep = serde_json::from_value(json!({ "kind": "pause", "id": "hold", "dwellMs": 100 })).unwrap();
    let plan = compile_ponder_scene(&scene(vec![cursor("a", 200.0), hold, explicit, cursor("c", 200.0)]));
    let ids: Vec<_> = plan.keyframes.iter().map(|keyframe| keyframe.step_id.as_str()).collect();
    assert_eq!(ids, ["hold", "b"]);
}

#[test]
fn same_moment_keyframes_collapse_to_one_tick() {
    let mut a = cursor("a", 200.0);
    if let PonderStep::Cursor { keyframe, .. } = &mut a {
        *keyframe = Some(true);
    }
    let mut cap = caption("cap", 200.0, true);
    if let PonderStep::Caption { keyframe, .. } = &mut cap {
        *keyframe = Some(true);
    }
    let plan = compile_ponder_scene(&scene(vec![a, cap]));
    assert_eq!(plan.keyframes.len(), 1);
}

#[test]
fn empty_scene_compiles_empty() {
    let plan = compile_ponder_scene(&scene(vec![]));
    assert_eq!(plan.total_ms, 0.0);
    assert!(plan.entries.is_empty());
    assert!(plan.keyframes.is_empty());
}

#[test]
fn surface_state_occupies_the_timeline_like_other_steps() {
    let open: PonderStep = serde_json::from_value(json!({
        "kind": "surfaceState", "id": "open", "anchor": "page", "state": "open", "durationMs": 360
    }))
    .unwrap();
    let hold: PonderStep = serde_json::from_value(json!({ "kind": "pause", "id": "result", "dwellMs": 140 })).unwrap();
    let plan = compile_ponder_scene(&scene(vec![open, hold]));
    assert_eq!(at(&plan, "open"), 0.0);
    assert_eq!(at(&plan, "result"), 360.0);
    assert_eq!(plan.total_ms, 500.0);
}

/* ---- ponderKeyframes.test.ts ---- */

fn keyframe_plan() -> PonderTimelinePlan {
    PonderTimelinePlan {
        total_ms: 1000.0,
        entries: vec![],
        keyframes: vec![
            PonderKeyframe { step_id: "a".into(), at_ms: 0.0 },
            PonderKeyframe { step_id: "b".into(), at_ms: 400.0 },
            PonderKeyframe { step_id: "c".into(), at_ms: 800.0 },
        ],
    }
}

#[test]
fn ticks_normalize_by_total() {
    assert_eq!(keyframe_ticks(&keyframe_plan()), vec![0.0, 0.4, 0.8]);
    let zero = PonderTimelinePlan { total_ms: 0.0, entries: vec![], keyframes: vec![PonderKeyframe { step_id: "a".into(), at_ms: 0.0 }] };
    assert!(keyframe_ticks(&zero).is_empty());
}

#[test]
fn index_tracks_intervals() {
    let plan = keyframe_plan();
    assert_eq!(keyframe_index_at(&plan, 0.0), 0);
    assert_eq!(keyframe_index_at(&plan, 500.0), 1);
    assert_eq!(keyframe_index_at(&plan, 950.0), 2);
}

#[test]
fn next_and_prev_respect_the_dead_zone() {
    let plan = keyframe_plan();
    // Mid-interval moves on; exactly on a frame the dead zone still moves on (the reason these exist).
    assert_eq!(next_keyframe_at(&plan, 500.0), 800.0);
    assert_eq!(next_keyframe_at(&plan, 400.0), 800.0);
    assert_eq!(next_keyframe_at(&plan, 800.0), 0.0, "past the last it wraps to the start");
    // Upstream vectors verbatim: mid-interval goes back one frame; inside the dead zone after a
    // frame it counts as still sitting on that frame and retreats one further.
    assert_eq!(prev_keyframe_at(&plan, 700.0), 400.0);
    assert_eq!(prev_keyframe_at(&plan, 500.0), 0.0);
    assert_eq!(prev_keyframe_at(&plan, 800.0), 400.0);
    assert_eq!(prev_keyframe_at(&plan, 0.0), 0.0);
}

/* ---- keyframeSettleAt: action landings play out their beat, never past the next action ---- */

#[test]
fn keyframe_settle_upstream_vectors() {
    // compilePonderScene fixture verbatim from upstream ponderKeyframes.test.ts:
    // action 420ms + parallel caption -> pause -> second action 360ms whose parallel result layer
    // (520ms) outlasts it.
    const CAPTION_SETTLE_MS: f64 = 300.0;
    let fixture = scene(vec![
        serde_json::from_value(json!({ "kind": "highlight", "id": "a", "anchor": "p", "durationMs": 420, "keyframe": true })).unwrap(),
        serde_json::from_value(json!({ "kind": "caption", "id": "ca", "textKey": "x", "durationMs": 6000, "withPrevious": true })).unwrap(),
        pause("readA"),
        serde_json::from_value(json!({ "kind": "highlight", "id": "b", "anchor": "p", "durationMs": 360, "keyframe": true })).unwrap(),
        serde_json::from_value(json!({ "kind": "surfaceState", "id": "bState", "anchor": "p", "state": "s", "durationMs": 520, "withPrevious": true })).unwrap(),
        pause("readB"),
    ]);
    let plan = compile_ponder_scene(&fixture);
    // Action keyframes play the action out before holding, never stopping on a blank frame.
    assert_eq!(keyframe_settle_at(&plan, 0.0, CAPTION_SETTLE_MS), 420.0);
    // Parallel result layers are waited out even when longer than the sequential step.
    assert_eq!(keyframe_settle_at(&plan, 1820.0, CAPTION_SETTLE_MS), 1820.0 + 520.0);
    // Pause keyframes hold in place.
    assert_eq!(keyframe_settle_at(&plan, 420.0, CAPTION_SETTLE_MS), 420.0);
    // ... but a parallel layer still fading in at the pause landing is waited out.
    assert_eq!(keyframe_settle_at(&plan, 1820.0 + 360.0, CAPTION_SETTLE_MS), 1820.0 + 520.0);

    // A caption-only beat holds once the caption settles, never waits out its reading time.
    let caption_only = compile_ponder_scene(&scene(vec![
        serde_json::from_value(json!({ "kind": "caption", "id": "c", "textKey": "x", "durationMs": 6000, "keyframe": true })).unwrap(),
        pause("readC"),
    ]));
    assert_eq!(keyframe_settle_at(&caption_only, 0.0, CAPTION_SETTLE_MS), 300.0);

    // Never past the next action's start.
    let tight = compile_ponder_scene(&scene(vec![
        serde_json::from_value(json!({ "kind": "highlight", "id": "a", "anchor": "p", "durationMs": 200, "keyframe": true })).unwrap(),
        serde_json::from_value(json!({ "kind": "surfaceState", "id": "aState", "anchor": "p", "state": "s", "durationMs": 900, "withPrevious": true })).unwrap(),
        serde_json::from_value(json!({ "kind": "highlight", "id": "b", "anchor": "p", "durationMs": 200, "keyframe": true })).unwrap(),
    ]));
    assert_eq!(keyframe_settle_at(&tight, 0.0, CAPTION_SETTLE_MS), 200.0);
}

/* ---- resolvePonderAnchors.test.ts ---- */

fn dom_anchor(selector: &str) -> PonderAnchorSource {
    serde_json::from_value(json!({ "kind": "dom", "selector": selector })).unwrap()
}

#[test]
fn dom_anchors_resolve_through_read_rect_and_missing_ones_are_omitted() {
    let mut anchors = BTreeMap::new();
    anchors.insert("real".to_owned(), dom_anchor(".real"));
    anchors.insert("gone".to_owned(), dom_anchor(".gone"));
    let rects = resolve_ponder_anchors(
        &anchors,
        &|selector| {
            if selector == ".real" {
                Some(PonderRect { left: 10.0, top: 20.0, width: 100.0, height: 50.0, radius: None })
            } else {
                None
            }
        },
        (800.0, 600.0),
    )
    .unwrap();
    assert_eq!(rects["real"].left, 10.0);
    assert!(!rects.contains_key("gone"), "a missing frame beats a wrongly placed one");
}

#[test]
fn dom_fallback_is_viewport_proportioned() {
    let mut anchors = BTreeMap::new();
    let fallback: PonderViewportRect = serde_json::from_value(json!({
        "left": 0.5, "top": 0.5, "width": 0.25, "height": 0.25, "anchorX": "center", "anchorY": "center"
    }))
    .unwrap();
    anchors.insert(
        "fb".to_owned(),
        serde_json::from_value::<PonderAnchorSource>(json!({
            "kind": "dom", "selector": ".gone", "fallback": { "left": 0.5, "top": 0.5, "width": 0.25, "height": 0.25, "anchorX": "center", "anchorY": "center" }
        }))
        .unwrap(),
    );
    let _ = fallback;
    let rects = resolve_ponder_anchors(&anchors, &|_| None, (800.0, 600.0)).unwrap();
    // Centered at (400, 300), 200 wide, 150 tall.
    let rect = &rects["fb"];
    assert_eq!((rect.left, rect.top, rect.width, rect.height), (300.0, 225.0, 200.0, 150.0));
}

#[test]
fn aspect_locks_height_to_width() {
    let rect: PonderViewportRect = serde_json::from_value(json!({
        "left": 0.0, "top": 0.0, "width": 0.5, "height": 0.9, "aspect": 1.0
    }))
    .unwrap();
    let px = viewport_rect_to_px(&rect, (800.0, 600.0));
    assert_eq!(px.width, 400.0);
    assert_eq!(px.height, 400.0, "height derives from width once aspect locks the shape");
}

#[test]
fn relative_rects_follow_css_inset_and_square() {
    let base = PonderRect { left: 100.0, top: 100.0, width: 200.0, height: 100.0, radius: None };
    // left+width given: right derived.
    let px = relative_rect_to_px(&base, &serde_json::from_value::<PonderRelativeRect>(json!({ "left": 0.25, "width": 0.5, "top": 0.0, "height": 1.0 })).unwrap());
    assert_eq!((px.left, px.width), (150.0, 100.0));
    // square: height equals pixel width.
    let px = relative_rect_to_px(&base, &serde_json::from_value::<PonderRelativeRect>(json!({ "left": 0.0, "width": 0.5, "top": 0.0, "square": true })).unwrap());
    assert_eq!(px.height, px.width);
    // right-only horizontal: left derived.
    let px = relative_rect_to_px(&base, &serde_json::from_value::<PonderRelativeRect>(json!({ "right": 0.1, "width": 0.4, "top": 0.0, "height": 1.0 })).unwrap());
    assert!((px.left + px.width - (base.left + base.width * 0.9)).abs() < 1e-9);
}

#[test]
fn derived_expand_and_cycles() {
    let mut anchors = BTreeMap::new();
    anchors.insert("base".to_owned(), dom_anchor(".base"));
    anchors.insert(
        "rail".to_owned(),
        serde_json::from_value::<PonderAnchorSource>(json!({
            "kind": "derived", "from": "base", "expand": { "left": 36, "right": 0, "top": 0, "bottom": 0 }
        }))
        .unwrap(),
    );
    let rects = resolve_ponder_anchors(
        &anchors,
        &|_| Some(PonderRect { left: 100.0, top: 100.0, width: 40.0, height: 40.0, radius: Some("20px".to_owned()) }),
        (800.0, 600.0),
    )
    .unwrap();
    assert_eq!(rects["rail"].left, 64.0, "expanded leftwards by 36px");
    assert_eq!(rects["rail"].width, 76.0);
    assert_eq!(rects["rail"].radius.as_deref(), Some("20px"), "an expanded frame keeps its source's corners");

    // Cycle detection with upstream's exact message shape.
    let mut cyclic = BTreeMap::new();
    for (name, from) in [("x", "y"), ("y", "x")] {
        cyclic.insert(
            name.to_owned(),
            serde_json::from_value::<PonderAnchorSource>(json!({ "kind": "derived", "from": from })).unwrap(),
        );
    }
    let result = resolve_ponder_anchors(&cyclic, &|_| None, (800.0, 600.0));
    assert!(result.unwrap_err().contains("[ponder] derived 锚点成环："));
}

#[test]
fn declared_radius_beats_measured() {
    let mut anchors = BTreeMap::new();
    anchors.insert(
        "capsule".to_owned(),
        serde_json::from_value::<PonderAnchorSource>(json!({ "kind": "dom", "selector": ".c", "radius": "999px" })).unwrap(),
    );
    let rects = resolve_ponder_anchors(
        &anchors,
        &|_| Some(PonderRect { left: 0.0, top: 0.0, width: 10.0, height: 10.0, radius: Some("4px".to_owned()) }),
        (800.0, 600.0),
    )
    .unwrap();
    assert_eq!(rects["capsule"].radius.as_deref(), Some("999px"));
}

/* ---- ponderFocus.test.ts ---- */

#[test]
fn caption_windows_end_at_reading_time_or_next_caption_and_last_stays() {
    let cap1: PonderStep = serde_json::from_value(json!({
        "kind": "caption", "id": "c1", "textKey": "k", "durationMs": 500, "pointTo": { "anchor": "a" }
    }))
    .unwrap();
    let cap2: PonderStep = serde_json::from_value(json!({
        "kind": "caption", "id": "c2", "textKey": "k", "durationMs": 900, "pointTo": { "anchor": "b" }
    }))
    .unwrap();
    let plan = compile_ponder_scene(&scene(vec![cap1, cap2]));
    let windows = caption_windows(&plan);
    assert_eq!(windows.len(), 2);
    assert_eq!(windows[0].end_ms, 500.0);
    assert!(!windows[0].stays);
    assert!(windows[1].stays, "the last caption stays to the end");
    assert_eq!(windows[1].end_ms, 1400.0);
}

#[test]
fn focus_beats_travel_hide_and_stay() {
    let windows = vec![
        PonderCaptionWindow { id: "c1".into(), at_ms: 0.0, end_ms: 500.0, anchor: Some("a".into()), stays: false },
        PonderCaptionWindow { id: "c2".into(), at_ms: 400.0, end_ms: 900.0, anchor: Some("b".into()), stays: true },
    ];
    let beats = focus_beats(&windows, &|_| true, 200.0);
    assert_eq!(beats.len(), 2);
    // The second follows at once (400 <= 500): the first never hides, and the frame travels from a.
    assert_eq!(beats[0].hide_at_ms, None);
    assert_eq!(beats[1].from.as_deref(), Some("a"));
    assert_eq!(beats[1].hide_at_ms, None, "the last caption keeps the frame on");
    // An anchor with no rect on stage shows no frame.
    let beats = focus_beats(&windows, &|anchor| anchor == "a", 200.0);
    assert_eq!(beats.len(), 1);
}

#[test]
fn focus_frame_box_pads_and_grows_radius() {
    let rect = PonderRect { left: 100.0, top: 100.0, width: 40.0, height: 20.0, radius: Some("8px".to_owned()) };
    let frame = focus_frame_box(&rect);
    assert_eq!((frame.left, frame.top, frame.width, frame.height), (95.0, 95.0, 50.0, 30.0));
    assert_eq!(frame.radius, 13.0);
    // Percentage radius: pill — clamped to half the smaller side, then padded.
    let pill = PonderRect { radius: Some("50%".to_owned()), ..rect.clone() };
    let frame = focus_frame_box(&pill);
    assert_eq!(frame.radius, 10.0 + 5.0);
}

/* ---- ponderStageLayout / fitRectsToStage ---- */

#[test]
fn stage_screen_centers_and_respects_bands() {
    let screen = ponder_stage_screen((1200.0, 900.0), 0.0);
    assert_eq!(screen.top, 66.0);
    assert_eq!(screen.height, 900.0 - 66.0 - 294.0);
    assert!(screen.width <= 1200.0 - 48.0);
    assert!((screen.left - (1200.0 - screen.width) / 2.0).abs() < 1e-9);
    // Tiny windows never go below the minimums.
    let tiny = ponder_stage_screen((100.0, 100.0), 0.0);
    assert!(tiny.height >= 160.0);
}

#[test]
fn fit_rects_only_translates_when_it_fits_and_scales_when_it_must() {
    let mut rects = BTreeMap::new();
    rects.insert("a".to_owned(), PonderRect { left: 100.0, top: 100.0, width: 100.0, height: 50.0, radius: None });
    let chrome = FitChrome { top: 66.0, bottom: 294.0, left: 0.0, right: 0.0 };
    // Fits as-is inside the band: unchanged.
    let fitted = fit_rects_to_stage(&rects, (1200.0, 900.0), chrome, None);
    assert_eq!(fitted["a"], rects["a"], "1:1 where it can be");
    // Content taller than the band: scales down.
    let mut tall = BTreeMap::new();
    tall.insert("a".to_owned(), PonderRect { left: 100.0, top: 0.0, width: 100.0, height: 2000.0, radius: None });
    let fitted = fit_rects_to_stage(&tall, (1200.0, 900.0), chrome, None);
    assert!(fitted["a"].height < 2000.0, "scales into the band");
    assert!(fitted["a"].top >= 66.0 + 24.0 - 1.0, "stays inside the band");
}

/* ---- ponderSeenRecord / ponderHintGate / ponderIndexFilter ---- */

#[test]
fn seen_record_round_trips_and_corruption_reads_as_unseen() {
    let seen = parse_ponder_seen(Some("panel-slide, player-bar ,,grid-page"));
    assert_eq!(seen.len(), 3, "empty entries drop out");
    assert!(seen.contains("panel-slide"));
    let serialized = serialize_ponder_seen(&seen);
    assert_eq!(parse_ponder_seen(Some(&serialized)), seen);
    assert!(parse_ponder_seen(None).is_empty());
    // with_ponder_seen returns None when already present — sparing a meaningless write.
    assert!(with_ponder_seen(&seen, "panel-slide").is_none());
    let next = with_ponder_seen(&seen, "new-target").unwrap();
    assert!(next.contains("new-target"));
}

#[test]
fn hint_gate_matrix() {
    use PonderHintVisibility as V;
    let mut seen = std::collections::BTreeSet::new();
    seen.insert("watched".to_owned());
    // off and coarse pointer never offer.
    assert!(!should_offer_ponder_hint(V::Off, "t", &seen, false, false, true));
    assert!(!should_offer_ponder_hint(V::Always, "t", &seen, false, false, false));
    // unseen hides watched targets only.
    assert!(!should_offer_ponder_hint(V::Unseen, "watched", &seen, false, false, true));
    assert!(should_offer_ponder_hint(V::Unseen, "fresh", &seen, false, false, true));
    // The narrow modal exception.
    assert!(!should_offer_ponder_hint(V::Always, "t", &seen, true, false, true));
    assert!(should_offer_ponder_hint(V::Always, "t", &seen, true, true, true));
}

#[test]
fn index_filter_drops_empty_groups_and_matches_case_insensitive() {
    let groups = vec![
        ("basics".to_owned(), vec!["a-player".to_owned(), "b-grid".to_owned()]),
        ("playback".to_owned(), vec!["c-volume".to_owned()]),
    ];
    let seen = std::collections::BTreeSet::from(["a-player".to_owned()]);
    // Case-insensitive against the item text: "PLAY" hits "a-player" in the basics group, and the
    // playback group drops out entirely once nothing inside matches.
    let out = filter_ponder_index(&groups, PonderIndexFilter::All, "PLAY", &seen, |t| t.clone());
    assert_eq!(out.len(), 1);
    assert_eq!(out[0].0, "basics");
    assert_eq!(out[0].1, vec!["a-player".to_owned()]);
    let out = filter_ponder_index(&groups, PonderIndexFilter::Unseen, "", &seen, |t| t.clone());
    assert_eq!(out[0].1, vec!["b-grid".to_owned()]);
    let out = filter_ponder_index(&groups, PonderIndexFilter::Category("nothing-real"), "", &seen, |t| t.clone());
    assert!(out.is_empty(), "empty groups drop out");
}

/* ---- serde shape: the DSL round-trips camelCase-verbatim as JSON ---- */

#[test]
fn scene_dsl_json_shape_is_upstream_camelcase() {
    let step: PonderStep = serde_json::from_value(json!({
        "kind": "caption", "id": "x", "textKey": "t", "durationMs": 100, "withPrevious": true, "pointTo": { "anchor": "a" }
    }))
    .unwrap();
    let value = serde_json::to_value(&step).unwrap();
    assert_eq!(value["kind"], "caption");
    assert_eq!(value["textKey"], "t");
    assert_eq!(value["withPrevious"], true);
    assert!(value.get("with_previous").is_none());
}
