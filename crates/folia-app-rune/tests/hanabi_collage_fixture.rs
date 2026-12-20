//! Golden test: hanabi collage planning (planShotCollage) dumped from the Electron
//! original. 64 cases over 8 families × 4 variants × 2 seeds covering every recipe
//! and all 11 item kinds; every item field compared at 1e-9, colors exact.

use folia_visualizer::styles::hanabi::collage_plan::{
    plan_shot_collage, CollageBurst, CollageItem, CollageLaunch, CollagePlanInput, CollageRect,
};
use folia_visualizer::styles::hanabi::color::HanabiPalette;
use folia_visualizer::styles::hanabi::types::{BlockStyle, Mood};
use serde_json::Value;

fn close(a: f64, b: f64) -> bool {
    (a - b).abs() <= 1e-9
}

fn num(v: &Value, key: &str) -> f64 {
    v.get(key).and_then(Value::as_f64).unwrap_or(f64::NAN)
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

fn rect(v: &Value) -> CollageRect {
    CollageRect { x: num(v, "x"), y: num(v, "y"), width: num(v, "width"), height: num(v, "height") }
}

/// Compare one rust item against its upstream JSON twin; returns error strings.
fn compare_item(kind: &str, idx: usize, item: &CollageItem, up: &Value) -> Vec<String> {
    let mut errors = Vec::new();
    let case = format!("{kind}#{idx}");
    macro_rules! numcheck {
        ($rust:expr, $key:expr) => {{
            let uv = num(up, $key);
            if !close($rust, uv) {
                errors.push(format!("{case}.{}: rust {} vs upstream {}", $key, $rust, uv));
            }
        }};
    }
    macro_rules! strcheck {
        ($rust:expr, $key:expr) => {{
            let uv = up.get($key).and_then(Value::as_str).unwrap_or("<missing>");
            if $rust != uv {
                errors.push(format!("{case}.{}: rust {:?} vs upstream {:?}", $key, $rust, uv));
            }
        }};
    }
    macro_rules! colcheck {
        ($rust:expr, $key:expr) => {{
            let uv = up.get($key).and_then(Value::as_u64).unwrap_or(u64::MAX);
            if *$rust as u64 != uv {
                errors.push(format!("{case}.{}: rust {:#x} vs upstream {:#x}", $key, $rust, uv));
            }
        }};
    }
    macro_rules! timed {
        ($t:expr) => {{
            numcheck!($t.at, "at");
            numcheck!($t.exit_at, "exitAt");
            numcheck!($t.exit_duration, "exitDuration");
        }};
    }
    match item {
        CollageItem::Strip { style, x, y, length, thickness, rotation, color, speed, from, timed } => {
            strcheck!(format!("{:?}", style).to_lowercase(), "style");
            numcheck!(*x, "x");
            numcheck!(*y, "y");
            numcheck!(*length, "length");
            numcheck!(*thickness, "thickness");
            numcheck!(*rotation, "rotation");
            colcheck!(color, "color");
            numcheck!(*speed, "speed");
            let uv = up.get("from").and_then(Value::as_i64).unwrap_or(i64::MIN);
            if *from as i64 != uv {
                errors.push(format!("{case}.from: rust {from} vs upstream {uv}"));
            }
            timed!(timed);
        }
        CollageItem::Echo { x, y, width, height, rotation, text, color, size, axis_x, speed, alpha, timed } => {
            numcheck!(*x, "x");
            numcheck!(*y, "y");
            numcheck!(*width, "width");
            numcheck!(*height, "height");
            numcheck!(*rotation, "rotation");
            strcheck!(text.as_str(), "text");
            colcheck!(color, "color");
            numcheck!(*size, "size");
            let uv = up.get("axis").and_then(Value::as_str).unwrap_or(if *axis_x { "x" } else { "y" });
            let rust_axis = if *axis_x { "x" } else { "y" };
            if rust_axis != uv {
                errors.push(format!("{case}.axis: rust {rust_axis} vs upstream {uv}"));
            }
            numcheck!(*speed, "speed");
            numcheck!(*alpha, "alpha");
            timed!(timed);
        }
        CollageItem::Sticker { shape, x, y, size, rotation, color, label, front, timed } => {
            strcheck!(format!("{:?}", shape).to_lowercase(), "shape");
            numcheck!(*x, "x");
            numcheck!(*y, "y");
            numcheck!(*size, "size");
            numcheck!(*rotation, "rotation");
            colcheck!(color, "color");
            let up_label_present = up.get("label").map(|v| v.is_string()).unwrap_or(false);
            match (label, up_label_present) {
                (None, false) => {}
                (Some(l), true) => {
                    let uv = up["label"].as_str().unwrap();
                    if l.as_str() != uv {
                        errors.push(format!("{case}.label: rust {:?} vs upstream {:?}", l, uv));
                    }
                }
                (r, v) => errors.push(format!("{case}.label presence mismatch: rust {:?} upstream-present {}", r, v)),
            }
            let uv = up.get("front").and_then(Value::as_bool);
            if let Some(uv) = uv {
                if *front != uv {
                    errors.push(format!("{case}.front: rust {front} vs upstream {uv}"));
                }
            }
            timed!(timed);
        }
        CollageItem::Tape { x, y, length, width, rotation, color, pattern, timed } => {
            numcheck!(*x, "x");
            numcheck!(*y, "y");
            numcheck!(*length, "length");
            numcheck!(*width, "width");
            numcheck!(*rotation, "rotation");
            colcheck!(color, "color");
            strcheck!(format!("{:?}", pattern).to_lowercase(), "pattern");
            timed!(timed);
        }
        CollageItem::Patch { x, y, width, height, rotation, color, pattern, dark, timed } => {
            numcheck!(*x, "x");
            numcheck!(*y, "y");
            numcheck!(*width, "width");
            numcheck!(*height, "height");
            numcheck!(*rotation, "rotation");
            colcheck!(color, "color");
            strcheck!(format!("{:?}", pattern).to_lowercase(), "pattern");
            let uv = up.get("dark").and_then(Value::as_bool).unwrap_or(false);
            if *dark != uv {
                errors.push(format!("{case}.dark: rust {dark} vs upstream {uv}"));
            }
            timed!(timed);
        }
        CollageItem::Window { x, y, width, height, rotation, bar, title, timed } => {
            numcheck!(*x, "x");
            numcheck!(*y, "y");
            numcheck!(*width, "width");
            numcheck!(*height, "height");
            numcheck!(*rotation, "rotation");
            numcheck!(*bar, "bar");
            strcheck!(title.as_str(), "title");
            timed!(timed);
        }
        CollageItem::Label { x, y, text, color, size, rotation, timed } => {
            numcheck!(*x, "x");
            numcheck!(*y, "y");
            strcheck!(text.as_str(), "text");
            colcheck!(color, "color");
            numcheck!(*size, "size");
            numcheck!(*rotation, "rotation");
            timed!(timed);
        }
        CollageItem::Headline { x, y, text, color, size, rotation, timed } => {
            numcheck!(*x, "x");
            numcheck!(*y, "y");
            strcheck!(text.as_str(), "text");
            colcheck!(color, "color");
            numcheck!(*size, "size");
            numcheck!(*rotation, "rotation");
            timed!(timed);
        }
        CollageItem::Pop { x, y, icon, color, size, rotation, at, duration } => {
            numcheck!(*x, "x");
            numcheck!(*y, "y");
            strcheck!(icon.as_str(), "icon");
            colcheck!(color, "color");
            numcheck!(*size, "size");
            numcheck!(*rotation, "rotation");
            numcheck!(*at, "at");
            numcheck!(*duration, "duration");
        }
        CollageItem::Whoosh { icon, from_x, from_y, to_x, to_y, at, duration, color, size } => {
            strcheck!(icon.as_str(), "icon");
            numcheck!(*from_x, "fromX");
            numcheck!(*from_y, "fromY");
            numcheck!(*to_x, "toX");
            numcheck!(*to_y, "toY");
            numcheck!(*at, "at");
            numcheck!(*duration, "duration");
            colcheck!(color, "color");
            numcheck!(*size, "size");
        }
        CollageItem::Floater { shape, x, y, rise, size, color, at, duration, sway } => {
            strcheck!(format!("{:?}", shape).to_lowercase(), "shape");
            numcheck!(*x, "x");
            numcheck!(*y, "y");
            numcheck!(*rise, "rise");
            numcheck!(*size, "size");
            colcheck!(color, "color");
            numcheck!(*at, "at");
            numcheck!(*duration, "duration");
            numcheck!(*sway, "sway");
        }
    }
    errors
}

fn kind_name(item: &CollageItem) -> &'static str {
    match item {
        CollageItem::Strip { .. } => "strip",
        CollageItem::Echo { .. } => "echo",
        CollageItem::Sticker { .. } => "sticker",
        CollageItem::Tape { .. } => "tape",
        CollageItem::Patch { .. } => "patch",
        CollageItem::Window { .. } => "window",
        CollageItem::Label { .. } => "label",
        CollageItem::Headline { .. } => "headline",
        CollageItem::Pop { .. } => "pop",
        CollageItem::Whoosh { .. } => "whoosh",
        CollageItem::Floater { .. } => "floater",
    }
}

