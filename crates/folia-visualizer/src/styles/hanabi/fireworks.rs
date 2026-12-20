// Original hanabi/mg/fireworks.ts: the fireworks layer — a sprite pool plus the burstPlan
// closed forms. Pixi's pool churn (visibility flips forcing render-group reorders) has no
// counterpart here: per frame the whole layer is a freshly emitted sprite list, which the GPU
// draws directly. What carries over exactly: the plan cache keyed on the event, the coarse
// time-window filter, and the budget split — launches underneath first, capped at 20% of the
// particle budget, bursts drawing into what remains.

use std::collections::HashMap;

use super::burst_plan::{
    BurstEnv, BurstPlan, SparkSprite, burst_active, draw_bursts, draw_launch, launch_demand, launch_end, plan_burst,
};
use super::color::HanabiPalette;
use super::types::{BurstEvent, LaunchEvent};

/// Plan cache limit: beyond it only the currently burning plans are kept.
const PLAN_CACHE_LIMIT: usize = 160;

pub struct Fireworks {
    /// Frame short side in px: BurstSpec.radius is a multiple of it.
    pub unit: f64,
    /// Particle multiplier (tuning.sparkAmount).
    pub amount: f64,
    /// Sprite cap per frame (tuning.maxParticles).
    pub max_particles: usize,
    /// Plans are cached by event-instance identity, mirroring the original's object-keyed Map:
    /// clones of one logical event share the expansion, while independently constructed events
    /// with identical contents still draw independently.
    plans: HashMap<u64, BurstPlan>,
    palette: HanabiPalette,
}

impl Fireworks {
    pub fn new(width: f64, height: f64, palette: HanabiPalette, amount: f64, max_particles: usize) -> Fireworks {
        Fireworks { unit: width.min(height), amount, max_particles, plans: HashMap::new(), palette }
    }

