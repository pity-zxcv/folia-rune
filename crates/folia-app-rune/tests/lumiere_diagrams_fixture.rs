//! Golden test: lumiere lineart diagram geometry against the Electron original's
//! diagrams.ts specs (crates/folia-app-rune/tests/fixtures/lumiere_diagrams.json).
//! The rust port is flattened (Mesh strokes reference pts ranges) but carries the same
//! LineArtSpec fields; deterministic diagrams are compared bit-for-bit at f32 tolerance.
//! Randomized diagrams (shards/spectrum/canopy/constellation/seedRoots/orbits/corona) are
//! NOT yet compared — upstream key strings for their rng streams are untraced and the
//! fixture used a placeholder key; see ELECTRON-AUDIT-visualizer.md lumiere section.

use folia_visualizer::styles::lumiere::art::{Mesh, Rng, two_sources, interface_line, rings, cross_window, arch, rose, door, tall, cup, rainbow, ripples, rings_at, grating, ruler, mirror, cube, water, glass, gem, focus, fiber, box_of, standing, leaf, sextant, moon, moire, polar, flower, molecule, vine, fern, curtains, horizon, grid, lamp, machine, shards, spectrum, canopy, cells, trails, meteors, corona, roots, orbits, stars};
use serde_json::Value;

fn spec_of(mesh: &Mesh) -> Value {
    let paths: Vec<Value> = mesh.strokes.iter().map(|s| {
        let points: Vec<Value> = mesh.pts[s.start as usize..(s.start as usize + s.count as usize)]
            .iter().map(|p| serde_json::json!([p[0], p[1]])).collect();
        let mut path = serde_json::json!({
            "points": points, "width": s.width, "alpha": s.alpha, "delay": s.delay, "span": s.span,
        });
        if s.dash_on != 0.0 || s.dash_off != 0.0 {
            path["dash"] = serde_json::json!([s.dash_on, s.dash_off]);
        }
        path
    }).collect();
    let nodes: Vec<Value> = mesh.nodes.iter()
        .map(|n| serde_json::json!({ "at": [n.x, n.y], "size": n.size, "delay": n.delay, "twinklePhase": n.phase }))
        .collect();
    serde_json::json!({ "paths": paths, "nodes": nodes })
}

fn close(a: f64, b: f64) -> bool {
    (a - b).abs() <= 1e-5 * a.abs().max(b.abs()).max(1.0)
}

fn compare_values(up: &Value, rs: &Value, path: &str, diffs: &mut Vec<String>) {
    match (up, rs) {
        (Value::Array(a), Value::Array(b)) => {
            if a.len() != b.len() {
                diffs.push(format!("{path}: len {} vs {}", a.len(), b.len()));
                return;
            }
            for (i, (x, y)) in a.iter().zip(b.iter()).enumerate() {
                compare_values(x, y, &format!("{path}[{i}]"), diffs);
            }
        }
        (Value::Object(a), Value::Object(b)) => {
            for (k, v) in a {
                match b.get(k) {
                    Some(rv) => compare_values(v, rv, &format!("{path}.{k}"), diffs),
                    None => diffs.push(format!("{path}.{k}: missing in rust")),
                }
            }
        }
        (Value::Number(a), Value::Number(b)) => {
            if !close(a.as_f64().unwrap(), b.as_f64().unwrap()) {
                diffs.push(format!("{path}: {} vs {}", a, b));
            }
        }
        _ => {
            if up != rs {
                diffs.push(format!("{path}: {up} vs {rs}"));
            }
        }
    }
}

fn check(name: &str, fixture: &Value, mesh: Mesh) -> Vec<String> {
    let mut diffs = Vec::new();
    compare_values(&fixture[name], &spec_of(&mesh), name, &mut diffs);
    diffs
}

