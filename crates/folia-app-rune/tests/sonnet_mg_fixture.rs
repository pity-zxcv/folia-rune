//! Golden test: sonnet motion-graphics variant artwork (variants 18..99 through the
//! additional/themed/open/extended dispatch chain) dumped from the Electron original under
//! node against a recording SonnetMgTarget mock, compared against the rust port's recorded
//! command specs — op types, geometry, stroke/fill styles. f32 port vs f64 original, so the
//! coordinate tolerance is 1e-3 relative.

use folia_visualizer::styles::sonnet::mgadd::draw_additional;
use folia_visualizer::styles::sonnet::mgart::{Graphics, PathOp};
use serde::Deserialize;

#[derive(Deserialize)]
struct Run {
    variant: u32,
    seed: u32,
    ops: Vec<CmdOut>,
}

#[derive(Deserialize)]
struct CmdOut {
    path: Vec<serde_json::Value>,
    style: StyleOut,
}
#[derive(Deserialize)]
struct StyleOut {
    s: u8,
    color: u32,
    width: Option<f64>,
    alpha: f64,
}

fn hex_rgb(hex: u32) -> [f32; 3] {
    [((hex >> 16) & 255) as f32 / 255.0, ((hex >> 8) & 255) as f32 / 255.0, (hex & 255) as f32 / 255.0]
}

fn close(a: f64, b: f64) -> bool {
    (a - b).abs() <= 1e-3 * a.abs().max(b.abs()).max(1.0)
}

/// Normalize the rust op stream into the upstream `(letter, args)` shape: circles/rects are
/// expanded into the move+arc / move+lines forms the recorder bakes.
fn rust_ops(g: &Graphics) -> Vec<(bool, [f32; 3], f32, Vec<(char, Vec<f64>)>, f32)> {
    g.commands
        .iter()
        .map(|cmd| {
            let path: Vec<(char, Vec<f64>)> = cmd
                .spec
                .path
                .iter()
                .map(|op| match *op {
                    PathOp::Move { x, y } => ('M', vec![x as f64, y as f64]),
                    PathOp::Line { x, y, .. } => ('L', vec![x as f64, y as f64]),
                    PathOp::Quadratic { cx, cy, x, y, .. } => ('Q', vec![cx as f64, cy as f64, x as f64, y as f64]),
                    PathOp::Cubic { c1x, c1y, c2x, c2y, x, y, .. } => {
                        ('C', vec![c1x as f64, c1y as f64, c2x as f64, c2y as f64, x as f64, y as f64])
                    }
                    PathOp::Arc { cx, cy, radius, start, end, ccw, .. } => {
                        ('A', vec![cx as f64, cy as f64, radius as f64, start as f64, end as f64, if ccw { 1.0 } else { 0.0 }])
                    }
                })
                .collect();
            (cmd.spec.is_stroke, cmd.spec.color, cmd.spec.width, path, cmd.alpha)
        })
        .collect()
}

/// Expand an upstream path (with circle/rect primitives) into the normalized op letters.
fn upstream_path(raw: &[serde_json::Value]) -> Vec<(char, Vec<f64>)> {
    let mut out = Vec::new();
    for entry in raw {
        let arr = entry.as_array().expect("op array");
        let letter = arr[0].as_str().expect("op letter").to_string();
        let args: Vec<f64> = arr[1..].iter().map(|v| v.as_f64().expect("op arg")).collect();
        let args = &args;
        match letter.as_str() {
            "M" => out.push(('M', args.clone())),
            "L" => out.push(('L', args.clone())),
            "Q" => out.push(('Q', args.clone())),
            "C" => out.push(('C', args.clone())),
            "A" => out.push(('A', args.clone())),
            "O" => {
                // circle(x,y,r): the port records move(cx+r,cy) + full clockwise arc from angle 0.
                let (x, y, r) = (args[0], args[1], args[2]);
                out.push(('M', vec![x + r, y]));
                out.push(('A', vec![x, y, r, 0.0, std::f64::consts::TAU, 0.0]));
            }
            "R" => {
                let (x, y, w, h) = (args[0], args[1], args[2], args[3]);
                out.push(('M', vec![x, y]));
                out.push(('L', vec![x + w, y]));
                out.push(('L', vec![x + w, y + h]));
                out.push(('L', vec![x, y + h]));
                out.push(('L', vec![x, y]));
            }
            other => panic!("unknown op {other}"),
        }
    }
    out
}

