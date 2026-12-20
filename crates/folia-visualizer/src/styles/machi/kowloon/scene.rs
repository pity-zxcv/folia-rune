// Port of machi/scenes/kowloon/kowloonScene.ts — the walled-city bar scene's assembly data
// and per-frame direction: the art palette, the glow table, the merged roof spans, the rain
// drips, and the frame driver computing how bright every light and emissive is. The scene
// graph itself is built by street/blocks/bar; this is the choreography.

use crate::color_math::mix_hex_colors;
use crate::seed_hash::Rng;
use crate::styles::machi::beat_fx::{BeatFrame, neon_group};
use crate::styles::machi::director::resolve_flicker;
use crate::styles::machi::mesh_ir::Drip;
use crate::styles::machi::palette::vivid;

use super::layout::{BAR_FRONT, BAR_SIGN, BLOCKS, LEVEL_GROUND, SCREEN, STALL};

/// The walled city's fixed colors.
pub const KOWLOON_ART: &[(&str, &str)] = &[
    ("wallA", "#6b6660"),
    ("wallB", "#7a6e62"),
    ("wallC", "#5d666e"),
    ("wallD", "#857a6b"),
    ("wallE", "#6e6a73"),
    ("slab", "#4c4a47"),
    ("stain", "#3f3a36"),
    ("windowFrame", "#383c43"),
    ("windowDark", "#1c222b"),
    ("cage", "#5a6068"),
    ("rust", "#7a4a33"),
    ("ac", "#c6c4bb"),
    ("acGrille", "#55595e"),
    ("pipe", "#666a70"),
    ("bamboo", "#b9a06a"),
    ("plant", "#4f8a46"),
    ("roofTar", "#3a393b"),
    ("tank", "#557282"),
    ("antenna", "#2b2f35"),
    ("shutter", "#8d9095"),
    ("shutterDark", "#62656a"),
    ("drain", "#1d2026"),
    ("barFrame", "#25222a"),
    ("barFloor", "#2a2426"),
    ("barWall", "#2d2533"),
    ("counter", "#3b2620"),
    ("counterTop", "#6b4a3a"),
    ("chrome", "#aab1b9"),
    ("stool", "#c2384a"),
    ("jukebox", "#8a2f3c"),
    ("signBox", "#1d1a22"),
    ("screenFrame", "#26282d"),
    ("stallGreen", "#2e6a55"),
    ("tarpRed", "#c8423a"),
    ("tarpWhite", "#efe9df"),
    ("table", "#d9d3c5"),
    ("plastic", "#d23a3a"),
    ("stoolBlue", "#2f6fc0"),
    ("crate", "#8a6a45"),
    ("crateBlue", "#2f6fb0"),
    ("scooterA", "#c43c3c"),
    ("scooterB", "#e3dfd2"),
    ("bag", "#22282a"),
    ("gas", "#c9452f"),
    ("holoBase", "#2b2f36"),
    ("neonPink", "#ff4fb0"),
    ("neonCyan", "#3fe8ff"),
    ("neonAmber", "#ffb547"),
    ("shopGlow", "#d6ecff"),
    ("cafeLight", "#ffd2a0"),
    ("cityGlow", "#5a4688"),
    ("pharmacy", "#c9ffe0"),
    ("tube", "#c8f4ff"),
    ("lampCool", "#e2f2ff"),
];

/// The theme-derived colors: the shelf backlight follows the theme's brand; the bar light is
/// warm tinted pink; the hologram cyan leaning toward the theme's LED color.
pub fn theme_art(brand0: &str, interior_light: &str, led: &str) -> [(&'static str, String); 3] {
    [
        ("barBack", vivid(brand0, 0.7, 0.55, 0.66)),
        ("barLight", mix_hex_colors("#ff9fd0", interior_light, 0.45)),
        ("holo", mix_hex_colors("#62f2ff", led, 0.3)),
    ]
}

/// The emissive table: glow role → (color key, brightness level). Above 1 the bloom pass
/// picks it up as a halo.
pub const KOWLOON_GLOWS: &[(&str, &str, f64)] = &[
    ("barBacklight", "barBack", 1.2),
    ("barStrip", "neonCyan", 1.6),
    ("barWindow", "barLight", 0.9),
    ("pendant", "interiorLight", 2.0),
    ("jukebox", "neonAmber", 1.5),
    ("shopGlow", "shopGlow", 0.72),
    ("cafe", "cafeLight", 0.8),
    ("stripPink", "neonPink", 1.3),
    ("stripCyan", "neonCyan", 1.3),
    ("pharmacy", "pharmacy", 0.72),
    ("shopWarm", "interiorLight", 0.9),
    ("tube", "tube", 1.5),
    ("stallBulb", "interiorLight", 2.6),
    ("lampHead", "lampCool", 3.0),
    ("vending", "vendingLight", 0.75),
    ("holoLens", "holo", 2.2),
    // Lit windows: white base modulated per-instance by the lamp colours and
    // per-frame by the windows level — upstream tracks a plain white basic
    // material named machi:glow:windows and rescales it every frame.
    ("windows", "white", 1.0),
];

/// A roof span: rain lands on it, no snow gathers below.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Roof {
    pub x0: f64,
    pub z0: f64,
    pub x1: f64,
    pub z1: f64,
    pub y: f64,
}

