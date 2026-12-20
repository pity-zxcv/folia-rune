//! Golden test: sonnet base motion-graphics — the HUD frame, geometric-chaos variants 0..17
//! and fixed-geo parts of type-impact shots — dumped from the Electron original under node
//! with real pixi.js (the upstream AnimatedGraphics recorder itself), compared against the
//! rust port's recorded command specs. f32 port vs f64 original: 1e-3 relative tolerance.
//!
//! Circle normalization: upstream `circle()` randomizes start angle and direction with
//! Math.random(), so full-circle arcs compare centre/radius only and the leading moveTo is
//! ignored on both sides.

use folia_visualizer::styles::sonnet::mgart::{Graphics, PathOp};
use folia_visualizer::styles::sonnet::{mgfixed, mggeo, mghud};
use serde::Deserialize;

#[derive(Deserialize)]
struct Run {
    variant: u32,
    seed: u32,
    layers: Vec<Vec<CmdOut>>,
}

#[derive(Deserialize)]
struct CmdOut {
    t: String,
    path: Vec<serde_json::Value>,
    color: Option<u32>,
    width: Option<f64>,
    alpha: Option<f64>,
}

fn hex_rgb(hex: u32) -> [f32; 3] {
    [((hex >> 16) & 0xff) as f32 / 255.0, ((hex >> 8) & 0xff) as f32 / 255.0, (hex & 0xff) as f32 / 255.0]
}

type Ops = Vec<(char, Vec<f64>)>;

/// Normalize one rust command spec into comparable op letters.
fn rust_path_ops(spec_path: &[PathOp]) -> Ops {
    spec_path
        .iter()
        .map(|op| match op {
            PathOp::Move { x, y } => ('M', vec![*x as f64, *y as f64]),
            PathOp::Line { x, y, .. } => ('L', vec![*x as f64, *y as f64]),
            PathOp::Quadratic { cx, cy, x, y, .. } => {
                ('Q', vec![*cx as f64, *cy as f64, *x as f64, *y as f64])
            }
            PathOp::Cubic { c1x, c1y, c2x, c2y, x, y, .. } => {
                ('C', vec![*c1x as f64, *c1y as f64, *c2x as f64, *c2y as f64, *x as f64, *y as f64])
            }
            PathOp::Arc { cx, cy, radius, start, end, ccw, .. } => (
                'A',
                vec![*cx as f64, *cy as f64, *radius as f64, *start as f64, *end as f64, if *ccw { 1.0 } else { 0.0 }],
            ),
        })
        .collect()
}

/// Normalize an upstream recorded path: type names to letters, rect_hint skipped (its rect
/// expansion follows as moveTo/lineTo ops).
fn upstream_path_ops(raw: &[serde_json::Value]) -> Ops {
    let mut out = Vec::new();
    for entry in raw {
        let arr = entry.as_array().expect("op array");
        let kind = arr[0].as_str().expect("op kind");
        let num = |i: usize| arr[i].as_f64().expect("op arg");
        match kind {
            "moveTo" => out.push(('M', vec![num(1), num(2)])),
            "lineTo" => out.push(('L', vec![num(1), num(2)])),
            "quadraticCurveTo" => out.push(('Q', vec![num(1), num(2), num(3), num(4)])),
            "bezierCurveTo" => out.push(('C', vec![num(1), num(2), num(3), num(4), num(5), num(6)])),
            "arc" => out.push(('A', vec![num(1), num(2), num(3), num(4), num(5), num(6)])),
            "rect_hint" => {}
            other => panic!("unknown upstream op {other}"),
        }
    }
    out
}

fn close_rel(a: f64, b: f64) -> bool {
    (a - b).abs() <= 1e-3 * b.abs().max(1.0)
}

/// Drop the moveTo that leads into a full-circle arc: upstream randomizes the circle start
/// point, so that move can never match the port's deterministic positive-x start.
fn strip_circle_moves(ops: &Ops) -> Ops {
    let mut out: Ops = Vec::new();
    for (letter, args) in ops.iter() {
        if *letter == 'A' && (args[4] - args[3]).abs() > std::f64::consts::TAU - 1e-6 {
            if out.last().is_some_and(|(l, _)| *l == 'M') {
                out.pop();
            }
        }
        out.push((*letter, args.clone()));
    }
    out
}

