//! Golden test: hanabi burst planning (planBurst + star evaluators + launch head) dumped
//! from the Electron original. Covers all 14 burst kinds × 2 seeds × 2 variants, comparing
//! every star plan field bitwise (1e-9) plus evaluator sample series.

use folia_visualizer::styles::hanabi::burst_plan::{
    launch_end, launch_head, plan_burst, star_brightness, star_color, star_position, star_size, BurstEnv,
};
use folia_visualizer::styles::hanabi::color::HanabiPalette;
use folia_visualizer::styles::hanabi::types::{BurstEvent, BurstKind, BurstSpec, LaunchEvent};
use serde_json::Value;

fn close(a: f64, b: f64) -> bool {
    (a - b).abs() <= 1e-9
}

fn num(v: &Value, key: &str) -> f64 {
    v.get(key).and_then(Value::as_f64).unwrap_or(f64::NAN)
}

/// Per-channel tolerance of ±1 for colour mixes: both sides compute the identical f64
/// interpolation and round, so exact ties straddling a .5 rounding boundary can land one
/// channel-step apart (3 of ~8000 sampled evaluations in this fixture, always one channel
/// off by one). Every continuous input (positions, brightness, sizes, all star fields) is
/// compared at 1e-9 — the ±1 covers only the final integer rounding.
fn color_close(a: u32, b: u32) -> bool {
    if a == b {
        return true;
    }
    (0..3).all(|shift| {
        let av = ((a >> (shift * 8)) & 255) as i64;
        let bv = ((b >> (shift * 8)) & 255) as i64;
        (av - bv).abs() <= 1
    })
}

fn kind_of(s: &str) -> BurstKind {
    match s {
        "kiku" => BurstKind::Kiku,
        "botan" => BurstKind::Botan,
        "yanagi" => BurstKind::Yanagi,
        "kamuro" => BurstKind::Kamuro,
        "senrin" => BurstKind::Senrin,
        "ring" => BurstKind::Ring,
        "heart" => BurstKind::Heart,
        "star" => BurstKind::Star,
        "palm" => BurstKind::Palm,
        "crossette" => BurstKind::Crossette,
        "strobe" => BurstKind::Strobe,
        "hachi" => BurstKind::Hachi,
        "willow-ring" => BurstKind::WillowRing,
        "mine" => BurstKind::Mine,
        other => panic!("unknown kind {other}"),
    }
}

fn palette() -> HanabiPalette {
    HanabiPalette {
        ink: 0x112233,
        paper: 0xf5f0e6,
        blocks: vec![0xd0463c, 0x2c3d63],
        sparks: vec![0xffc47a, 0xff8fd0, 0x8fc8f5, 0xb4f0cf],
        accent: 0xe8c24a,
        glow: 0xffe0b0,
    }
}