/// The roofs: at most four — several neighbouring blocks merge into one, at the height of
/// the lowest of them.
pub fn kowloon_roofs() -> Vec<Roof> {
    let block_of = |name: &str| BLOCKS.iter().find(|b| b.name == name).unwrap();
    let span = |names: &[&str]| {
        let blocks: Vec<_> = names.iter().map(|n| block_of(n)).collect();
        Roof {
            x0: blocks.iter().map(|b| b.x0).fold(f64::INFINITY, f64::min),
            z0: blocks.iter().map(|b| b.z0).fold(f64::INFINITY, f64::min),
            x1: blocks.iter().map(|b| b.x1).fold(f64::INFINITY, f64::min),
            z1: blocks.iter().map(|b| b.z1).fold(f64::NEG_INFINITY, f64::max),
            y: blocks.iter().map(|b| b.height).fold(f64::INFINITY, f64::min),
        }
    };
    let mut b0 = span(&["B0", "B0b"]);
    b0.x0 = -3.0;
    b0.x1 = -0.3;
    b0.z1 = -2.05;
    vec![span(&["L0", "L1", "L2"]), span(&["L3", "L4", "L5"]), b0, span(&["B1"])]
}

/// The night amount: daylight 0.65 and up is 0, 0.2 and below is 1.
pub fn smooth_night(daylight: f64) -> f64 {
    let t = ((0.65 - daylight) / 0.45).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// The drips: the ACs' own, plus a run along the stall tarp's front edge and along the bar
/// sign's lower lip.
pub fn kowloon_drips(seed: &str, ac_drips: &[Drip]) -> Vec<Drip> {
    let mut random = Rng::from_str(&format!("kowloon:{seed}"));
    // The scene RNG draws puddle offsets and wind first in the original constructor order;
    // the drip stream is independent here — still deterministic per song.
    let mut drips: Vec<Drip> = ac_drips.to_vec();
    let mut x = STALL.0;
    while x <= STALL.1 + 0.1 {
        drips.push(Drip {
            x: x + (random.next() - 0.5) * 0.1,
            z: STALL.3 + 0.62,
            from: 1.95,
            to: LEVEL_GROUND,
            period: 1.0 + random.next() * 1.4,
            phase: random.next(),
        });
        x += 0.45;
    }
    let mut x = BAR_SIGN.0 - BAR_SIGN.3 / 2.0;
    while x < BAR_SIGN.0 + BAR_SIGN.3 / 2.0 {
        drips.push(Drip {
            x: x + random.next() * 0.2,
            z: BAR_FRONT + 0.12,
            from: BAR_SIGN.1 - BAR_SIGN.4 / 2.0 - 0.08,
            to: LEVEL_GROUND,
            period: 1.3 + random.next() * 1.8,
            phase: random.next(),
        });
        x += 0.6;
    }
    drips
}

/// Where rain falling through light gets lit: the sign corner, in front of the bar door,
/// under the street lamp.
pub fn rain_glints(lamp_head: [f64; 3]) -> [([f64; 3], f64); 3] {
    [
        ([-2.0, 3.0, 1.0], 2.0),
        ([SCREEN.0, 1.9, BAR_FRONT + 1.0], 2.0),
        ([lamp_head[0] - 0.25, 2.6, lamp_head[2] + 0.1], 1.6),
    ]
}

/// The frame inputs the direction math needs.
pub struct SceneFrameInput<'a> {
    pub ambient_time: f64,
    pub chorus: f64,
    pub audio: f64,
    pub flicker: f64,
    pub daylight: f64,
    pub street_lamps: f64,
    pub artificial: f64,
    pub static_mode: bool,
    /// The raw song seed text — upstream interpolates it un-hashed into the flicker keys.
    pub seed: &'a str,
}

