//! Fixture comparison — bravaisBlockPlate pure model.

use folia_ui_rune::bravais::*;

fn fixture() -> serde_json::Value {
    serde_json::from_str(include_str!("bravaisPlateFixture.json")).expect("fixture json")
}

fn close(a: f64, b: f64, ctx: &str) {
    assert!((a - b).abs() < 1e-7, "{ctx}: {a} vs {b}");
}

fn rect_of(v: &serde_json::Value) -> PlateRect {
    PlateRect {
        x: v["x"].as_f64().unwrap(),
        y: v["y"].as_f64().unwrap(),
        width: v["width"].as_f64().unwrap(),
        height: v["height"].as_f64().unwrap(),
    }
}

#[test]
fn plate_frames_match() {
    for row in fixture()["frames"].as_array().unwrap() {
        let got = get_plate_frame(
            row["column"].as_i64().unwrap() as i32,
            row["row"].as_i64().unwrap() as i32,
            row["anchorX"].as_f64(),
            row["anchorY"].as_f64(),
        );
        let want = rect_of(&row["result"]);
        let ctx = format!("frame {row}");
        close(got.x, want.x, &ctx);
        close(got.y, want.y, &ctx);
        close(got.width, want.width, &ctx);
        close(got.height, want.height, &ctx);
    }
}

#[test]
fn disjoint_rects_match() {
    for row in fixture()["disjoint"].as_array().unwrap() {
        let rects: Vec<PlateRect> = row["rects"].as_array().unwrap().iter().map(rect_of).collect();
        let got = disjoint_rects(&rects);
        let want: Vec<PlateRect> = row["result"].as_array().unwrap().iter().map(rect_of).collect();
        let ctx = format!("disjoint {}", row["label"]);
        assert_eq!(got.len(), want.len(), "{ctx} count: {got:?} vs {want:?}");
        for (g, w) in got.iter().zip(want.iter()) {
            close(g.x, w.x, &ctx);
            close(g.y, w.y, &ctx);
            close(g.width, w.width, &ctx);
            close(g.height, w.height, &ctx);
        }
    }
}

#[test]
fn plate_paths_match() {
    for row in fixture()["paths"].as_array().unwrap() {
        let frame = rect_of(&row["frame"]);
        let holes: Vec<PlateRect> = row["holes"].as_array().unwrap().iter().map(rect_of).collect();
        let got = build_plate_path(frame, &holes);
        assert_eq!(got, row["result"].as_str().unwrap(), "path for {row}");
    }
}