#[test]
fn hanabi_burst_matches_electron() {
    let raw = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/hanabi_burst.json")).unwrap();
    let fixture: Value = serde_json::from_str(&raw).unwrap();
    let mut errors: Vec<String> = Vec::new();
    let cases = fixture["cases"].as_array().unwrap();
    let mut compared_stars = 0usize;

    for case in cases {
        let label = format!("{}/v{}", case["seed"].as_str().unwrap(), case["variant"]);
        let ev = &case["event"];
        let spec = &ev["spec"];
        let event = BurstEvent {
            x: num(ev, "x"),
            y: num(ev, "y"),
            at: num(ev, "at"),
            spec: BurstSpec {
                kind: kind_of(spec["kind"].as_str().unwrap()),
                count: spec["count"].as_u64().unwrap() as u32,
                radius: num(spec, "radius"),
                duration: num(spec, "duration"),
                colors: spec["colors"].as_array().unwrap().iter().map(|c| c.as_u64().unwrap() as u32).collect(),
                trail: num(spec, "trail"),
                twinkle: num(spec, "twinkle"),
            },
            seed: ev["seed"].as_str().unwrap().to_string(),
            instance: 0,
            scale: num(ev, "scale"),
            // Upstream defaults: squash ?? 1, rotation ?? 0.
            squash: if ev["squash"].is_null() { 1.0 } else { num(ev, "squash") },
            rotation: if ev["rotation"].is_null() { 0.0 } else { num(ev, "rotation") },
        };
        let env = BurstEnv { unit: num(&case["env"], "unit"), amount: num(&case["env"], "amount") };
        let plan = plan_burst(&event, &palette(), env);

        let up_stars = case["stars"].as_array().unwrap();
        if plan.stars.len() != up_stars.len() {
            errors.push(format!("{label}: star count {} vs upstream {}", plan.stars.len(), up_stars.len()));
            continue;
        }
        for (i, (star, up)) in plan.stars.iter().zip(up_stars.iter()).enumerate() {
            compared_stars += 1;
            for (key, rust_val) in [
                ("x0", star.x0), ("y0", star.y0), ("vx", star.vx), ("vy", star.vy),
                ("drag", star.drag), ("fall", star.fall), ("start", star.start), ("life", star.life),
                ("size", star.size), ("shift", star.shift), ("trail", star.trail),
                ("fadeTail", star.fade_tail), ("strobe", star.strobe), ("strobeFrom", star.strobe_from),
                ("twinkle", star.twinkle), ("glitter", star.glitter), ("spiral", star.spiral),
                ("spin", star.spin), ("phase", star.phase), ("depth", star.depth), ("rank", star.rank),
            ] {
                let uv = num(up, key);
                if !close(rust_val, uv) {
                    errors.push(format!("{label} star{i}.{key}: rust {rust_val} vs upstream {uv}"));
                }
            }
            for (key, rust_val) in [
                ("color", star.color as u64), ("endColor", star.end_color as u64),
                ("trailColor", star.trail_color as u64), ("segments", star.segments as u64),
                ("tex", star.tex as u64),
            ] {
                let uv = up.get(key).and_then(Value::as_u64).unwrap_or(u64::MAX);
                if rust_val != uv {
                    errors.push(format!("{label} star{i}.{key}: rust {rust_val:#x} vs upstream {uv:#x}"));
                }
            }
        }
        // Flashes.
        let up_flashes = case["flashes"].as_array().unwrap();
        if plan.flashes.len() != up_flashes.len() {
            errors.push(format!("{label}: flash count {} vs upstream {}", plan.flashes.len(), up_flashes.len()));
        } else {
            for (i, (flash, up)) in plan.flashes.iter().zip(up_flashes.iter()).enumerate() {
                for (key, rust_val) in
                    [("x", flash.x), ("y", flash.y), ("at", flash.at), ("size", flash.size), ("life", flash.life)]
                {
                    let uv = num(up, key);
                    if !close(rust_val, uv) {
                        errors.push(format!("{label} flash{i}.{key}: rust {rust_val} vs upstream {uv}"));
                    }
                }
                let uv = up["color"].as_u64().unwrap_or(u64::MAX);
                if flash.color as u64 != uv {
                    errors.push(format!("{label} flash{i}.color: rust {:#x} vs upstream {:#x}", flash.color, uv));
                }
            }
        }
        // Evaluator sample series (first 3 stars).
        for (si, series) in case["samples"].as_array().unwrap().iter().enumerate() {
            if si >= plan.stars.len() {
                break;
            }
            let star = &plan.stars[si];
            for (fi, frame) in series.as_array().unwrap().iter().enumerate() {
                let tau = num(frame, "tau");
                let (x, y) = star_position(star, tau);
                if !close(x, num(frame, "x")) || !close(y, num(frame, "y")) {
                    errors.push(format!("{label} star{si} frame{fi} pos: rust ({x},{y}) vs upstream ({},{})", num(frame, "x"), num(frame, "y")));
                }
                let b = star_brightness(star, tau);
                if !close(b, num(frame, "brightness")) {
                    errors.push(format!("{label} star{si} frame{fi} brightness: rust {b} vs upstream {}", num(frame, "brightness")));
                }
                let c = star_color(star, tau);
                let uc = frame["color"].as_u64().unwrap_or(u64::MAX) as u32;
                if !color_close(c, uc) {
                    errors.push(format!("{label} star{si} frame{fi} color: rust {c:#x} vs upstream {uc:#x}"));
                }
                let sz = star_size(star, tau);
                if !close(sz, num(frame, "size")) {
                    errors.push(format!("{label} star{si} frame{fi} size: rust {sz} vs upstream {}", num(frame, "size")));
                }
            }
        }
    }

    // Launches.
    for launch in fixture["launches"].as_array().unwrap() {
        let ev = &launch["event"];
        let event = LaunchEvent {
            from_x: num(ev, "fromX"),
            from_y: num(ev, "fromY"),
            to_x: num(ev, "toX"),
            to_y: num(ev, "toY"),
            at: num(ev, "at"),
            duration: num(ev, "duration"),
            color: ev["color"].as_u64().unwrap() as u32,
            seed: ev["seed"].as_str().unwrap().to_string(),
        };
        let variant = if ev["seed"].as_str().unwrap().ends_with(":1") { 1.0 } else { 0.0 };
        let end = launch_end(&event);
        if !close(end, num(launch, "end")) {
            errors.push(format!("launch end: rust {end} vs upstream {}", num(launch, "end")));
        }
        for head in launch["heads"].as_array().unwrap() {
            let frac = num(head, "frac");
            let (x, y) = launch_head(&event, frac, 7.0 + variant);
            if !close(x, num(head, "x")) || !close(y, num(head, "y")) {
                errors.push(format!("launch head {frac}: rust ({x},{y}) vs upstream ({},{})", num(head, "x"), num(head, "y")));
            }
        }
    }

    if !errors.is_empty() {
        let shown: Vec<String> = errors.iter().take(30).cloned().collect();
        panic!("{} divergences across {} cases/{} stars:\n{}", errors.len(), cases.len(), compared_stars, shown.join("\n"));
    }
    println!("hanabi burst: {} cases, {} stars, zero divergence", cases.len(), compared_stars);
}