#[test]
fn hanabi_collage_matches_electron() {
    let raw = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/hanabi_collage.json")).unwrap();
    let fixture: Value = serde_json::from_str(&raw).unwrap();
    let mut errors: Vec<String> = Vec::new();
    let cases = fixture["cases"].as_array().unwrap();
    let pal = palette();
    let mut total_items = 0usize;

    for case in cases {
        let inp = &case["input"];
        let label = inp["seed"].as_str().unwrap().to_string();
        let bursts: Vec<CollageBurst> = inp["bursts"]
            .as_array()
            .unwrap()
            .iter()
            .map(|b| CollageBurst {
                x: num(b, "x"),
                y: num(b, "y"),
                at: num(b, "at"),
                kind: match b["kind"].as_str().unwrap() {
                    "kiku" => folia_visualizer::styles::hanabi::types::BurstKind::Kiku,
                    "botan" => folia_visualizer::styles::hanabi::types::BurstKind::Botan,
                    other => panic!("fixture kind {other}"),
                },
                main: b["main"].as_bool().unwrap(),
                radius: num(b, "radius"),
            })
            .collect();
        let launches: Vec<CollageLaunch> = inp["launches"]
            .as_array()
            .unwrap()
            .iter()
            .map(|l| CollageLaunch {
                from_x: num(l, "fromX"),
                from_y: num(l, "fromY"),
                to_x: num(l, "toX"),
                to_y: num(l, "toY"),
                at: num(l, "at"),
                duration: num(l, "duration"),
            })
            .collect();
        let motifs: Vec<String> = inp["motifs"].as_array().unwrap().iter().map(|m| m.as_str().unwrap().to_string()).collect();
        let icons: Vec<String> = inp["icons"].as_array().unwrap().iter().map(|m| m.as_str().unwrap().to_string()).collect();
        let keyword = inp["keyword"].as_str().map(str::to_string);
        let opening = if inp["opening"].is_null() {
            None
        } else {
            Some((inp["opening"]["title"].as_str().unwrap(), inp["opening"]["artist"].as_str()))
        };
        let input = CollagePlanInput {
            seed: &label,
            family: inp["family"].as_str().unwrap(),
            mood: Mood::Neutral,
            is_bridge: inp["isBridge"].as_bool().unwrap(),
            block: if inp["block"].as_str().unwrap() == "tile" { BlockStyle::Tile } else { BlockStyle::Marker },
            shot_number: inp["shotNumber"].as_u64().unwrap() as usize,
            bounds: rect(&inp["bounds"]),
            screen: rect(&inp["screen"]),
            screen_at: None,
            unit: num(inp, "unit"),
            palette: &pal,
            enter_at: num(inp, "enterAt"),
            exit_at: num(inp, "exitAt"),
            exit_duration: num(inp, "exitDuration"),
            start: num(inp, "start"),
            end: num(inp, "end"),
            keyword,
            motifs: &motifs,
            bursts: &bursts,
            launches: &launches,
            amount: num(inp, "amount"),
            icons: &icons,
            previous: inp["previous"].as_str().map(|p| match p {
                "strips" => folia_visualizer::styles::hanabi::collage_plan::CollageRecipe::Strips,
                other => panic!("fixture previous {other}"),
            }),
            opening,
        };
        let plan = plan_shot_collage(&input);

        // Recipe.
        let up_recipe = case["plan"]["recipe"].as_str().unwrap_or("<null>");
        let rust_recipe = plan.recipe.map(|r| format!("{:?}", r).to_lowercase());
        let rust_recipe = rust_recipe.as_deref().unwrap_or("<null>");
        if rust_recipe != up_recipe {
            errors.push(format!("{label}: recipe rust {rust_recipe} vs upstream {up_recipe}"));
        }

        // Items — kinds sequence must match exactly.
        let up_items = case["plan"]["items"].as_array().unwrap();
        if plan.items.len() != up_items.len() {
            errors.push(format!("{label}: item count {} vs upstream {}", plan.items.len(), up_items.len()));
            continue;
        }
        for (i, (item, up)) in plan.items.iter().zip(up_items.iter()).enumerate() {
            total_items += 1;
            let kind = kind_name(item);
            let up_kind = up["kind"].as_str().unwrap_or("<missing>");
            if kind != up_kind {
                errors.push(format!("{label} item{i}: kind rust {kind} vs upstream {up_kind}"));
                continue;
            }
            for err in compare_item(&label, i, item, up) {
                errors.push(err);
            }
        }
    }

    if !errors.is_empty() {
        let shown: Vec<String> = errors.iter().take(30).cloned().collect();
        panic!("{} divergences across {} cases/{} items:\n{}", errors.len(), cases.len(), total_items, shown.join("\n"));
    }
    println!("hanabi collage: {} cases, {} items, zero divergence", cases.len(), total_items);
}
