// Shared host-independent GPU passes and text support used by the Rune application.

mod backdrop;
mod blur;
pub mod glyphs;
pub mod perf;
mod pipeline;
mod plate;
mod scene;
pub mod typeface;

/// Encoder-owned builds isolate lyric quality in the host surface; only the shader text is shared here.
pub mod quality {
    pub const ANTIALIAS_SHADER: &str = include_str!("../shaders/antialias.wgsl");
}

pub use backdrop::{
    GlassBench, Image as CoverImage, PublisherGuard, Quad as CoverQuad, Scene as BackdropScene,
    Shot, UnderlayOverlay, bench_glass, blur_source, copy_underlay, draw_source, external_paints, frame_copy_paints,
    image_key, paint_external, paint_over_underlay, preview_wall, read_blur, read_picture, release as release_backdrop,
    release_source, release_underlay, resident_bytes, underlay_held, was_wanted as blur_wanted,
};
#[cfg(feature = "dev")]
pub use backdrop::{foreground_held, underlay_binds};
pub use blur::{Pyramid, levels_for_radius, pyramid_bytes, source_size};
pub use plate::{css_saturate, glass_over, source_over, to_linear_channel, to_srgb_channel};
pub use scene::{capture as capture_canvas, capture_layers};

/// Headless backend entry points shared by the encoder-owned visualizer path.
pub mod backend {
    pub use folia_visualizer_core::device::{
        candidates, configure_power_preference, configured, device, device_with_options, power_preference,
        power_preference_overridden, surface_format,
    };
    pub use wgpu::PowerPreference;
}

pub mod windows_power;
#[cfg(windows)]
#[allow(unsafe_code)]
pub mod windows_thumbbar;

pub use pipeline::{Fullscreen, Slot};
pub use folia_visualizer_core::prepared::Prepared;
#[cfg(feature = "dev")]
pub use folia_visualizer_core::prepared::gpu_builds;