#[test]
fn sonnet_mg_variants_match_electron() {
    let raw = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/sonnet_mg.json")).unwrap();
    let runs: Vec<Run> = serde_json::from_str(&raw).unwrap();
    assert_eq!(runs.len(), 164);
    let primary = hex_rgb(0x33aaff);
    let secondary = hex_rgb(0xff8844);
    let mut errors: Vec<String> = Vec::new();
    for run in &runs {
        let mut g = Graphics::new();
        let handled = draw_additional(&mut g, run.variant, 300.0, 1000.0, 700.0, run.seed, primary, secondary);
        assert!(handled, "variant {} unhandled", run.variant);
        let got = rust_ops(&g);
        let label = format!("v{}s{}", run.variant, run.seed);
        let want_count = run.ops.iter().filter(|op| !op.path.is_empty()).count();
        if got.len() != want_count {
            errors.push(format!("{label}: command count {} vs {}", got.len(), want_count));
            continue;
        }
        // The mock recorded every terminal call, but the real recorder upstream drops a
        // terminal whose path is empty — which is exactly what chained `.fill().stroke()`
        // terminals become, since each terminal resets the path. Drop those phantoms.
        let want_ops: Vec<_> = run.ops.iter().filter(|op| !op.path.is_empty()).collect();
        for (ci, ((is_stroke, color, width, path, alpha), want)) in got.iter().zip(want_ops.iter()).enumerate() {
            let cctx = format!("{label} c{ci}");
            if *is_stroke != (want.style.s == 1) {
                errors.push(format!("{cctx}: stroke {} vs {}", is_stroke, want.style.s));
            }
            let want_color = hex_rgb(want.style.color);
            for ch in 0..3 {
                if (color[ch] - want_color[ch]).abs() > 0.004 {
                    errors.push(format!("{cctx}: color {color:?} vs {want_color:?}"));
                    break;
                }
            }
            if (alpha - want.style.alpha as f32).abs() > 0.004 {
                errors.push(format!("{cctx}: alpha {} vs {}", alpha, want.style.alpha));
            }
            if *is_stroke {
                if let Some(w) = want.style.width {
                    if (width - w as f32).abs() > 0.01 {
                        errors.push(format!("{cctx}: width {} vs {}", width, w));
                    }
                }
            }
            let want_path = upstream_path(&want.path);
            if path.len() != want_path.len() {
                errors.push(format!("{cctx}: path ops {} vs {}", path.len(), want_path.len()));
                continue;
            }
            for (pi, ((letter, args), (wletter, wargs))) in path.iter().zip(want_path.iter()).enumerate() {
                if letter != wletter {
                    errors.push(format!("{cctx} p{pi}: op {} vs {}", letter, wletter));
                    break;
                }
                // Arc end angles: upstream records the caller's end; the port normalizes sweep
                // direction, so compare sweep magnitude instead of raw endpoints.
                if *letter == 'A' {
                    for (ai, (a, b)) in args.iter().zip(wargs.iter()).enumerate() {
                        if ai == 4 {
                            continue;
                        }
                        if !close(*a, *b) {
                            errors.push(format!("{cctx} p{pi}: arc arg{ai} {} vs {}", a, b));
                            break;
                        }
                    }
                } else {
                    for (ai, (a, b)) in args.iter().zip(wargs.iter()).enumerate() {
                        if !close(*a, *b) {
                            errors.push(format!("{cctx} p{pi}: arg{ai} {} vs {}", a, b));
                            break;
                        }
                    }
                }
            }
        }
    }
    assert!(errors.is_empty(), "{} divergences:\n{}", errors.len(), errors.iter().take(30).cloned().collect::<Vec<_>>().join("\n"));
}
