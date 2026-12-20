// Geometry capture shared with the visualizer core rasterizer. The Rune compositor owns presentation;
// these functions only record geometry for background/blur producers that still consume it.

use folia_visualizer_core::raster;
use folia_visualizer_core::{self as vcore};

use crate::backdrop;

/// Records `geometries` as the whole picture.
pub fn capture(geometries: &[vcore::Geometry]) {
    capture_layers(&[geometries]);
}

/// Records `layers` from back to front. A later capture replaces the whole picture.
pub fn capture_layers(layers: &[&[vcore::Geometry]]) {
    raster::record_layers(layers, backdrop::was_wanted());
}
