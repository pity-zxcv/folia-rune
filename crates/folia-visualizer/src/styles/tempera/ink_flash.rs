// Original tempera/temperaInkFlash.ts: the deterministic drum-hit ink model. Rendering consumes
// InkFlashFrame; everything here is seek-stable and has no accumulated playback state.
use folia_core::DrumHits;

pub const TEX_W: usize = 512;
pub const TEX_H: usize = 320;
pub const TEXTURE_COUNT: usize = 4;
pub const HIT_FLOOR: f32 = 0.4;
pub const HIT_GAP: f64 = 0.2;
pub const FLASH_HOLD: f64 = 0.16;
pub const FLASH_FALL: f64 = 0.09;
pub const FLASH_ATTACK: f64 = 0.015;
pub const FLASH_ALPHA: f64 = 0.28;
pub const STAIN_ALPHA: f64 = 0.07;
pub const INK_THRESHOLD: f32 = 0.68;
pub const STAIN_LIFT: f64 = 0.9;
pub const DRUM_HAT: u8 = 2;

fn clamp01(value: f64) -> f64 {
    value.clamp(0.0, 1.0)
}

/// The LCG stream of the original; hit shape and stain placement derive directly from it.
pub struct SeededRandom(u32);
impl SeededRandom {
    pub fn new(seed: u32) -> Self {
        let state = seed.wrapping_mul(2654435761).wrapping_add(12345);
        Self(if state == 0 { 1 } else { state })
    }
    pub fn next(&mut self) -> f64 {
        self.0 = self.0.wrapping_mul(1664525).wrapping_add(1013904223);
        f64::from(self.0) / 4294967296.0
    }
}

/// Kick/snare hit indices after the strength floor, hat exclusion and minimum spacing.
pub fn flash_indices(hits: &DrumHits) -> Vec<usize> {
    let mut picked = Vec::new();
    let mut last = f64::NEG_INFINITY;
    for index in 0..hits.times.len().min(hits.strengths.len()).min(hits.kinds.len()) {
        if hits.kinds[index] == DRUM_HAT || hits.strengths[index] < HIT_FLOOR || hits.times[index] - last < HIT_GAP {
            continue;
        }
        picked.push(index);
        last = hits.times[index];
    }
    picked
}

pub fn find_last_flash(hits: &DrumHits, indices: &[usize], time: f64) -> isize {
    indices.partition_point(|&index| hits.times[index] <= time) as isize - 1
}

