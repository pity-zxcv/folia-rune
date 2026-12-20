// Original visualizerSeedHash.ts: the deterministic hashing shared by sonnet, tempera, lumiere
// and hanabi — FNV-1a string hashing, salted seed mixing, per-index 0..1 jitter and the keyed
// mulberry32 stream. No global random state; seek, rebuild and warmup all produce the same frame.

/// FNV-1a 32-bit string hash, over UTF-16 code units like the original's charCodeAt.
pub fn hash_seed(value: &str) -> u32 {
    let mut hash: u32 = 2166136261;
    for unit in value.encode_utf16() {
        hash ^= u32::from(unit);
        hash = hash.wrapping_mul(16777619);
    }
    hash
}

/// Mixes a numeric seed with a salt so different sub-systems stay decorrelated.
pub fn mix_seed(seed: u32, salt: u32) -> u32 {
    (seed ^ salt).wrapping_mul(2654435761)
}

/// Deterministic 0..1 jitter per element index.
pub fn hash01(seed: u32, index: u32, salt: u32) -> f64 {
    f64::from(mix_seed(seed.wrapping_add(index.wrapping_add(1).wrapping_mul(97)), salt)) / 4294967296.0
}

/// The keyed random stream: mulberry32, 32-bit state.
pub struct Rng {
    state: u32,
}

impl Rng {
    pub fn new(seed: u32) -> Self {
        Rng { state: seed }
    }

    pub fn from_str(seed: &str) -> Self {
        Rng { state: hash_seed(seed) }
    }

    /// The same stream but starting after `skip` values: each draw adds one constant, so
    /// skipping is O(1).
    pub fn at(seed: u32, skip: u32) -> Self {
        Rng { state: seed.wrapping_add(skip.wrapping_mul(0x6d2b79f5)) }
    }

    pub fn next(&mut self) -> f64 {
        self.state = self.state.wrapping_add(0x6d2b79f5);
        let mut t = self.state;
        t = (t ^ (t >> 15)).wrapping_mul(t | 1);
        t = (t.wrapping_add((t ^ (t >> 7)).wrapping_mul(t | 61))) ^ t;
        f64::from(t ^ (t >> 14)) / 4294967296.0
    }
}

impl Iterator for Rng {
    type Item = f64;
    fn next(&mut self) -> Option<f64> {
        Some(Rng::next(self))
    }
}
