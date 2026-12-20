// Port of machi/scenes/station/stationSeed.ts — what changes per song at the gas station
// (seed-only, no renderer): what the three stalls hold (at least one taxi), the car colors,
// the taxi company's livery, whether cars sit at the pumps and on the open ground, which car
// blinks its hazards, the wind, the puddles.

use crate::seed_hash::Rng;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Stall {
    Taxi,
    Sedan,
    Empty,
}

#[derive(Debug, Clone, PartialEq)]
pub struct StationVariation {
    pub stalls: Vec<Stall>,
    /// Color indices (into the scene's car color table) for the sedans, the pump car, the
    /// kei truck.
    pub car_colors: Vec<u32>,
    pub pump_color: u32,
    pub kei_color: u32,
    pub taxi_livery: u32,
    pub pump_car: bool,
    pub kei_truck: bool,
    /// The stall blinking its hazards, -1 is none.
    pub hazard_stall: i32,
    pub wind_yaw: f64,
    pub wind_slant: f64,
    pub puddle_offset: [f64; 2],
    pub puddle_amount: f64,
}

const STALL_PATTERNS: [[Stall; 3]; 6] = [
    [Stall::Taxi, Stall::Sedan, Stall::Taxi],
    [Stall::Sedan, Stall::Taxi, Stall::Taxi],
    [Stall::Taxi, Stall::Taxi, Stall::Sedan],
    [Stall::Taxi, Stall::Empty, Stall::Taxi],
    [Stall::Sedan, Stall::Taxi, Stall::Empty],
    [Stall::Empty, Stall::Taxi, Stall::Sedan],
];

pub fn resolve_variation(seed: &str, color_count: u32, livery_count: u32) -> StationVariation {
    let mut random = Rng::from_str(&format!("station:{seed}"));
    let mut pick = |min: f64, max: f64, random: &mut Rng| min + (max - min) * random.next();
    let stalls =
        STALL_PATTERNS[(random.next() * STALL_PATTERNS.len() as f64).floor() as usize % STALL_PATTERNS.len()].to_vec();
    let occupied: Vec<usize> = stalls
        .iter()
        .enumerate()
        .filter_map(|(index, kind)| if *kind == Stall::Sedan { Some(index) } else { None })
        .collect();
    // The original draws in sequence; keep the exact draw order for determinism parity.
    let car_colors: Vec<u32> = stalls.iter().map(|_| (random.next() * color_count as f64).floor() as u32).collect();
    let pump_color = (random.next() * color_count as f64).floor() as u32;
    let kei_color = (random.next() * color_count as f64).floor() as u32;
    let taxi_livery = (random.next() * livery_count as f64).floor() as u32;
    let pump_car = random.next() < 0.7;
    let kei_truck = random.next() < 0.6;
    let hazard = if !occupied.is_empty() && random.next() < 0.75 {
        occupied[(random.next() * occupied.len() as f64).floor() as usize % occupied.len()] as i32
    } else {
        -1
    };
    StationVariation {
        stalls,
        car_colors,
        pump_color,
        kei_color,
        taxi_livery,
        pump_car,
        kei_truck,
        hazard_stall: hazard,
        wind_yaw: pick(-0.6, 0.6, &mut random),
        wind_slant: pick(0.06, 0.2, &mut random),
        puddle_offset: [pick(-40.0, 40.0, &mut random), pick(-40.0, 40.0, &mut random)],
        puddle_amount: pick(0.45, 0.75, &mut random),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn at_least_one_taxi() {
        for index in 0..30 {
            let variation = resolve_variation(&format!("song-{index}"), 6, 3);
            assert!(variation.stalls.contains(&Stall::Taxi), "every song gets a taxi");
        }
    }

    #[test]
    fn deterministic_per_seed() {
        assert_eq!(resolve_variation("雨の夜", 6, 3), resolve_variation("雨の夜", 6, 3));
        assert_ne!(resolve_variation("雨の夜", 6, 3), resolve_variation("晴れの日", 6, 3));
    }

    #[test]
    fn hazards_only_on_occupied_stalls() {
        for index in 0..40 {
            let variation = resolve_variation(&format!("s{index}"), 6, 3);
            if variation.hazard_stall >= 0 {
                assert_eq!(variation.stalls[variation.hazard_stall as usize], Stall::Sedan, "hazards on a sedan");
            }
        }
    }

    #[test]
    fn colors_stay_in_range() {
        for index in 0..20 {
            let variation = resolve_variation(&format!("c{index}"), 6, 3);
            assert!(variation.car_colors.iter().all(|&c| c < 6));
            assert!(variation.pump_color < 6 && variation.kei_color < 6 && variation.taxi_livery < 3);
        }
    }
}
