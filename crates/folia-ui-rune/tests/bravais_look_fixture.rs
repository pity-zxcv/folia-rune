//! Fixture comparison — bravaisLook.ts + libraryWallLook.ts.

use folia_ui_rune::bravais::*;

fn fixture() -> serde_json::Value {
    serde_json::from_str(include_str!("bravaisLookFixture.json")).expect("fixture json")
}

fn look_of(name: &str) -> WallLook {
    match name {
        "partial" => WallLook::Partial,
        "clear" => WallLook::Clear,
        _ => WallLook::Solid,
    }
}

fn look_name(look: WallLook) -> &'static str {
    match look {
        WallLook::Solid => "solid",
        WallLook::Partial => "partial",
        WallLook::Clear => "clear",
    }
}

fn kind_of(name: &str) -> TileKind {
    match name {
        "content" => TileKind::Content,
        "wall" => TileKind::Wall,
        "window" => TileKind::Window,
        _ => TileKind::Heading,
    }
}

fn kind_name(kind: TileKind) -> &'static str {
    match kind {
        TileKind::Content => "content",
        TileKind::Wall => "wall",
        TileKind::Window => "window",
        TileKind::Heading => "heading",
    }
}

#[test]
fn reserved_matches() {
    for row in fixture()["reserved"].as_array().unwrap() {
        let wall_look = BravaisWallLook {
            look: look_of(row["look"].as_str().unwrap()),
            windows_per_block: row["windowsPerBlock"].as_i64().unwrap() as i32,
        };
        assert_eq!(resolve_reserved_per_block(wall_look), row["result"].as_i64().unwrap() as i32);
    }
}

#[test]
fn empty_kind_matches() {
    for row in fixture()["emptyKind"].as_array().unwrap() {
        let got = resolve_empty_slot_kind(
            look_of(row["look"].as_str().unwrap()),
            row["reserved"].as_bool().unwrap(),
            row["layerMode"].as_str().unwrap() == "finite",
        );
        assert_eq!(kind_name(got), row["result"].as_str().unwrap());
    }
}

#[test]
fn faces_match() {
    for row in fixture()["seeThrough"].as_array().unwrap() {
        let look = look_of(row["look"].as_str().unwrap());
        let kind = kind_of(row["kind"].as_str().unwrap());
        let expanded = row["expanded"].as_bool().unwrap();
        let ctx = format!("{} {kind:?} expanded={expanded}", row["look"]);
        assert_eq!(is_see_through_face(look, kind, expanded), row["seeThrough"].as_bool().unwrap(), "{ctx}");
        let see = is_see_through_face(look, kind, expanded);
        assert_eq!(is_plate_hole(kind, see), row["hole"].as_bool().unwrap(), "{ctx} hole");
        let face = bravais_face_key(Some("item-1"), kind, see);
        match &row["face"] {
            serde_json::Value::Null => assert!(face.is_none(), "{ctx} face should be null"),
            v => assert_eq!(face.as_deref(), v.as_str(), "{ctx} face"),
        }
        let face_null = bravais_face_key(None, kind, see);
        match &row["faceNull"] {
            serde_json::Value::Null => assert!(face_null.is_none(), "{ctx} faceNull should be null"),
            v => assert_eq!(face_null.as_deref(), v.as_str(), "{ctx} faceNull"),
        }
    }
}

#[test]
fn start_slots_match() {
    for row in fixture()["startSlots"].as_array().unwrap() {
        let key = row["key"].as_str();
        let reserved = row["reservedPerBlock"].as_i64().unwrap() as i32;
        let got = resolve_start_slot_key(key, reserved);
        match &row["result"] {
            serde_json::Value::Null => assert!(got.is_none(), "key {:?} res {reserved} should be null, got {got:?}", key),
            v => assert_eq!(got.as_deref(), v.as_str(), "key {:?} res {reserved}", key),
        }
    }
}

#[test]
fn occlusion_matches() {
    for row in fixture()["occlusion"].as_array().unwrap() {
        let look = look_of(row["look"].as_str().unwrap());
        let seam_clear = row["seamClear"].as_bool().unwrap();
        assert_eq!(occludes_player_for(look, seam_clear), row["occludes"].as_bool().unwrap());
        assert_eq!(opens_backdrop_for(look, seam_clear), row["opens"].as_bool().unwrap());
        let (lyrics, blur) = backdrop_report_for(look, seam_clear, true, false);
        assert_eq!(lyrics, row["report"]["lyrics"].as_bool().unwrap());
        assert_eq!(blur, row["report"]["blur"].as_bool().unwrap());
    }
}

#[test]
fn cycle_and_step_match() {
    let f = fixture();
    for row in f["cycle"].as_array().unwrap() {
        assert_eq!(look_name(next_wall_look(look_of(row["look"].as_str().unwrap()))), row["next"].as_str().unwrap());
    }
    for row in f["stepWindows"].as_array().unwrap() {
        let wall_look = BravaisWallLook {
            look: look_of(row["look"].as_str().unwrap()),
            windows_per_block: row["windowsPerBlock"].as_i64().unwrap() as i32,
        };
        let got = step_windows_per_block(wall_look, row["delta"].as_i64().unwrap() as i32);
        match &row["result"] {
            serde_json::Value::Null => assert!(got.is_none()),
            v => assert_eq!(got, v.as_i64().map(|n| n as i32)),
        }
    }
}

#[test]
fn wall_look_utils_match() {
    let f = fixture();
    for row in f["normalize"].as_array().unwrap() {
        assert_eq!(look_name(normalize_library_wall_look(row["v"].as_str().unwrap())), row["result"].as_str().unwrap());
    }
    for row in f["clampWindows"].as_array().unwrap() {
        // 'NaN'/'Infinity' sentinels map to non-finite; null/missing to None.
        let numeric = match row["v"].as_str() {
            Some("NaN") | Some("Infinity") => Some(f64::NAN),
            _ => row["v"].as_f64(),
        };
        // String numbers: '4'/'9' — upstream parses numeric strings; the port
        // caller converts. Emulate: a numeric string becomes its number.
        let numeric = match row["v"].as_str() {
            Some(s) if s.parse::<f64>().is_ok() && !s.trim().is_empty() => Some(s.trim().parse::<f64>().unwrap()),
            Some("NaN") | Some("Infinity") => Some(f64::NAN),
            Some(_) => None, // non-numeric strings fall to default in upstream
            None => numeric,
        };
        // empty/whitespace strings are NaN upstream → default
        if let Some(s) = row["v"].as_str() {
            if s.trim().is_empty() || s.parse::<f64>().is_err() {
                // non-numeric or empty — upstream Number(value) is NaN unless the string is numeric
                let numeric = if s.is_empty() || s.trim().is_empty() { None } else { numeric };
                assert_eq!(clamp_library_wall_windows_per_block(numeric), row["result"].as_i64().unwrap() as i32, "clamp {s:?}");
                continue;
            }
        }
        assert_eq!(clamp_library_wall_windows_per_block(numeric), row["result"].as_i64().unwrap() as i32, "clamp {}", row["v"]);
    }
    for row in f["sharePercent"].as_array().unwrap() {
        assert_eq!(library_wall_window_share_percent(row["k"].as_i64().unwrap() as i32), row["result"].as_i64().unwrap() as i32);
    }
}
