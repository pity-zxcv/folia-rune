//! Fixture comparison — bravaisPosterComposition seeded compositions.

use folia_ui_rune::bravais::*;

fn fixture() -> serde_json::Value {
    serde_json::from_str(include_str!("bravaisPosterFixture.json")).expect("fixture json")
}

fn close(a: f64, b: f64, ctx: &str) {
    assert!((a - b).abs() < 1e-9, "{ctx}: {a} vs {b}");
}

#[test]
fn seeds_match() {
    for row in fixture()["seeds"].as_array().unwrap() {
        assert_eq!(hash_poster_seed(row["seed"].as_str().unwrap()), row["hash"].as_u64().unwrap() as u32, "seed {row}");
    }
}

#[test]
fn poster_compositions_match() {
    for row in fixture()["posters"].as_array().unwrap() {
        let got = resolve_poster_composition(row["seed"].as_str().unwrap());
        let want = &row["composition"];
        let ctx = format!("poster {}", row["seed"]);
        match (&got.shape, &want["shape"]["kind"]) {
            (PosterShape::Polygon { points }, kind) if kind.as_str() == Some("polygon") => {
                let want_points = want["shape"]["points"].as_array().unwrap();
                assert_eq!(points.len(), want_points.len(), "{ctx} point count");
                for (p, w) in points.iter().zip(want_points.iter()) {
                    close(p.0, w[0].as_f64().unwrap(), &ctx);
                    close(p.1, w[1].as_f64().unwrap(), &ctx);
                }
            }
            (PosterShape::Circle { cx, cy }, kind) if kind.as_str() == Some("circle") => {
                close(*cx, want["shape"]["cx"].as_f64().unwrap(), &ctx);
                close(*cy, want["shape"]["cy"].as_f64().unwrap(), &ctx);
            }
            _ => panic!("{ctx} shape kind mismatch: {:?}", got.shape),
        }
        close(got.ghost.0, want["ghost"]["x"].as_f64().unwrap(), &ctx);
        close(got.ghost.1, want["ghost"]["y"].as_f64().unwrap(), &ctx);
        for (i, w) in want["through"].as_array().unwrap().iter().enumerate() {
            close(got.through[i].0, w["y"].as_f64().unwrap(), &ctx);
            close(got.through[i].1, w["deg"].as_f64().unwrap(), &ctx);
        }
        let want_scraps = want["scraps"].as_array().unwrap();
        assert_eq!(got.scraps.len(), want_scraps.len(), "{ctx} scrap count");
        for (scrap, w) in got.scraps.iter().zip(want_scraps.iter()) {
            close(scrap.x, w["x"].as_f64().unwrap(), &ctx);
            close(scrap.y, w["y"].as_f64().unwrap(), &ctx);
            close(scrap.size, w["size"].as_f64().unwrap(), &ctx);
            close(scrap.deg, w["deg"].as_f64().unwrap(), &ctx);
            close(scrap.opacity, w["opacity"].as_f64().unwrap(), &ctx);
        }
        assert_eq!(got.hatch_side, want["hatch"]["side"].as_str().unwrap(), "{ctx} hatch side");
        close(got.hatch_y, want["hatch"]["y"].as_f64().unwrap(), &ctx);
        close(got.dots.0, want["dots"]["x"].as_f64().unwrap(), &ctx);
        close(got.dots.1, want["dots"]["y"].as_f64().unwrap(), &ctx);
    }
}

#[test]
fn album_compositions_match() {
    for row in fixture()["albums"].as_array().unwrap() {
        let got = resolve_album_composition(row["seed"].as_str().unwrap());
        let want = &row["composition"];
        let ctx = format!("album {}", row["seed"]);
        close(got.cover_deg, want["coverDeg"].as_f64().unwrap(), &ctx);
        close(got.tape.0, want["tape"]["x"].as_f64().unwrap(), &ctx);
        close(got.tape.1, want["tape"]["deg"].as_f64().unwrap(), &ctx);
        close(got.divider.0, want["divider"]["left"].as_f64().unwrap(), &ctx);
        close(got.divider.1, want["divider"]["right"].as_f64().unwrap(), &ctx);
        close(got.underline, want["underline"].as_f64().unwrap(), &ctx);
        close(got.hero.0, want["hero"]["x"].as_f64().unwrap(), &ctx);
        close(got.hero.1, want["hero"]["y"].as_f64().unwrap(), &ctx);
        close(got.hero.2, want["hero"]["deg"].as_f64().unwrap(), &ctx);
        assert_eq!(got.ghost_side, want["ghostSide"].as_str().unwrap(), "{ctx} ghost side");
    }
}

#[test]
fn rise_points_match() {
    for row in fixture()["rises"].as_array().unwrap() {
        let points: Vec<(f64, f64)> = row["points"]
            .as_array()
            .unwrap()
            .iter()
            .map(|p| (p[0].as_f64().unwrap(), p[1].as_f64().unwrap()))
            .collect();
        let got = rise_poster_points(&points, row["rise"].as_f64().unwrap());
        let want = row["result"].as_array().unwrap();
        assert_eq!(got.len(), want.len(), "rise count");
        for (p, w) in got.iter().zip(want.iter()) {
            close(p.0, w[0].as_f64().unwrap(), "rise x");
            close(p.1, w[1].as_f64().unwrap(), "rise y");
        }
    }
}