/// The per-frame light levels (see kowloon/lights.rs).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct FrameLevels {
    pub bar: f64,
    pub screen: f64,
    pub neon: f64,
    pub holo: f64,
    pub stall: f64,
    pub lamp: f64,
    pub pools: f64,
    /// The lit-window brightness multiplier.
    pub windows: f64,
    /// Fog glow strengths: the sign corner neon and the bar front warmth.
    pub glow_a_strength: f64,
    pub glow_b_strength: f64,
}

/// Resolve one frame's brightness choreography. The bad tube flickers, the lamp flickers
/// slower; the neon follows the night and the beat; the jukebox breathes with the audio;
/// pools thump with the drums on dry ground.
pub fn direct_frame(input: &SceneFrameInput<'_>, beat: &BeatFrame) -> FrameLevels {
    let daylight = input.daylight;
    let night = 1.0 - daylight;
    let lamp_flicker = if input.static_mode {
        1.0
    } else {
        resolve_flicker(input.ambient_time + 4.2, &format!("{}:lamp", input.seed), 0.45)
    };
    let lamp = input.street_lamps * (0.75 + 0.25 * lamp_flicker);
    // The neon follows the beat in smart-beat mode: the bar's light (and its ground pools)
    // and the lit windows rise and fall with the bar's warmth; the pink and cyan strips are
    // groups two and three; the neon light cast around and the fog glows follow the groups'
    // mean; on dry ground the pools thump with the drums (and the city ambient, scaled by
    // the pools, thumps with them).
    let neon = (0.25 + 0.75 * night) * (0.85 + 0.15 * input.flicker);
    let artificial = input.artificial * beat.warm;
    let windows = (0.28 + 0.6 * smooth_night(daylight)) * beat.warm;
    let glow = 1.0 - 0.85 * daylight;
    FrameLevels {
        bar: artificial * (1.0 + 0.1 * input.chorus),
        screen: (1.0 - 0.8 * daylight) * (1.0 + 0.2 * input.chorus),
        neon: neon * beat.neon,
        holo: 1.0 - 0.85 * daylight,
        stall: 0.3 + 0.7 * input.street_lamps,
        lamp,
        pools: (1.0 - 0.85 * daylight) * (1.0 + beat.thump),
        windows,
        glow_a_strength: 0.42 * neon * beat.neon * glow,
        glow_b_strength: 0.36 * artificial * glow,
    }
}

/// Per-glow-role levels for one frame. Returns (role, level) pairs — the GPU sync multiplies
/// key color × spec level × this modulation.
pub fn glow_levels(input: &SceneFrameInput, beat: &BeatFrame) -> Vec<(&'static str, f64)> {
    let daylight = input.daylight;
    let night = 1.0 - daylight;
    let tube_flicker = if input.static_mode {
        1.0
    } else {
        resolve_flicker(input.ambient_time + 0.6, &format!("{}:tube", input.seed), 2.2)
    };
    let artificial = input.artificial * beat.warm;
    let neon = (0.25 + 0.75 * night) * (0.85 + 0.15 * input.flicker);
    vec![
        ("barBacklight", artificial * (1.0 + 0.15 * input.chorus)),
        ("barStrip", artificial),
        ("barWindow", artificial),
        ("pendant", artificial),
        ("jukebox", artificial * (0.65 + 0.6 * input.audio)),
        ("shopGlow", artificial),
        ("cafe", artificial),
        ("stripPink", neon * neon_group(beat, 1)),
        ("stripCyan", neon * neon_group(beat, 2)),
        ("pharmacy", artificial),
        ("shopWarm", artificial),
        ("tube", artificial * tube_flicker * tube_flicker),
        ("stallBulb", 0.4 + 0.6 * input.street_lamps),
        ("lampHead", 0.15 + 0.85 * input.street_lamps),
        ("vending", artificial),
        ("holoLens", 0.4 + 0.6 * night),
        ("windows", (0.28 + 0.6 * smooth_night(input.daylight)) * beat.warm),
    ]
}

/// The two fog glows: positions and sizes — the sign corner (neon pink) and the bar front
/// (warm). y is the glow's ground plane.
pub const FOG_GLOW_A: [f64; 4] = [-2.0, 0.0, 1.0, 3.4];

pub fn fog_glow_b() -> [f64; 4] {
    [SCREEN.0, 0.0, BAR_FRONT + 0.8, 3.0]
}

