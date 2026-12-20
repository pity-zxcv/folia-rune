//! Golden test: hanabi ornament kit math (sites placement, glyph selection, count/colour
//! picking, exit timing, scatter rejection sampling) dumped from the Electron original with
//! synthetic controlled inputs: 7 placements x 5 colour modes.

use folia_visualizer::seed_hash::Rng;
use folia_visualizer::styles::hanabi::color::{ColorMode, HanabiPalette, resolve_palette};
use folia_visualizer::styles::hanabi::ornament_kit::{AnchorFrame, Kit, KitInput};
use folia_visualizer::styles::hanabi::types::{OrnamentColor, OrnamentKind, OrnamentLayer, OrnamentPlacement, OrnamentSpec, PaletteRole};
use serde_json::Value;

fn close(a: f64, b: f64) -> bool {
    a == b || (a - b).abs() <= 1e-9
}

fn arr(v: &Value) -> Vec<f64> {
    v.as_array().unwrap().iter().filter_map(Value::as_f64).collect()
}

fn placement(name: &str) -> OrnamentPlacement {
    match name {
        "behind" => OrnamentPlacement::Behind,
        "around" => OrnamentPlacement::Around,
        "corners" => OrnamentPlacement::Corners,
        "line-start" => OrnamentPlacement::LineStart,
        "line-end" => OrnamentPlacement::LineEnd,
        "screen" => OrnamentPlacement::Screen,
        _ => OrnamentPlacement::Glyphs,
    }
}

fn color_mode(name: &str) -> OrnamentColor {
    match name {
        "spark" => OrnamentColor::Spark,
        "block" => OrnamentColor::Block,
        "paper" => OrnamentColor::Paper,
        "glow" => OrnamentColor::Glow,
        _ => OrnamentColor::Accent,
    }
}

fn palette() -> HanabiPalette {
    // The fixture palette is synthetic (sparks red/green/blue, blocks 111111/222222,
    // paper eeeeee, glow abcdef, accent 123456) — construct it directly rather than
    // through resolve_palette so the hex values match exactly.
    let mut p = resolve_palette(PaletteRole::Night, 0, 0, 0, 0, ColorMode::Vivid);
    p.sparks = vec![0xff0000, 0x00ff00, 0x0000ff];
    p.blocks = vec![0x111111, 0x222222];
    p.paper = 0xeeeeee;
    p.glow = 0xabcdef;
    p.accent = 0x123456;
    p
}

fn anchors() -> Vec<AnchorFrame> {
    vec![
        AnchorFrame { x: 100.0, y: 200.0, size: 40.0, alpha: 1.0, blank: false, sung_at: 1.0, sung_end: 1.3, landed_at: 1.4 },
        AnchorFrame { x: 150.0, y: 200.0, size: 40.0, alpha: 1.0, blank: false, sung_at: 1.5, sung_end: 1.8, landed_at: 1.9 },
        AnchorFrame { x: 200.0, y: 200.0, size: 40.0, alpha: 1.0, blank: true, sung_at: 2.0, sung_end: 2.2, landed_at: 2.3 },
        AnchorFrame { x: 250.0, y: 200.0, size: 48.0, alpha: 1.0, blank: false, sung_at: 2.5, sung_end: 2.9, landed_at: 3.0 },
        AnchorFrame { x: 310.0, y: 200.0, size: 36.0, alpha: 1.0, blank: false, sung_at: 3.2, sung_end: 3.6, landed_at: 3.7 },
    ]
}