/// Compare two op streams. Full-circle arcs compare centre/radius only; other arcs compare
/// centre/radius/start and sweep magnitude (the port normalizes sweep direction).
fn compare_ops(ctx: &str, got: &Ops, want: &Ops, errors: &mut Vec<String>) {
    let got = strip_circle_moves(got);
    let want = strip_circle_moves(want);
    if got.len() != want.len() {
        errors.push(format!("{ctx}: path ops {} vs {}", got.len(), want.len()));
        return;
    }
    for (pi, ((letter, args), (wletter, wargs))) in got.iter().zip(want.iter()).enumerate() {
        if letter != wletter {
            errors.push(format!("{ctx} p{pi}: op {letter} vs {wletter}"));
            return;
        }
        if *letter == 'A' {
            for ai in 0..3 {
                if !close_rel(args[ai], wargs[ai]) {
                    errors.push(format!("{ctx} p{pi} a{ai}: {} vs {}", args[ai], wargs[ai]));
                    return;
                }
            }
            let full = (args[4] - args[3]).abs() > std::f64::consts::TAU - 1e-6;
            if !full {
                let sweep = (args[4] - args[3]).abs();
                let wsweep = (wargs[4] - wargs[3]).abs();
                if !close_rel(sweep, wsweep) || !close_rel(args[3], wargs[3]) {
                    errors.push(format!(
                        "{ctx} p{pi} arc: start {} vs {}, sweep {} vs {}",
                        args[3], wargs[3], sweep, wsweep
                    ));
                    return;
                }
            }
            continue;
        }
        for (ai, (a, b)) in args.iter().zip(wargs.iter()).enumerate() {
            if !close_rel(*a, *b) {
                errors.push(format!("{ctx} p{pi} a{ai}: {a} vs {b}"));
                return;
            }
        }
    }
}

fn compare_commands(ctx: &str, got: &[(bool, [f32; 3], f32, Ops, f32)], want: &[CmdOut], errors: &mut Vec<String>) {
    if got.len() != want.len() {
        errors.push(format!("{ctx}: command count {} vs {}", got.len(), want.len()));
        return;
    }
    for (ci, ((is_stroke, color, width, path, alpha), w)) in got.iter().zip(want.iter()).enumerate() {
        let cctx = format!("{ctx} c{ci}");
        let wstroke = w.t == "stroke";
        if *is_stroke != wstroke {
            errors.push(format!("{cctx}: stroke {is_stroke} vs {wstroke}"));
            continue;
        }
        if let Some(wcolor) = w.color {
            let wc = hex_rgb(wcolor);
            for ch in 0..3 {
                if (color[ch] - wc[ch]).abs() > 0.004 {
                    errors.push(format!("{cctx}: color {color:?} vs {wc:?}"));
                    break;
                }
            }
        }
        if let Some(walpha) = w.alpha {
            if (*alpha - walpha as f32).abs() > 0.004 {
                errors.push(format!("{cctx}: alpha {alpha} vs {walpha}"));
            }
        }
        if wstroke {
            if let Some(ww) = w.width {
                if (*width - ww as f32).abs() > 0.01 {
                    errors.push(format!("{cctx}: width {width} vs {ww}"));
                }
            }
        }
        let wops = upstream_path_ops(&w.path);
        compare_ops(&cctx, path, &wops, errors);
    }
}

fn rust_commands(g: &Graphics) -> Vec<(bool, [f32; 3], f32, Ops, f32)> {
    g.commands
        .iter()
        .map(|cmd| (cmd.spec.is_stroke, cmd.spec.color, cmd.spec.width, rust_path_ops(&cmd.spec.path), cmd.alpha))
        .collect()
}

fn clone_cmd(c: &CmdOut) -> CmdOut {
    CmdOut { t: c.t.clone(), path: c.path.clone(), color: c.color, width: c.width, alpha: c.alpha }
}