/// 15 ms rise, 160 ms hold, exponential fall with a 90 ms time constant.
pub fn flash_envelope(age: f64) -> f64 {
    if age < 0.0 {
        0.0
    } else if age < FLASH_ATTACK {
        age / FLASH_ATTACK
    } else if age < FLASH_ATTACK + FLASH_HOLD {
        1.0
    } else {
        (-(age - FLASH_ATTACK - FLASH_HOLD) / FLASH_FALL).exp()
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct InkLayer {
    /// row xy/zw map screen px into texture uv; offsets are texture uv offsets.
    pub rows: [f32; 4],
    pub offsets: [f32; 2],
    pub alpha: f32,
    pub texture: usize,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct InkFlashFrame {
    pub visible: bool,
    pub stain: InkLayer,
    /// newest flash first, previous flash second, both still fading
    pub flashes: [InkLayer; 2],
}

const EMPTY_LAYER: InkLayer = InkLayer { rows: [0.0; 4], offsets: [0.0; 2], alpha: 0.0, texture: 0 };

fn place_layer(rotation: f64, scale_x: f64, scale_y: f64, offset_x: f64, offset_y: f64) -> ([f32; 4], [f32; 2]) {
    let (sin, cos) = rotation.sin_cos();
    let span_x = TEX_W as f64 * scale_x;
    let span_y = TEX_H as f64 * scale_y;
    (
        [(cos / span_x) as f32, (sin / span_x) as f32, (-sin / span_y) as f32, (cos / span_y) as f32],
        [(offset_x / span_x) as f32, (offset_y / span_y) as f32],
    )
}

/// Resolve the stain and the newest two flashes for one absolute time. No state is accumulated:
/// seeking to the same time gives the same layers.
pub fn ink_flash_frame(
    time: f64,
    width: f64,
    height: f64,
    strength: f64,
    hits: Option<&DrumHits>,
    paragraph_index: usize,
) -> InkFlashFrame {
    let mut frame = InkFlashFrame { visible: false, stain: EMPTY_LAYER, flashes: [EMPTY_LAYER, EMPTY_LAYER] };
    let Some(hits) = hits.filter(|_| strength > 0.0) else { return frame };
    let indices = flash_indices(hits);
    if indices.is_empty() {
        return frame;
    }
    let last = find_last_flash(hits, &indices, time);
    let unit = width.min(height);
    let cover = width.hypot(height) / TEX_H as f64;
    let mut lift = 0.0f64;
    for slot in 0..2usize {
        let position = last - slot as isize;
        let hit_time = if position >= 0 { hits.times[indices[position as usize]] } else { f64::NEG_INFINITY };
        let envelope = flash_envelope(time - hit_time);
        if envelope < 0.01 {
            continue;
        }
        lift = lift.max(envelope);
        let mut random = SeededRandom::new((hit_time * 100.0).round() as u32);
        let texture = (random.next() * TEXTURE_COUNT as f64).floor() as usize % TEXTURE_COUNT;
        let rotation = (random.next() - 0.5) * 0.7;
        let scale = cover * (1.0 + random.next() * 0.15);
        let mirror = if random.next() < 0.5 { -1.0 } else { 1.0 };
        let (rows, offsets) = place_layer(
            rotation,
            scale * mirror,
            scale,
            random.next() * TEX_W as f64 * scale,
            random.next() * TEX_H as f64 * scale,
        );
        frame.flashes[slot] =
            InkLayer { rows, offsets, alpha: clamp01(envelope * FLASH_ALPHA * strength) as f32, texture };
    }
    let mut stain_random = SeededRandom::new(paragraph_index as u32 * 7 + 3);
    let texture = (stain_random.next() * TEXTURE_COUNT as f64).floor() as usize % TEXTURE_COUNT;
    let (rows, offsets) =
        place_layer(0.0, cover, cover, stain_random.next() * width, stain_random.next() * height - time * unit * 0.006);
    frame.stain = InkLayer {
        rows,
        offsets,
        alpha: (STAIN_ALPHA * strength.min(1.0) * (1.0 - STAIN_LIFT * lift)) as f32,
        texture,
    };
    frame.visible = frame.stain.alpha.max(frame.flashes[0].alpha).max(frame.flashes[1].alpha) >= 0.003;
    frame
}

/// Value-noise lattice whose coordinates wrap at the octave's period, exactly the original's
/// tileable field. One table is shared by every octave of a noise worker.
fn noise_table(seed: u32) -> Vec<f32> {
    let mut random = SeededRandom::new(seed);
    (0..256 * 256).map(|_| random.next() as f32).collect()
}

fn wrap(value: isize, period: isize) -> usize {
    value.rem_euclid(period.max(1)) as usize
}

fn noise_at(table: &[f32], x: f64, y: f64, period_x: isize, period_y: isize) -> f64 {
    let xi = x.floor() as isize;
    let yi = y.floor() as isize;
    let xf = x - x.floor();
    let yf = y - y.floor();
    let u = xf * xf * (3.0 - 2.0 * xf);
    let v = yf * yf * (3.0 - 2.0 * yf);
    let at = |a: isize, b: isize| f64::from(table[wrap(b, period_y) * 256 + wrap(a, period_x)]);
    let mix = |a: f64, b: f64, k: f64| a + (b - a) * k;
    mix(mix(at(xi, yi), at(xi + 1, yi), u), mix(at(xi, yi + 1), at(xi + 1, yi + 1), u), v)
}

/// Tileable fBm over texture coordinates in 0..1; every octave doubles its lattice frequency.
fn tileable_fbm(table: &[f32], u: f64, v: f64, cells_x: usize, cells_y: usize, octaves: usize) -> f64 {
    let mut sum = 0.0;
    let mut amplitude = 0.5;
    let mut norm = 0.0;
    let mut scale = 1usize;
    for _ in 0..octaves {
        sum += amplitude
            * noise_at(
                table,
                u * (cells_x * scale) as f64,
                v * (cells_y * scale) as f64,
                (cells_x * scale) as isize,
                (cells_y * scale) as isize,
            );
        norm += amplitude;
        amplitude *= 0.5;
        scale *= 2;
    }
    sum / norm
}

fn generate_one(index: usize) -> Vec<u8> {
    const CELLS_X: usize = 8;
    const CELLS_Y: usize = 5;
    let cloud = noise_table(101 + index as u32 * 17);
    let warp = noise_table(907 + index as u32 * 31);
    let shade = noise_table(4409 + index as u32 * 13);
    let mut field = vec![0.0f64; TEX_W * TEX_H];
    let mut mottle = vec![0.0f64; TEX_W * TEX_H];
    for y in 0..TEX_H {
        for x in 0..TEX_W {
            let u = x as f64 / TEX_W as f64;
            let v = y as f64 / TEX_H as f64;
            let wx = tileable_fbm(&warp, u, v, CELLS_X, CELLS_Y, 2) - 0.5;
            let wy = tileable_fbm(&warp, u + 0.37, v + 0.61, CELLS_X, CELLS_Y, 2) - 0.5;
            field[y * TEX_W + x] = tileable_fbm(&cloud, u + wx * 0.04, v + wy * 0.06, CELLS_X, CELLS_Y, 5);
            mottle[y * TEX_W + x] = tileable_fbm(&shade, u + 0.5, v + 0.5, CELLS_X * 3, CELLS_Y * 3, 3);
        }
    }
    let mut sorted = field.clone();
    sorted.sort_by(f64::total_cmp);
    let low = sorted[(sorted.len() as f64 * 0.02) as usize];
    let high = sorted[(sorted.len() as f64 * 0.98) as usize];
    let mut bytes = vec![0u8; TEX_W * TEX_H * 4];
    for index in 0..field.len() {
        let n = (clamp01((field[index] - low) / (high - low)) * 65535.0).round() as u32;
        bytes[index * 4] = (n >> 8) as u8;
        bytes[index * 4 + 1] = (n & 255) as u8;
        bytes[index * 4 + 2] = (255.0 * clamp01(mottle[index])).round() as u8;
        bytes[index * 4 + 3] = 255;
    }
    bytes
}

/// The four tileable noise fields, generated once per process. R/G are the 16-bit ink field
/// and B the mottle, byte-for-byte following the canvas data the original builds in idle slots.
pub fn noise_textures() -> &'static [Vec<u8>] {
    static TEXTURES: std::sync::OnceLock<Vec<Vec<u8>>> = std::sync::OnceLock::new();
    TEXTURES.get_or_init(|| (0..TEXTURE_COUNT).map(generate_one).collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hits() -> DrumHits {
        DrumHits { times: vec![1.0, 1.1, 1.3, 2.0], strengths: vec![0.8, 0.9, 0.3, 0.7], kinds: vec![0, 1, 0, 2], until: None }
    }

    #[test]
    fn filters_hats_weak_and_close_hits() {
        assert_eq!(flash_indices(&hits()), vec![0]);
        assert_eq!(find_last_flash(&hits(), &[0], 0.99), -1);
        assert_eq!(find_last_flash(&hits(), &[0], 1.0), 0);
    }

    #[test]
    fn envelope_matches_attack_hold_exponential_fall() {
        assert_eq!(flash_envelope(-0.1), 0.0);
        assert_eq!(flash_envelope(FLASH_ATTACK), 1.0);
        assert!((flash_envelope(FLASH_ATTACK + FLASH_HOLD) - 1.0).abs() < 1e-9);
        assert!((flash_envelope(FLASH_ATTACK + FLASH_HOLD + FLASH_FALL) - (-1f64).exp()).abs() < 1e-9);
    }

    #[test]
    fn frame_is_seek_stable() {
        let hits = DrumHits { times: vec![1.0, 2.0], strengths: vec![1.0, 0.8], kinds: vec![0, 1], until: None };
        let a = ink_flash_frame(2.1, 800.0, 500.0, 1.0, Some(&hits), 2);
        assert_eq!(a, ink_flash_frame(2.1, 800.0, 500.0, 1.0, Some(&hits), 2));
        assert!(a.visible);
        assert!(!ink_flash_frame(2.1, 800.0, 500.0, 0.0, Some(&hits), 2).visible);
    }
}
