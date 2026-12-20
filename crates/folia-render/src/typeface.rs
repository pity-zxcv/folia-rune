// Host-independent interface typeface setup shared by the Rune application and visualizer text paths.

pub use folia_render_text::font::{Font, Weight};
pub use folia_render_text::typeface::{
    BODY, BODY_STACK, SYSTEM, VI_BODY, VI_SYSTEM, chromium_weight, font, for_vietnamese, install, with,
};

/// Install the core font database only (used by the Rune shell font thread).
pub fn install_core_only() {
    folia_render_text::typeface::install();
}
