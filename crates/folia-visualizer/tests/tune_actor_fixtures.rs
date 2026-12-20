#![cfg(feature = "style-tune")]

use folia_visualizer::styles::tune::actor::paint_actor;
use folia_visualizer::styles::tune::canvas::PixelCanvas;
use folia_visualizer::styles::tune::effects::draw_effects;
use folia_visualizer::styles::tune::grid::{Grid, digest};
use folia_visualizer::styles::tune::mood::{Arms, Eyes, Pose};
use folia_visualizer::styles::tune::pet::{Doing, TrickId};
use folia_visualizer::styles::tune::scenes::draw_scene;
use folia_visualizer::styles::tune::stage::stage;
use folia_visualizer::styles::tune::tuning::Character;
use serde_json::Value;

fn fixture() -> Value {
    serde_json::from_str(include_str!("fixtures/tune-actor-fixtures.json")).expect("tune actor fixture json")
}

fn character(value: &str) -> Character {
    match value {
        "chatgpt" => Character::Chatgpt,
        "claude" => Character::Claude,
        "deepseek" => Character::Deepseek,
        "gemini" => Character::Gemini,
        "folia" => Character::Folia,
        "kimi" => Character::Kimi,
        "glm" => Character::Glm,
        _ => Character::Original,
    }
}

fn trick_id(value: &str) -> TrickId {
    for id in folia_visualizer::styles::tune::pet::TRICK_IDS {
        if id.as_str() == value {
            return *id;
        }
    }
    panic!("unknown trick {value}")
}

fn pose(value: &Value) -> Pose {
    Pose {
        air: value["air"].as_i64().unwrap() as i32,
        dip: value["dip"].as_i64().unwrap() as i32,
        low: value["low"].as_i64().unwrap() as i32,
        step: value["step"].as_i64().unwrap() as i32,
        arms: match value["arms"].as_str().unwrap() {
            "wave" => Arms::Wave,
            "point" => Arms::Point,
            "up" => Arms::Up,
            "mouth" => Arms::Mouth,
            "eyes" => Arms::Eyes,
            "head" => Arms::Head,
            "hold" => Arms::Hold,
            "chest" => Arms::Chest,
            "out" => Arms::Out,
            "low" => Arms::Low,
            _ => Arms::Down,
        },
        side: value["side"].as_i64().unwrap() as i32,
        up: value["up"].as_bool().unwrap(),
        halt: value["halt"].as_bool().unwrap(),
        eyes: match value["eyes"].as_str().unwrap() {
            "closed" => Eyes::Closed,
            "down" => Eyes::Down,
            _ => Eyes::Auto,
        },
        gaze: value["gaze"].as_f64(),
        mouth: value["mouth"].as_bool().unwrap(),
        kick: value["kick"].as_i64().unwrap() as i32,
        flip: value["flip"].as_bool().unwrap(),
    }
}

fn doing(value: &Value) -> Option<Doing> {
    if value.is_null() {
        return None;
    }
    Some(Doing {
        id: trick_id(value["id"].as_str().unwrap()),
        age: value["age"].as_f64().unwrap(),
        clock: value["clock"].as_f64().unwrap(),
        length: value["length"].as_f64().unwrap(),
        keyword: value["keyword"].as_bool().unwrap(),
        variant: value["variant"].as_f64().unwrap(),
    })
}

#[test]
fn tune_actor_pixels_match_upstream_fixture() {
    let fixture = fixture();
    for item in fixture["actors"].as_array().unwrap() {
        let grid = Grid::new(120, 90);
        let pose = pose(&item["pose"]);
        let trick = doing(&item["trick"]);
        let mut s = stage(
            &grid,
            item["scene"].as_u64().unwrap() as usize,
            item["t"].as_f64().unwrap(),
            None,
            Some(pose),
            trick,
        );
        s.act = item["act"].as_str().unwrap().to_string();
        let mut canvas = PixelCanvas::new(48, 48);
        let anchor = paint_actor(
            &mut canvas,
            &s,
            item["beat"].as_f64().unwrap(),
            character(item["character"].as_str().unwrap()),
            if item["name"].as_str().unwrap() == "original-spin" { Some("#ffffff") } else { None },
        );
        assert_eq!(anchor, item["anchor"].as_i64().unwrap() as i32, "{} anchor", item["name"]);
        assert_eq!(digest(&canvas.data), item["digest"].as_u64().unwrap() as u32, "{} pixels", item["name"]);
    }
}

#[test]
fn tune_effect_grids_match_upstream_fixture() {
    let fixture = fixture();
    for item in fixture["effects"].as_array().unwrap() {
        let trick = Doing {
            id: trick_id(item["id"].as_str().unwrap()),
            age: 2.35,
            clock: 2.35,
            length: 6.0,
            keyword: false,
            variant: 0.42,
        };
        let pose = folia_visualizer::styles::tune::tricks::perform(folia_visualizer::styles::tune::mood::REST, Some(trick), true);
        let mut grid = Grid::new(120, 90);
        let s = draw_scene(&mut grid, 1, 4.2, None, Some(pose), Some(trick));
        draw_effects(&mut grid, &s, character(item["character"].as_str().unwrap()), 0.1);
        assert_eq!(digest(&grid.data), item["digest"].as_u64().unwrap() as u32, "{} {}", item["id"], item["character"]);
    }
}
