// The character's script through a scene: where it walks, stops and what it does at each moment.

use super::grid::{Grid, terrain};
use super::mood::{Pose, REST};
use super::pet::Doing;

const WALK_SPEED: f64 = 0.09;
const GAIT_STRIDE: f64 = 3.0;

type Stop = (f64, &'static str, f64);

fn scripts(scene: usize) -> &'static [Stop] {
    match scene {
        1 => &[(0.2, "guitar", 14.0), (0.52, "look", 9.0), (0.68, "listen", 10.0), (0.84, "guitar", 12.0)],
        2 => &[(0.3, "type", 12.0), (0.53, "listen", 11.0), (0.75, "tea", 7.0), (0.91, "guitar", 12.0), (0.13, "look", 9.0)],
        3 => &[(0.32, "warm", 14.0), (0.5, "listen", 9.0), (0.7, "look", 9.0), (0.12, "look", 8.0)],
        _ => &[],
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct ActorAt {
    pub x: f64,
    pub act: String,
    pub dir: f64,
    pub time: f64,
    pub left: f64,
}

fn actor_at(stops: &[Stop], world: f64, t: f64) -> ActorAt {
    let walk = |i: usize| (stops[(i + 1) % stops.len()].0 - stops[i].0) * world / WALK_SPEED;
    let duration: f64 = stops.iter().enumerate().map(|(i, stop)| stop.2 + walk(i).abs()).sum();
    let mut time = ((t % duration) + duration) % duration;
    for (i, stop) in stops.iter().enumerate() {
        let (x, act, stay) = *stop;
        if time < stay {
            return ActorAt { x: x * world, act: act.to_string(), dir: 0.0, time, left: stay - time };
        }
        time -= stay;
        let segment = walk(i);
        let dir = segment.signum();
        if time < segment.abs() {
            return ActorAt {
                x: x * world + dir * WALK_SPEED * time,
                act: "walk".to_string(),
                dir,
                time,
                left: segment.abs() - time,
            };
        }
        time -= segment.abs();
    }
    ActorAt { x: stops[0].0 * world, act: stops[0].1.to_string(), dir: 0.0, time: 0.0, left: stops[0].2 }
}

pub fn hill_ground(g: &Grid, x: f64) -> i32 {
    (g.floor as f64 + g.rows as f64 * (0.04 - 0.1 * terrain(x / (g.cols as f64 * 0.45) + 0.3, 5))).floor() as i32
}

#[derive(Clone, Debug, PartialEq)]
pub struct Stage {
    pub scene: usize,
    pub t: f64,
    pub gait: i32,
    pub world: f64,
    pub cam: i32,
    pub x: f64,
    pub y: f64,
    pub act: String,
    pub dir: f64,
    pub time: f64,
    pub left: f64,
    pub spot: f64,
    pub pose: Pose,
    pub trick: Option<Doing>,
}

pub fn stage(g: &Grid, scene: usize, t: f64, walk: Option<f64>, pose: Option<Pose>, trick: Option<Doing>) -> Stage {
    let walk_clock = walk.unwrap_or(t);
    let pose = pose.unwrap_or(REST);
    let stops = scripts(scene);
    if stops.is_empty() {
        return Stage {
            scene,
            t,
            gait: 0,
            world: g.cols as f64,
            cam: 0,
            x: g.cols as f64 * (0.5 + (t * 0.21).sin() * 0.12),
            y: g.horizon as f64 + (t * 0.33).sin() * g.rows as f64 * 0.018,
            act: "fly".to_string(),
            dir: 0.0,
            time: t,
            left: f64::INFINITY,
            spot: 0.0,
            pose,
            trick,
        };
    }
    let world = if scene == 3 { 2.6 } else { 3.0 };
    let actor = actor_at(stops, world, walk_clock);
    let avg = (0..8).map(|i| actor_at(stops, world, walk_clock - 0.2 * i as f64).x / 8.0).sum::<f64>();
    let view = (avg - 0.5).clamp(0.0, world - 1.0) * g.cols as f64;
    let cam = view.floor() as i32;
    let x = (actor.x * g.cols as f64 - view).round() as i32 + cam;
    let walked = actor.time * WALK_SPEED * g.cols as f64 * 115.0 / (g.cols as f64).min(2.0 * g.rows as f64);
    let stride = (walked / GAIT_STRIDE).floor() as i32 % 4;
    let gait = if actor.act == "walk" {
        if pose.halt { stride & !1 } else { stride }
    } else {
        0
    };
    let mut y = if scene == 1 { hill_ground(g, x as f64) } else { g.floor };
    if actor.act == "type" {
        y -= 4;
    }
    if scene == 2 && actor.act == "guitar" {
        y -= 3;
    }
    Stage {
        scene,
        t,
        gait,
        world: g.cols as f64 * world,
        cam,
        x: x as f64 - cam as f64,
        y: y as f64 + 0.85,
        act: actor.act.clone(),
        dir: actor.dir,
        time: actor.time,
        left: actor.left,
        spot: actor.x / world,
        pose,
        trick,
    }
}

/// The script's act at this moment and the seconds left at it.
pub fn act_at(scene: usize, walk: f64) -> ActorAt {
    let stops = scripts(scene);
    if stops.is_empty() {
        return ActorAt { x: 0.0, act: "fly".to_string(), dir: 0.0, time: walk, left: f64::INFINITY };
    }
    let mut actor = actor_at(stops, if scene == 3 { 2.6 } else { 3.0 }, walk);
    actor.x = 0.0;
    actor
}
