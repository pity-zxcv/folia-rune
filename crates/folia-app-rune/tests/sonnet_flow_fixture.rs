//! Golden test: sonnetShotFlowLayouts dumped from the Electron original under node (jiti
//! harness), compared bit-for-bit (1e-9) against the rust port — all five editorial variants,
//! quiet-tableau columns with wrap, the tracking ribbon, the fragment collage ring and the
//! cross-stack fallback, including the global-scale fit retry ladder. Measurement is an input
//! here, so the font-stack question is out of scope by construction.

use folia_visualizer::styles::sonnet::flow_layouts::{
    FlowBox, FlowCtx, flow_gaps, layout_cross_stack, layout_editorial_column, layout_fragment_collage,
    layout_quiet_tableau, layout_tracking_ribbon,
};
use serde::Deserialize;
use std::collections::HashMap;

#[derive(Deserialize)]
struct Fixture {
    scenarios: Vec<Scenario>,
}

#[derive(Deserialize)]
struct Scenario {
    name: String,
    layouts: HashMap<String, Vec<BoxOut>>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct BoxOut {
    x: f64,
    y: f64,
    enter_x: f64,
    enter_y: f64,
    font_scale: f64,
    w: f64,
    h: f64,
    dir: String,
}

fn make_boxes(widths: &[f64], heights: &[f64], hero: usize) -> Vec<FlowBox> {
    widths
        .iter()
        .enumerate()
        .map(|(i, &w)| FlowBox {
            index: i,
            is_hero: i == hero,
            is_semi_hero: false,
            font_scale: if i == hero { 2.0 } else { 1.0 },
            measured_width: w,
            measured_height: heights[i],
            vertical: false,
            layout_horizontal: true,
            rotation: 0.0,
            x: 0.0,
            y: 0.0,
            enter_x: 0.0,
            enter_y: 0.0,
        })
        .collect()
}

fn scenario(name: &str) -> (Vec<f64>, Vec<f64>, usize) {
    match name {
        "normal" => (vec![120.0, 90.0, 220.0, 100.0, 140.0, 80.0], vec![40.0, 36.0, 90.0, 42.0, 44.0, 34.0], 2),
        "tight" => (vec![300.0, 280.0, 420.0, 260.0, 310.0, 240.0], vec![120.0, 110.0, 190.0, 100.0, 130.0, 95.0], 2),
        "edges" => (vec![150.0, 200.0], vec![50.0, 80.0], 0),
        other => panic!("unknown scenario {other}"),
    }
}

fn close(a: f64, b: f64) -> bool {
    (a - b).abs() <= 1e-9
}

#[test]
fn sonnet_flow_layouts_match_electron() {
    let raw = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/sonnet_flow.json")).unwrap();
    let fx: Fixture = serde_json::from_str(&raw).unwrap();
    let mut errors: Vec<String> = Vec::new();

    for sc in &fx.scenarios {
        let (widths, heights, hero) = scenario(&sc.name);
        let (flow_gap, stack_gap) = flow_gaps(48.0);
        let mut run = |label: &str, errors: &mut Vec<String>| {
            let mut boxes = make_boxes(&widths, &heights, hero);
            {
                let mut ctx = FlowCtx { boxes: &mut boxes, hero_index: hero, width: 1000.0, height: 700.0, flow_gap, stack_gap };
                match label {
                    "tableau0" => layout_quiet_tableau(&mut ctx, 0),
                    "tableau1" => layout_quiet_tableau(&mut ctx, 1),
                    "tableau2" => layout_quiet_tableau(&mut ctx, 2),
                    "tableau3" => layout_quiet_tableau(&mut ctx, 3),
                    "ribbon0" => layout_tracking_ribbon(&mut ctx, 0),
                    "ribbon1" => layout_tracking_ribbon(&mut ctx, 1),
                    "ribbon2" => layout_tracking_ribbon(&mut ctx, 2),
                    "editorial0" => layout_editorial_column(&mut ctx, 0, 4),
                    "editorial1" => layout_editorial_column(&mut ctx, 1, 4),
                    "editorial2" => layout_editorial_column(&mut ctx, 2, 4),
                    "editorial3" => layout_editorial_column(&mut ctx, 3, 4),
                    "editorial4" => layout_editorial_column(&mut ctx, 4, 4),
                    "collage0" => layout_fragment_collage(&mut ctx, 0),
                    "collage1" => layout_fragment_collage(&mut ctx, 1),
                    "collage2" => layout_fragment_collage(&mut ctx, 2),
                    "crossstack" => layout_cross_stack(&mut ctx),
                    other => panic!("unknown layout {other}"),
                }
            }
            let Some(want) = sc.layouts.get(label) else {
                errors.push(format!("{} {label}: missing in fixture", sc.name));
                return;
            };
            if want.len() != boxes.len() {
                errors.push(format!("{} {label}: box count {} vs {}", sc.name, boxes.len(), want.len()));
                return;
            }
            for (i, (got, w)) in boxes.iter().zip(want.iter()).enumerate() {
                let dir = if got.layout_horizontal { "horizontal" } else { "vertical" };
                if !close(got.x, w.x) || !close(got.y, w.y) {
                    errors.push(format!("{} {label} b{i}: pos ({},{}) vs ({},{})", sc.name, got.x, got.y, w.x, w.y));
                }
                if !close(got.enter_x, w.enter_x) || !close(got.enter_y, w.enter_y) {
                    errors.push(format!("{} {label} b{i}: enter ({},{}) vs ({},{})", sc.name, got.enter_x, got.enter_y, w.enter_x, w.enter_y));
                }
                if !close(got.font_scale, w.font_scale) || !close(got.measured_width, w.w) || !close(got.measured_height, w.h) {
                    errors.push(format!("{} {label} b{i}: scale/size {}/{}/{} vs {}/{}/{}", sc.name, got.font_scale, got.measured_width, got.measured_height, w.font_scale, w.w, w.h));
                }
                if dir != w.dir {
                    errors.push(format!("{} {label} b{i}: dir {} vs {}", sc.name, dir, w.dir));
                }
            }
        };
        for label in [
            "tableau0", "tableau1", "tableau2", "tableau3", "ribbon0", "ribbon1", "ribbon2", "editorial0", "editorial1",
            "editorial2", "editorial3", "editorial4", "collage0", "collage1", "collage2", "crossstack",
        ] {
            run(label, &mut errors);
        }
    }
    assert!(errors.is_empty(), "{} divergences:\n{}", errors.len(), errors.iter().take(40).cloned().collect::<Vec<_>>().join("\n"));
}