/// The focus point: the lyric screen's centre.
pub fn focus_point() -> [f64; 3] {
    [SCREEN.0, SCREEN.1, SCREEN.2]
}

#[cfg(test)]
mod tests {
    use super::*;

    fn input() -> SceneFrameInput<'static> {
        SceneFrameInput {
            ambient_time: 12.0,
            chorus: 0.0,
            audio: 0.5,
            flicker: 1.0,
            daylight: 0.0,
            street_lamps: 1.0,
            artificial: 1.0,
            static_mode: false,
            seed: "42",
        }
    }

    #[test]
    fn merged_roofs_span_the_intersection_in_x() {
        let roofs = kowloon_roofs();
        assert_eq!(roofs.len(), 4, "at most four roof spans");
        let left_front = &roofs[0];
        // L0/L1/L2 share x0 = -6 but step back in x1; the merged roof reaches only as far as
        // the narrowest of them, while z covers the whole run.
        assert!((left_front.x0 - -6.0).abs() < 1e-9);
        assert!((left_front.x1 - -3.6).abs() < 1e-9, "the narrowest block's edge: {}", left_front.x1);
        assert!((left_front.z1 - 1.3).abs() < 1e-9, "the full z run");
        assert!(left_front.y <= 6.6, "at the lowest roof");
    }

    #[test]
    fn smooth_night_curve() {
        assert_eq!(smooth_night(0.65), 0.0);
        assert_eq!(smooth_night(0.2), 1.0);
        assert_eq!(smooth_night(1.0), 0.0, "full day: no night");
        let mid = smooth_night(0.425);
        assert!(mid > 0.4 && mid < 0.6, "smoothstep midpoint");
    }

    #[test]
    fn drips_cover_tarp_and_sign() {
        let drips = kowloon_drips("夜の歌", &[]);
        let tarp = drips.iter().filter(|d| (d.from - 1.95).abs() < 0.01).count();
        let sign = drips.iter().filter(|d| (d.from - (BAR_SIGN.1 - BAR_SIGN.4 / 2.0 - 0.08)).abs() < 0.01).count();
        assert!(tarp >= 3, "the tarp edge drips: {tarp}");
        assert!(sign >= 5, "the sign lip drips: {sign}");
    }

    #[test]
    fn daylight_washes_out_pools_and_hologram() {
        let beat = BeatFrame::normal();
        let night_frame = direct_frame(&input(), &beat);
        let mut day_input = input();
        day_input.daylight = 1.0;
        let day_frame = direct_frame(&day_input, &beat);
        assert!(
            day_frame.pools < night_frame.pools * 0.2,
            "pools wash out: {} vs {}",
            day_frame.pools,
            night_frame.pools
        );
        assert!(day_frame.holo < night_frame.holo * 0.2, "the hologram too");
        assert!(day_frame.windows < night_frame.windows, "lit windows dim in daylight");
    }

    #[test]
    fn jukebox_breathes_with_audio() {
        let mut quiet = input();
        quiet.audio = 0.0;
        let mut loud = input();
        loud.audio = 1.0;
        let levels = |i: &SceneFrameInput| {
            glow_levels(i, &BeatFrame::normal()).into_iter().find(|(role, _)| *role == "jukebox").unwrap().1
        };
        assert!(levels(&loud) > levels(&quiet), "the arch light follows the music");
    }

    #[test]
    fn tube_flicker_is_squared() {
        // A flickering moment: the tube dips harder than the flicker itself.
        let mut dipping = input();
        dipping.ambient_time = {
            // Find a time inside a flicker window for rate 2.2.
            let mut t = 0.0;
            for candidate in 0..200 {
                let probe = candidate as f64 * 0.05;
                if resolve_flicker(probe + 0.6, "42:tube", 2.2) < 0.9 {
                    t = probe;
                    break;
                }
            }
            t
        };
        let flicker = resolve_flicker(dipping.ambient_time + 0.6, "42:tube", 2.2);
        if flicker < 0.95 {
            let tube =
                glow_levels(&dipping, &BeatFrame::normal()).into_iter().find(|(role, _)| *role == "tube").unwrap().1;
            assert!(tube < flicker * flicker + 0.01, "squared: {tube} vs {flicker}");
        }
    }

    #[test]
    fn theme_art_follows_brand() {
        let [back, light, holo] = theme_art("#ff0000", "#ffeecc", "#00ffee");
        assert_eq!(back.0, "barBack");
        assert_ne!(back.1, light.1, "distinct roles");
        assert!(holo.1.starts_with('#'));
    }
}