#[test]
fn lumiere_diagrams_match_upstream() {
    let fixture: Value = serde_json::from_str(
        &std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/lumiere_diagrams.json")).unwrap()
    ).unwrap();
    let mut all: Vec<String> = Vec::new();
    let mut open: Vec<String> = Vec::new();
    let mut run = |name: &str, hardened: bool, build: &dyn Fn(&mut Mesh)| {
        let mut mesh = Mesh::new();
        build(&mut mesh);
        let diffs = check(name, &fixture, mesh);
        eprintln!("{name}: {} diffs", diffs.len());
        if hardened {
            all.extend(diffs.into_iter().take(4));
        } else {
            open.extend(diffs.into_iter().take(4).map(|d| format!("{name}: {d}")));
        }
    };
    // Hardened: zero-divergence ports.
    run("crossWindow", true, &|m| cross_window(0.1, 0.1, 0.3, 0.5, m));
    run("archWindow", true, &|m| arch(0.1, 0.1, 0.3, 0.5, m));
    run("doorSlit", true, &|m| door(0.5, 0.1, 0.8, 0.02, m));
    run("grating", true, &|m| grating(0.5, 0.4, 0.4, 7, m));
    run("mirror", true, &|m| mirror(0.5, 0.4, 0.3, 0.5, m));
    // Extended pairing batch — hardened where zero-diff.
    run("cubeSplitter", true, &|m| cube(0.5, 0.4, 0.2, m));
    run("waterline", true, &|m| water(1.6, 0.5, 0.02, 3.0, m));
    run("magnifier", true, &|m| glass(0.5, 0.4, 0.15, m));
    run("crystal", true, &|m| gem(0.5, 0.4, 0.15, m));
    run("focusMark", true, &|m| focus(0.5, 0.4, 0.0, m));
    run("fiber", true, &|m| fiber([[0.1, 0.1], [0.3, 0.5], [0.6, 0.2], [0.9, 0.6]], 0.01, m));
    run("pinholeBox", true, &|m| box_of(0.5, 0.4, 0.3, 0.2, m));
    run("standingWave", true, &|m| standing(0.0, 1.6, 0.5, 0.05, 3.0, m));
    run("polarizers", true, &|m| polar(0.5, 0.4, 0.15, 0.05, 0.6, m));
    run("vine", true, &|m| vine(0.5, 0.9, 0.1, 0.05, 3.0, m));
    run("bloom", true, &|m| flower(0.5, 0.5, 0.15, 6, m));
    run("bigLeaf", true, &|m| leaf(0.5, 0.5, 0.3, 0.6, m));
    run("sextant", true, &|m| sextant(0.5, 0.5, 0.2, m));
    run("crescent", true, &|m| moon(0.5, 0.4, 0.15, m));
    run("moire", true, &|m| moire(0.5, 0.4, 0.2, 24, 0.1, m));
    run("fernCurl", true, &|m| fern(0.5, 0.5, 0.3, m));
    run("molecule", true, &|m| molecule(0.5, 0.5, 0.15, 0.0, m));
    run("curtains", true, &|m| curtains(1.6, 0.9, m));
    run("horizon", true, &|m| horizon(1.6, 0.5, m));
    // gridPanel/lampHead/projector pairings.
    run("gridPanel", true, &|m| grid([0.1, 0.1], [0.4, 0.4], 4, 3, false, m));
    run("lampHead", true, &|m| lamp(0.5, 0.3, 0.6, 0.15, 0.0, m));
    run("projector", true, &|m| machine(0.5, 0.6, 0.2, m));
    // Randomized diagrams — fixture streams are fresh createRng('fixture-song-seed-001:lineart')
    // per diagram; FNV-1a of that key is 188205289, and rust Rng is the identical mulberry32.
    const RNG_SEED: u32 = 188205289;
    run("shards", true, &|m| shards(1.6, &mut Rng(RNG_SEED), 5, m));
    run("spectrumLines", true, &|m| spectrum(0.1, 0.9, 0.5, 0.3, &mut Rng(RNG_SEED), 6, m));
    run("canopy", true, &|m| canopy(1.6, &mut Rng(RNG_SEED), m));
    run("cells", true, &|m| cells(0.5, 0.5, 0.2, &mut Rng(RNG_SEED), 5, m));
    run("starTrails", true, &|m| trails(0.5, 0.5, &mut Rng(RNG_SEED), 4, 0.3, m));
    run("meteors", true, &|m| meteors(1.6, &mut Rng(RNG_SEED), 4, m));
    run("corona", true, &|m| corona(0.5, 0.4, 0.15, &mut Rng(RNG_SEED), m));
    run("seedRoots", true, &|m| roots(0.5, 0.3, &mut Rng(RNG_SEED), m));
    run("orbits", true, &|m| orbits(0.5, 0.5, &[0.1, 0.15, 0.2], 0.4, 0.6, &mut Rng(RNG_SEED), m));
    run("constellation", true, &|m| stars(1.6, &mut Rng(RNG_SEED), 8, [0.1, 0.1, 1.5, 0.8], 0.0, m));
    run("twoSources", true, &|m| two_sources(0.5, 0.4, 0.2, 0.1, m));
    run("interfaceLine", true, &|m| interface_line(1.6, 0.5, m));
    run("armillary", true, &|m| rings(0.5, 0.5, 0.2, m));
    // Report-only: known divergences under audit (counts at capture time noted).
    run("roseWindow", true, &|m| rose(0.5, 0.4, 0.2, m)); // 94
    run("tallWindows", true, &|m| tall(0.1, 0.9, 0.1, 0.5, 4, m)); // 13
    run("ruler", true, &|m| ruler(0.1, 0.9, 0.5, 8, m)); // 10
    run("ripples", true, &|m| ripples(0.5, 0.5, 0.1, 4, m)); // 4
    run("rings", true, &|m| rings_at(0.5, 0.4, 0.1, 4, m)); // 4
    run("glassCup", true, &|m| cup(0.5, 0.2, 0.1, 0.3, m)); // 2
    run("rainbowArcs", true, &|m| rainbow(0.5, 0.6, 0.3, m)); // 1
    for diff in open.iter().take(30) {
        eprintln!("  OPEN {diff}");
    }
    assert!(all.is_empty(), "{} diffs", all.len());
}
