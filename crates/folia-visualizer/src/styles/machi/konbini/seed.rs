// Port of machi/scenes/konbini/konbiniSeed.ts — the per-song street-corner variation. Same
// song always same corner; a new song rearranges the little things (bike parking, umbrellas,
// poster layout, wind, puddles, door rhythm). Depends only on the seed — no three.js.

use crate::seed_hash::Rng;

#[derive(Debug, Clone, PartialEq)]
pub struct KonbiniVariation {
    /// First bicycle's slot (0 left, 1 by the door), and whether there's a second.
    pub bike_slot: u8,
    pub second_bike: bool,
    /// Slight yaw of the parked bicycles, radians.
    pub bike_yaw: f64,
    /// An umbrella in the door-side stand, and one open on the ground drying.
    pub umbrella_in_stand: bool,
    pub open_umbrella: bool,
    /// Window poster layout 0..2.
    pub poster_layout: u32,
    /// Rain wind yaw (radians around y) and slant (horizontal drift per metre of fall).
    pub wind_yaw: f64,
    pub wind_slant: f64,
    /// Puddle noise translation — each song's puddles grow in different spots.
    pub puddle_offset: [f64; 2],
    /// Puddle coverage 0..1.
    pub puddle_amount: f64,
    /// Phase and interval (seconds) of the occasional door opening during instrumental breaks.
    pub door_phase: f64,
    pub door_interval: f64,
    /// Air-conditioner fan speed, revolutions per second.
    pub fan_speed: f64,
    /// Shelf stocking shuffle seed.
    pub shelf_seed: u32,
}

/// seed → this song's street-corner variation. The original keys the stream as
/// `machi:<seed>`; the same keying applies here.
pub fn resolve_variation(seed: &str) -> KonbiniVariation {
    let mut random = Rng::from_str(&format!("machi:{seed}"));
    let mut next = move || random.next();
    let pick = |min: f64, max: f64, roll: f64| min + (max - min) * roll;
    KonbiniVariation {
        bike_slot: if next() < 0.5 { 0 } else { 1 },
        second_bike: next() < 0.45,
        bike_yaw: pick(-0.12, 0.12, next()),
        umbrella_in_stand: next() < 0.75,
        open_umbrella: next() < 0.35,
        poster_layout: (next() * 3.0).floor() as u32,
        wind_yaw: pick(-0.6, 0.6, next()),
        wind_slant: pick(0.06, 0.2, next()),
        puddle_offset: [pick(-40.0, 40.0, next()), pick(-40.0, 40.0, next())],
        puddle_amount: pick(0.45, 0.75, next()),
        door_phase: next(),
        door_interval: pick(22.0, 40.0, next()),
        fan_speed: pick(1.6, 3.2, next()),
        shelf_seed: (next() * 4294967295.0).floor() as u32,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn deterministic_per_seed() {
        assert_eq!(resolve_variation("42"), resolve_variation("42"));
    }

    #[test]
    fn seeds_diverge() {
        let a = resolve_variation("1");
        let b = resolve_variation("2");
        assert!(a.wind_yaw != b.wind_yaw || a.poster_layout != b.poster_layout || a.bike_slot != b.bike_slot);
    }

    #[test]
    fn values_in_range() {
        for seed in 0..30u32 {
            let v = resolve_variation(&seed.to_string());
            assert!(v.poster_layout <= 2);
            assert!((0.06..=0.2).contains(&v.wind_slant));
            assert!((22.0..=40.0).contains(&v.door_interval));
            assert!((0.45..=0.75).contains(&v.puddle_amount));
        }
    }
}
