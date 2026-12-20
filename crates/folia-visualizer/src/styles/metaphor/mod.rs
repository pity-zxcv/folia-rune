// Metaphor (隐喻): lyrics and ornaments as amorphous ink — metaballs and glyphs drawn into one
// field and thresholded — under a camera that edits in hard cuts rather than tweening.
// Port of the original `src/components/visualizer/metaphor/`. Pure logic first; the GPU pipeline
// (ink field + develop passes) follows.

pub mod beats;
pub mod camera;
pub mod figures;
pub mod glyphs;
pub mod gpu;
pub mod layout;
pub mod palette;
pub mod program;
pub mod runtime;
pub mod shapes;
pub mod tuning;
pub mod view;

/// mulberry32, the original `createVisualizerRng` — one stream per seeded key.
/// Matches nebbia's copy; both are the same JavaScript semantics (signed imul, unsigned shifts).
#[derive(Clone, Copy)]
pub struct Rng(u32);

impl Rng {
    /// `createVisualizerRng(seed)`: string seeds go through FNV-1a first.
    pub fn seeded(seed: &str) -> Self {
        Rng(crate::seed_hash::hash_seed(seed))
    }

    pub fn next(&mut self) -> f64 {
        self.0 = self.0.wrapping_add(0x6d2b_79f5);
        let state = self.0 as i32;
        let mixed = ((state as u32) ^ ((state as u32) >> 15)) as i32;
        let mut t = mixed.wrapping_mul(1 | state);
        let bits = t as u32;
        t = t.wrapping_add(((bits ^ (bits >> 7)) as i32).wrapping_mul(61 | t)) ^ t;
        f64::from((t as u32) ^ ((t as u32) >> 14)) / 4_294_967_296.0
    }
}
