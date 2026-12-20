// Original pendoloParallax.ts: each clockwork part's height above the dial plane, as a share of
// the wheel radius; tilted or in hub view the layers lift apart, flat they coincide.

/// On the dial plane: the centre gradient, the cover, the outer tick ring.
const DIAL_FACE: f32 = 0.0;
const MAIN_SUN_TOP: f32 = 0.09;
const SECOND_TOP: f32 = 0.1;
const TRANS_TOP: f32 = 0.14;
/// The balance wheel (the tallest gear)'s top.
const BALANCE_TOP: f32 = 0.2;

const PART_HEIGHTS: &[(&str, f32)] = &[
    ("main-static", DIAL_FACE),
    // A shaft's rings and jewels sit at its topmost gear's height: at mixed heights a tilt slides
    // them off their gear's centre. Same-height they are not hidden either (the gear face pass
    // presses down a little).
    ("main-jewel", MAIN_SUN_TOP),
    ("main-ticks", 0.02),
    ("main-esc", 0.05),
    ("main-sun", MAIN_SUN_TOP),
    ("idler", 0.08),
    ("second-spin", SECOND_TOP),
    ("second-spoke", SECOND_TOP),
    ("second-jewel", SECOND_TOP),
    ("planet-", 0.11),
    ("trans-spin", TRANS_TOP),
    ("trans-jewel", TRANS_TOP),
    // The hairspring and the balance-wheel icon ride at the balance top too.
    ("balance-static", BALANCE_TOP),
    ("balance-gear", BALANCE_TOP),
    ("hairspring", BALANCE_TOP),
    // The focal pointer shares the lyrics' layer, slightly above the main wheel.
    ("axis", 0.1),
];

/// The lyric arc's layer: same height as the focal pointer. Only just above the main wheel —
/// higher it gets flung off the dial under tilt plus parallax strength and looks misplaced.
pub const LYRIC_LAYER_HEIGHT: f32 = 0.1;
/// The theme icon on the balance wheel: at its top, so it lands in the wheel's centre when tilted.
pub const BALANCE_ICON_HEIGHT: f32 = BALANCE_TOP;
/// The beat overlay (lit ticks, jewel flashes, sparks): hugging the ticks.
pub const BEAT_OVERLAY_HEIGHT: f32 = 0.02;

/// A gear's thickness as a share of the wheel radius: the base ring sits this far below the top.
pub const GEAR_THICKNESS: f32 = 0.025;

/// A part key plus this suffix is that gear's base ring (the teeth of its bottom face).
pub const PART_BASE_SUFFIX: &str = "#base";

/// One mesh part's height as a share of the wheel radius; unregistered parts stay on the dial plane.
pub fn part_height(part_key: &str) -> f32 {
    if let Some(base) = part_key.strip_suffix(PART_BASE_SUFFIX) {
        return (part_height(base) - GEAR_THICKNESS).max(0.0);
    }
    PART_HEIGHTS.iter().find(|(prefix, _)| part_key.starts_with(prefix)).map(|(_, height)| *height).unwrap_or(DIAL_FACE)
}