#[test]
fn kit_math_matches_upstream() {
    let text = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/hanabi_kit.json")).expect("fixture");
    let root: Value = serde_json::from_str(&text).expect("json");
    let palette = palette();
    let anchor_frames = anchors();
    let mut failures = 0;

    for case in root.get("cases").and_then(Value::as_array).expect("cases") {
        let pl = case.get("placement").and_then(Value::as_str).unwrap();
        let cm = case.get("colorMode").and_then(Value::as_str).unwrap();
        let label = format!("{pl}/{cm}");
        let spec = OrnamentSpec {
            kind: OrnamentKind::Ring,
            placement: placement(pl),
            density: 0.7,
            scale: 1.2,
            color: color_mode(cm),
            delay: 0.25,
            layer: OrnamentLayer::Back,
        };
        let input = KitInput {
            spec: &spec,
            enter_at: 0.5,
            exit_at: 10.0,
            exit_duration: 0.8,
            bounds: (60.0, 160.0, 300.0, 90.0),
            anchors_rest: &anchor_frames,
            amount: 1.0,
            width: 1440.0,
            height: 900.0,
            palette: &palette,
        };
        let kit = Kit::build(&input);
        for (field, got, key) in [
            ("start", kit.start, "start"),
            ("end", kit.end, "end"),
            ("size", kit.size, "size"),
            ("cx", kit.cx, "cx"),
            ("cy", kit.cy, "cy"),
            ("hw", kit.hw, "hw"),
            ("hh", kit.hh, "hh"),
        ] {
            let want = case.get(key).and_then(Value::as_f64).unwrap();
            if !close(got, want) {
                println!("FAIL {label}.{field}: rust {got} vs upstream {want}");
                failures += 1;
            }
        }
        if kit.vertical != case.get("vertical").and_then(Value::as_bool).unwrap() {
            println!("FAIL {label}.vertical: rust {} vs upstream {}", kit.vertical, case.get("vertical").unwrap());
            failures += 1;
        }
        // glyphs
        let want_glyphs = case.get("glyphs").and_then(Value::as_array).unwrap();
        if kit.glyphs.len() != want_glyphs.len() {
            println!("FAIL {label}.glyphs len: rust {} vs upstream {}", kit.glyphs.len(), want_glyphs.len());
            failures += 1;
        } else {
            for (g, w) in kit.glyphs.iter().zip(want_glyphs) {
                let wa = arr(w);
                let row = [g.index as f64, g.x, g.y, g.size, g.sung_at, g.sung_end, g.landed_at];
                for (a, b) in row.iter().zip(wa.iter()) {
                    if !close(*a, *b) {
                        println!("FAIL {label}.glyph: rust {row:?} vs upstream {wa:?}");
                        failures += 1;
                        break;
                    }
                }
            }
        }
        // counts
        let want_counts = arr(case.get("counts").unwrap());
        for (i, (b, m)) in [(2.4, 1usize), (10.0, 6), (28.0, 6)].iter().enumerate() {
            let got = kit.count(*b, *m) as f64;
            if !close(got, want_counts[i]) {
                println!("FAIL {label}.count({b},{m}): rust {got} vs upstream {}", want_counts[i]);
                failures += 1;
            }
        }
        // colors
        let want_colors: Vec<u64> = case.get("colors").and_then(Value::as_array).unwrap().iter().filter_map(Value::as_u64).collect();
        for (i, w) in want_colors.iter().enumerate() {
            let got = kit.color(i as i32) as u64;
            if got != *w {
                println!("FAIL {label}.color({i}): rust {got:#x} vs upstream {w:#x}");
                failures += 1;
            }
        }
        // exits
        let want_exits = arr(case.get("exits").unwrap());
        for (i, t) in [9.0f64, 10.0, 10.4, 10.8, 11.0].iter().enumerate() {
            let got = kit.exit(*t, 0.1);
            if !close(got, want_exits[i]) {
                println!("FAIL {label}.exit({t}): rust {got} vs upstream {}", want_exits[i]);
                failures += 1;
            }
        }
        // lastSung — upstream -Infinity serializes as JSON null.
        let want_sung = case.get("lastSung").and_then(Value::as_array).unwrap();
        for (i, t) in [0.5f64, 1.2, 2.7, 99.0].iter().enumerate() {
            let got = kit.last_sung(*t);
            let want = want_sung[i].as_f64().unwrap_or(f64::NEG_INFINITY);
            if !close(got, want) {
                println!("FAIL {label}.lastSung({t}): rust {got} vs upstream {want}");
                failures += 1;
            }
        }
        // sites
        let site_sets = case.get("siteSets").unwrap();
        for (mode, max_g) in [("single", 3usize), ("single", 8), ("scatter", 3), ("scatter", 8)] {
            let key = format!("{mode}:{max_g}");
            let want = site_sets.get(&key).and_then(Value::as_array).unwrap();
            let got = kit.sites(mode == "scatter", max_g);
            if got.len() != want.len() {
                println!("FAIL {label}.sites[{key}] len: rust {} vs upstream {}", got.len(), want.len());
                failures += 1;
                continue;
            }
            for (s, w) in got.iter().zip(want) {
                let wa = arr(w);
                let row = [s.x, s.y, s.w, s.h, s.angle, s.glyph as f64, s.start, if s.hollow { 1.0 } else { 0.0 }];
                for (a, b) in row.iter().zip(wa.iter()) {
                    if !close(*a, *b) {
                        println!("FAIL {label}.sites[{key}]: rust {row:?} vs upstream {wa:?}");
                        failures += 1;
                        break;
                    }
                }
            }
        }
        // scatter: consumes the kit rng stream keyed `{seed}:ornament:{kind}:{placement}`.
        // Upstream captures 8 draws against the first scatter-mode site; sites/count/color
        // consume no rng, so the stream is fresh here.
        let probe = kit.sites(true, 3)[0];
        let mut rng = Rng::from_str(&format!("seedX:ornament:ring:{}", placement_key(pl)));
        let want_scatter = case.get("scatters").and_then(Value::as_array).unwrap();
        for w in want_scatter {
            let wa = arr(w);
            let (x, y) = kit.scatter(&probe, &mut rng);
            if !close(x, wa[0]) || !close(y, wa[1]) {
                println!("FAIL {label}.scatter: rust ({x},{y}) vs upstream ({},{})", wa[0], wa[1]);
                failures += 1;
            }
        }
    }

    assert_eq!(failures, 0, "{failures} kit divergences");
}

fn placement_key(name: &str) -> &str {
    name
}