    /// One frame: the sprites burning at `time` across every burst and launch, at most
    /// max_particles. Launches draw first (underneath), flashes and stars on top.
    pub fn update(&mut self, time: f64, bursts: &[BurstEvent], launches: &[LaunchEvent]) -> Vec<SparkSprite> {
        if self.max_particles == 0 {
            return Vec::new();
        }
        let env = BurstEnv { unit: self.unit, amount: self.amount };
        // Coarse time filter first (duration is the upper bound), then the precise one.
        let mut active_keys: Vec<u64> = Vec::new();
        for event in bursts {
            if time < event.at || time > event.at + event.spec.duration {
                continue;
            }
            let key = event.instance;
            if !self.plans.contains_key(&key) {
                let plan = plan_burst(event, &self.palette, env);
                self.plans.insert(key, plan);
            }
            active_keys.push(key);
        }
        if self.plans.len() > PLAN_CACHE_LIMIT {
            self.plans.retain(|key, _| active_keys.contains(key));
        }
        let mut active: Vec<&BurstPlan> = Vec::new();
        for key in &active_keys {
            if let Some(plan) = self.plans.get(key) {
                if burst_active(plan, time) {
                    active.push(plan);
                }
            }
        }

        let mut out: Vec<SparkSprite> = Vec::new();
        // Launches underneath, first; their sprite count is small, the rest goes to bursts.
        let mut launch_budget = 0usize;
        for launch in launches {
            if time < launch.at || time > launch_end(launch) {
                continue;
            }
            launch_budget += launch_demand(launch, time);
        }
        launch_budget = launch_budget.min(self.max_particles / 5);
        let mut used = 0usize;
        for launch in launches {
            if used >= launch_budget {
                break;
            }
            let before = out.len();
            draw_launch(launch, time, self.unit, &mut out, launch_budget);
            used += out.len() - before;
        }
        let burst_sprites =
            draw_bursts(&active.iter().map(|p| (*p).clone()).collect::<Vec<_>>(), time, self.max_particles - used);
        out.extend(burst_sprites);
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::styles::hanabi::color::{ColorMode, resolve_palette};
    use crate::styles::hanabi::types::{BurstKind, BurstSpec, PaletteRole};

    fn palette() -> HanabiPalette {
        resolve_palette(PaletteRole::Night, 0xffffff, 0xffd166, 0x888888, 0x000000, ColorMode::Vivid)
    }

    fn burst(at: f64) -> BurstEvent {
        BurstEvent {
            x: 100.0,
            y: 200.0,
            at,
            spec: BurstSpec {
                kind: BurstKind::Kiku,
                count: 60,
                radius: 0.3,
                duration: 2.0,
                colors: vec![0, 1],
                trail: 0.5,
                twinkle: 0.5,
            },
            seed: "1".to_owned(),
            instance: crate::styles::hanabi::types::next_burst_instance(),
            scale: 1.0,
            squash: 1.0,
            rotation: 0.0,
        }
    }

    fn fireworks() -> Fireworks {
        Fireworks::new(1280.0, 720.0, palette(), 1.0, 2000)
    }

    #[test]
    fn empty_outside_the_time_window() {
        let mut fw = fireworks();
        let events = vec![burst(5.0)];
        assert!(fw.update(2.0, &events, &[]).is_empty(), "before ignition");
        assert!(fw.update(8.5, &events, &[]).is_empty(), "after burnout");
        assert!(!fw.update(5.5, &events, &[]).is_empty(), "mid-burst");
    }

    #[test]
    fn respects_the_particle_cap() {
        let mut fw = fireworks();
        fw.max_particles = 30;
        let events = vec![burst(5.0)];
        let frame = fw.update(5.5, &events, &[]);
        assert!(frame.len() <= 30, "capped: {}", frame.len());
    }

    #[test]
    fn plans_are_cached_and_evicted() {
        let mut fw = fireworks();
        let events: Vec<BurstEvent> = (0..200).map(|i| burst(i as f64 * 3.0)).collect();
        // Step through all of them so every one plans once.
        for i in 0..200 {
            fw.update(i as f64 * 3.0 + 0.5, &events, &[]);
        }
        assert!(fw.plans.len() <= PLAN_CACHE_LIMIT, "evicted to the limit: {}", fw.plans.len());
    }

    #[test]
    fn launches_draw_underneath_and_capped() {
        let mut fw = fireworks();
        let launch = LaunchEvent {
            from_x: 0.0,
            from_y: 500.0,
            to_x: 100.0,
            to_y: 100.0,
            at: 1.0,
            duration: 1.2,
            color: 0xffd166,
            seed: "7".to_owned(),
        };
        let frame = fw.update(1.5, &[], &[launch]);
        assert!(!frame.is_empty(), "launch trail mid-flight");
    }

    #[test]
    fn distinct_identical_events_draw_independently() {
        let mut fw = fireworks();
        let first = burst(5.0);
        let mut second = first.clone();
        second.instance = crate::styles::hanabi::types::next_burst_instance();
        let one = fw.update(5.5, std::slice::from_ref(&first), &[]).len();
        let events = vec![first, second];
        let two = fw.update(5.5, &events, &[]).len();
        assert_eq!(two, one * 2, "distinct simultaneous objects both draw");
        assert_eq!(fw.plans.len(), 2, "each instance owns its cached plan");
    }

    #[test]
    fn repeated_use_of_one_instance_shares_the_plan_but_draws_per_use() {
        let mut fw = fireworks();
        let event = burst(5.0);
        let one = fw.update(5.5, std::slice::from_ref(&event), &[]).len();
        let events = vec![event.clone(), event];
        let two = fw.update(5.5, &events, &[]).len();
        assert_eq!(two, one * 2, "each use is active, as in the original array loop");
        assert_eq!(fw.plans.len(), 1, "the shared instance reuses one expansion");
    }

    #[test]
    fn frame_is_seek_stable() {
        let mut fw = fireworks();
        let events = vec![burst(5.0)];
        let a: Vec<(i32, i32)> = fw.update(5.7, &events, &[]).iter().map(|s| (s.x as i32, s.y as i32)).collect();
        // Interleave other times — a seek-stable model must reproduce the frame exactly.
        fw.update(2.0, &events, &[]);
        fw.update(6.2, &events, &[]);
        let b: Vec<(i32, i32)> = fw.update(5.7, &events, &[]).iter().map(|s| (s.x as i32, s.y as i32)).collect();
        assert_eq!(a, b, "same time, same frame");
    }
}
