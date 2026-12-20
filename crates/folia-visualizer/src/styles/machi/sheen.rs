// Port of the data half of machi/engine/sheen.ts — the gloss table. Toon materials are
// diffuse-only in the original; the sheen injection adds a specular lobe per light whose
// strength follows the material's gloss and the wetness: car paint, glass and metal shine,
// walls barely; in the rain the whole scene turns slippery and the ground catches bright
// patches under lamps and screens. The shader injection itself is GPU-milestone work; the
// table and the key classification port here.

/// Gloss as (dry, soaked).
pub type Gloss = (f64, f64);

/// Walls, wood, cloth: a little only when wet.
pub const GLOSS_MATTE: Gloss = (0.0, 0.16);
/// Car paint, vending machines, the jukebox's baked enamel.
pub const GLOSS_PAINT: Gloss = (0.3, 0.65);
pub const GLOSS_GLASS: Gloss = (0.45, 0.8);
pub const GLOSS_CHROME: Gloss = (0.5, 0.85);
pub const GLOSS_METAL: Gloss = (0.16, 0.42);
/// Asphalt, road paint, roofing: nearly nothing dry, the brightest when soaked.
pub const GLOSS_GROUND: Gloss = (0.03, 0.85);

fn starts_with_any(key: &str, prefixes: &[&str]) -> bool {
    prefixes.iter().any(|p| key.starts_with(p))
}

/// Guess a material's gloss from its palette color key.
pub fn gloss_for(key: &str) -> Gloss {
    if starts_with_any(
        key,
        &[
            "car",
            "taxiBody",
            "truckCab",
            "truckBox",
            "vendingBody",
            "pumpBody",
            "fridgeBody",
            "jukebox",
            "bike",
            "scooter",
            "stool",
        ],
    ) {
        return GLOSS_PAINT;
    }
    if key.contains("glass") || key.contains("Glass") || key.contains("windowDark") {
        return GLOSS_GLASS;
    }
    if starts_with_any(key, &["chrome", "mirrorPole"]) {
        return GLOSS_CHROME;
    }
    if starts_with_any(
        key,
        &[
            "metal",
            "darkMetal",
            "pole",
            "motelPole",
            "antenna",
            "tank",
            "canopyColumn",
            "acUnit",
            "pipe",
            "wire",
            "signBox",
            "screenFrame",
            "cage",
            "drain",
        ],
    ) || key == "ac"
    {
        return GLOSS_METAL;
    }
    if starts_with_any(key, &["asphalt", "roadPaint", "curb", "roofTar", "canopyTop", "slab"]) || key == "roof" {
        return GLOSS_GROUND;
    }
    GLOSS_MATTE
}

/// The interpolated gloss at a wetness level.
pub fn gloss_at(gloss: Gloss, wet: f64) -> f64 {
    gloss.0 + (gloss.1 - gloss.0) * wet.clamp(0.0, 1.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ground_outshines_everything_when_wet() {
        for gloss in [GLOSS_PAINT, GLOSS_GLASS, GLOSS_CHROME, GLOSS_METAL, GLOSS_MATTE] {
            assert!(gloss_at(GLOSS_GROUND, 1.0) >= gloss_at(gloss, 1.0), "the soaked ground is the brightest");
        }
    }

    #[test]
    fn dry_ground_is_nearly_dead() {
        assert!(gloss_at(GLOSS_GROUND, 0.0) < 0.05);
    }

    #[test]
    fn key_classification() {
        assert_eq!(gloss_for("asphalt"), GLOSS_GROUND);
        assert_eq!(gloss_for("taxiBody"), GLOSS_PAINT);
        assert_eq!(gloss_for("windowDark"), GLOSS_GLASS);
        assert_eq!(gloss_for("chrome"), GLOSS_CHROME);
        assert_eq!(gloss_for("acUnit"), GLOSS_METAL);
        assert_eq!(gloss_for("wallA"), GLOSS_MATTE);
    }

    #[test]
    fn wetness_interpolates() {
        let half = gloss_at(GLOSS_PAINT, 0.5);
        assert!((half - 0.475).abs() < 1e-9);
    }
}
