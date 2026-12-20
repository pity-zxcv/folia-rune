// Original sonnet/sonnetExtendedShotMg.ts: the 52 extended themed backgrounds (variants
// 48-99), dispatched to the per-topic drawer tables — celestial, marine, music, craft, kinetic.
// All five topic drawers are ported: celestial 0-9, marine 10-19, music 20-27,
// craft 28-37, kinetic 38-51 — contiguous coverage of all 52 variants, fixture-
// verified zero-divergence (see the audit doc).

use super::mgart::Graphics;

pub const EXTENDED_GEO_VARIANT_START: u32 = 48;
pub const EXTENDED_GEO_VARIANT_COUNT: u32 = 52;

/// drawExtendedSonnetShotMg — false when the variant lies outside 48-99 or its topic drawer
/// has not been ported yet.
#[allow(clippy::too_many_arguments)]
pub fn draw_extended(
    g: &mut Graphics,
    variant: u32,
    radius: f32,
    width: f32,
    height: f32,
    seed: u32,
    primary: [f32; 3],
    secondary: [f32; 3],
) -> bool {
    let index = variant.wrapping_sub(EXTENDED_GEO_VARIANT_START);
    if index >= EXTENDED_GEO_VARIANT_COUNT {
        return false;
    }
    super::mgcelestial::draw_celestial(g, index, radius, width, height, seed, primary, secondary)
        || super::mgmarine::draw_marine(g, index, radius, width, height, seed, primary, secondary)
        || super::mgmusic::draw_music(g, index, radius, width, height, seed, primary, secondary)
        || super::mgcraft::draw_craft(g, index, radius, width, height, seed, primary, secondary)
        || super::mgkinetic::draw_kinetic(g, index, radius, width, height, seed, primary, secondary)
}
