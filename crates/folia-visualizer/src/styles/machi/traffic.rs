// Port of machi/engine/actors/schedules.ts — the occasional car on the road, a pure function
// of ambient time and seed: time is cut into windows, each window's hash decides whether a car
// passes, on which lane, in which color; at most one car at a time. Lanes reach past the
// plinth so cars drive in from beyond the base edge.

use crate::seed_hash::{hash_seed, hash01};

/// A lane the scene hands in, as a straight run from one end to the other.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Lane {
    pub from: [f64; 2],
    pub to: [f64; 2],
}

/// Car speed in m/s (about 23 km/h — a residential street).
pub const CAR_SPEED: f64 = 6.5;
pub const CAR_WINDOW: f64 = 9.5;

/// A car in flight: the lane it drives, the metres along it, the color pick.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CarPass {
    pub lane: usize,
    pub distance: f64,
    pub color_index: u32,
}

fn lane_length(lane: &Lane) -> f64 {
    (lane.to[0] - lane.from[0]).hypot(lane.to[1] - lane.from[1])
}

/// The car on the road at `time` (ambient clock), or none. `chance` is each window's
/// probability of hosting a car.
pub fn resolve_car(time: f64, seed: &str, lanes: &[Lane], chance: f64) -> Option<CarPass> {
    if lanes.is_empty() {
        return None;
    }
    let key = hash_seed(&format!("car:{seed}"));
    let window = (time / CAR_WINDOW).floor() as i64;
    // A car can straddle into the next window: check the previous window's car too.
    for index in [window, window - 1] {
        // Negative window indices wrap modulo 2^32 in the hash, while the window arithmetic
        // itself remains signed exactly as in TypeScript.
        let hash_index = index as u32;
        if hash01(key, hash_index, 0x11) > chance {
            continue;
        }
        let start = index as f64 * CAR_WINDOW + hash01(key, hash_index, 0x22) * (CAR_WINDOW * 0.5);
        let local = time - start;
        let lane = (hash01(key, hash_index, 0x33) * lanes.len() as f64).floor() as usize;
        let lane = lane.min(lanes.len() - 1);
        if local < 0.0 || local > lane_length(&lanes[lane]) / CAR_SPEED {
            continue;
        }
        return Some(CarPass {
            lane,
            distance: local * CAR_SPEED,
            color_index: (hash01(key, hash_index, 0x44) * 1000.0).floor() as u32,
        });
    }
    None
}

/// A car's world position: interpolated along its lane.
pub fn car_position(pass: &CarPass, lanes: &[Lane]) -> [f64; 2] {
    let lane = &lanes[pass.lane];
    let length = lane_length(lane);
    let t = if length > 0.0 { (pass.distance / length).min(1.0) } else { 0.0 };
    [lane.from[0] + (lane.to[0] - lane.from[0]) * t, lane.from[1] + (lane.to[1] - lane.from[1]) * t]
}

/// The lane's heading (radians about y, matching the direction of travel).
pub fn lane_heading(lane: &Lane) -> f64 {
    (-(lane.to[1] - lane.from[1])).atan2(lane.to[0] - lane.from[0])
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lanes() -> Vec<Lane> {
        vec![Lane { from: [-8.0, 3.0], to: [8.0, 3.0] }, Lane { from: [8.0, 4.5], to: [-8.0, 4.5] }]
    }

    #[test]
    fn cars_are_seek_stable() {
        let lanes = lanes();
        assert_eq!(resolve_car(37.42, "7", &lanes, 0.62), resolve_car(37.42, "7", &lanes, 0.62), "pure in time");
    }

    #[test]
    fn traffic_happens_but_not_constantly() {
        let lanes = lanes();
        let mut cars = 0;
        for tick in 0..600 {
            if resolve_car(tick as f64 * 0.2, "3", &lanes, 0.62).is_some() {
                cars += 1;
            }
        }
        assert!(cars > 30, "cars pass: {cars}");
        assert!(cars < 400, "but the street stays quiet: {cars}");
    }

    #[test]
    fn never_two_cars_at_once_by_construction() {
        // The resolution returns at most one pass — the structure guarantees it.
        let lanes = lanes();
        for tick in 0..300 {
            let _ = resolve_car(tick as f64 * 0.1, "11", &lanes, 0.62);
        }
    }

    #[test]
    fn position_interpolates_along_the_lane() {
        let lanes = lanes();
        let pass = CarPass { lane: 0, distance: 8.0, color_index: 0 };
        let pos = car_position(&pass, &lanes);
        assert!((pos[0] - 0.0).abs() < 1e-9, "halfway along the 16m lane: {pos:?}");
        assert!((pos[1] - 3.0).abs() < 1e-9);
    }

    #[test]
    fn distance_never_exceeds_the_lane() {
        let lanes = lanes();
        for tick in 0..1000 {
            if let Some(pass) = resolve_car(tick as f64 * 0.1, "5", &lanes, 0.9) {
                let length = (lanes[pass.lane].to[0] - lanes[pass.lane].from[0])
                    .hypot(lanes[pass.lane].to[1] - lanes[pass.lane].from[1]);
                assert!(pass.distance <= length + 1e-6, "within the lane");
            }
        }
    }

    #[test]
    fn lane_heading_matches_the_actor_rotation() {
        assert_eq!(lane_heading(&Lane { from: [0.0, 0.0], to: [1.0, 0.0] }), 0.0);
        assert_eq!(lane_heading(&Lane { from: [0.0, 0.0], to: [0.0, 1.0] }), -std::f64::consts::FRAC_PI_2);
    }

    #[test]
    fn zero_chance_means_no_cars() {
        let lanes = lanes();
        for tick in 0..500 {
            assert!(resolve_car(tick as f64, "3", &lanes, 0.0).is_none());
        }
    }
}