#[test]
fn sonnet_base_mg_matches_electron() {
    let runs: Vec<Run> = serde_json::from_str(include_str!("fixtures/sonnet_base_mg.json")).expect("fixture parses");
    let primary = hex_rgb(0x33aaff);
    let secondary = hex_rgb(0xff8844);
    let mut errors: Vec<String> = Vec::new();
    for run in &runs {
        let seed = run.seed;
        // Layers 0+1: the HUD frame plus the geometric chaos, drawn into one rust Graphics in
        // the same order the original fills its two recorders.
        let mut g = Graphics::new();
        let hud_variant = mghud::background_mg_variant(seed);
        mghud::draw_background_hud(&mut g, hud_variant, 1000.0, 700.0, seed, primary, secondary);
        let geo_variant = mggeo::geo_variant(seed);
        assert_eq!(geo_variant, run.variant, "fixture variant mismatch");
        let ported = mggeo::draw_geo_variant(&mut g, geo_variant, seed, 1000.0, 700.0, 700.0, primary, secondary);
        assert!(ported, "geo variant {geo_variant} unported");
        let label = format!("v{}s{}", run.variant, seed);
        let mut want_main: Vec<CmdOut> = Vec::new();
        for layer in run.layers.iter().take(2) {
            want_main.extend(layer.iter().map(clone_cmd));
        }
        compare_commands(&format!("{label} main"), &rust_commands(&g), &want_main, &mut errors);

        // Layer 2: the fixed-geo main part (solid/hollow pieces). The hatch layers beyond it
        // are not comparable as op streams: upstream records unclipped diagonal strokes and
        // clips them visually with a static rect mask, while the port clips analytically (no
        // mask mechanism in tessellated geometry) and skips fully-clipped lines. The visible
        // result is equivalent by construction; the growth animation difference is documented
        // as architectural in mgfixed.rs.
        if run.layers.len() > 2 {
            let mut fg = Graphics::new();
            let fv = mgfixed::fixed_geo_variant(seed);
            mgfixed::draw_fixed_geo(&mut fg, fv, 700.0, seed, primary, secondary);
            // The port draws the hatches into the same recorder after the main pieces; the
            // main-piece prefix is what layer 2 holds. Compare command-wise up to the upstream
            // main count.
            let want_main2: Vec<CmdOut> = run.layers[2].iter().map(clone_cmd).collect();
            let got = rust_commands(&fg);
            let got_prefix: Vec<_> = got.into_iter().take(want_main2.len()).collect();
            compare_commands(&format!("{label} fixed"), &got_prefix, &want_main2, &mut errors);
        }
    }
    if !errors.is_empty() {
        let shown: Vec<&str> = errors.iter().take(24).map(String::as_str).collect();
        panic!("{} divergences:\n{}", errors.len(), shown.join("\n"));
    }
}

#[derive(Deserialize)]
struct KindRun {
    kind: String,
    seed: u32,
    layers: Vec<Vec<CmdOut>>,
}

fn kind_enum(name: &str) -> folia_visualizer::styles::sonnet::types::ShotKind {
    use folia_visualizer::styles::sonnet::types::ShotKind;
    match name {
        "editorial-column" => ShotKind::EditorialColumn,
        "quiet-tableau" => ShotKind::QuietTableau,
        "mask-reveal" => ShotKind::MaskReveal,
        "tracking-ribbon" => ShotKind::TrackingRibbon,
        "poster-blocks" => ShotKind::PosterBlocks,
        other => panic!("unknown kind {other}"),
    }
}

#[test]
fn sonnet_kind_mg_matches_electron() {
    let runs: Vec<KindRun> = serde_json::from_str(include_str!("fixtures/sonnet_kind_mg.json")).expect("fixture parses");
    let primary = hex_rgb(0x33aaff);
    let secondary = hex_rgb(0xff8844);
    let mut errors: Vec<String> = Vec::new();
    for run in &runs {
        let mut g = Graphics::new();
        let hud_variant = mghud::background_mg_variant(run.seed);
        mghud::draw_background_hud(&mut g, hud_variant, 1000.0, 700.0, run.seed, primary, secondary);
        mghud::draw_kind_decoration(
            &mut g,
            kind_enum(&run.kind) == folia_visualizer::styles::sonnet::types::ShotKind::EditorialColumn,
            run.seed,
            1000.0,
            700.0,
            primary,
        );
        let label = format!("{}s{}", run.kind, run.seed);
        let want: Vec<CmdOut> = run.layers[0].iter().map(clone_cmd).collect();
        compare_commands(&label, &rust_commands(&g), &want, &mut errors);
    }
    if !errors.is_empty() {
        let shown: Vec<&str> = errors.iter().take(24).map(String::as_str).collect();
        panic!("{} divergences:
{}", errors.len(), shown.join("
"));
    }
}
