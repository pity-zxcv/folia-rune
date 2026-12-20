// Home-page and scratchpad presentation preferences (`home.toml`).

use serde::{Deserialize, Serialize};

use crate::Domain;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum GridCardStyle {
    Image,
    #[default]
    Card,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ScratchpadHandleStyle {
    #[default]
    Strip,
    Line,
    Dot,
    Shapes,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct GridViewSettings {
    pub full_bleed_cover: bool,
    pub square_cards: bool,
    /// `grid_view_min_card_scale`; upstream clamps the control to 0.2–1.1.
    pub min_card_scale: f32,
    /// `grid_view_min_card_opacity`; upstream clamps the control to 0–1.
    pub min_card_opacity: f32,
}

impl Default for GridViewSettings {
    fn default() -> Self {
        Self { full_bleed_cover: false, square_cards: false, min_card_scale: 0.45, min_card_opacity: 0.4 }
    }
}

/// `clampGridViewMinCardScale` — non-finite input falls back to the
/// shipped default, finite input clamps to the upstream 0.2–1.1 control.
pub fn clamp_grid_view_min_card_scale(value: f32) -> f32 {
    if value.is_finite() { value.clamp(0.2, 1.1) } else { 0.45 }
}

/// `clampGridViewMinCardOpacity` — non-finite input falls back to the
/// shipped default, finite input clamps to the upstream 0–1 control.
pub fn clamp_grid_view_min_card_opacity(value: f32) -> f32 {
    if value.is_finite() { value.clamp(0.0, 1.0) } else { 0.4 }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ScratchpadSettings {
    pub show_handle: bool,
    pub handle_style: ScratchpadHandleStyle,
    /// 0 at the top of the window, 1 near the bottom (`scratchpad_handle_position`).
    pub handle_position: f32,
}

impl Default for ScratchpadSettings {
    fn default() -> Self {
        Self { show_handle: true, handle_style: ScratchpadHandleStyle::Strip, handle_position: 0.0 }
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum LibrarySuite {
    #[default]
    Bravais,
    Grid,
}

fn default_true() -> bool {
    true
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct HomeSettings {
    /// `library_suite`; Bravais is the complete suite in this port while grid remains available where implemented.
    pub library_suite: String,
    /// `folia_3d_grid_card_style`: cover-only image cards or the default Polaroid-style card.
    pub grid3d_card_style: GridCardStyle,
    /// `remember_home_card_position`.
    pub remember_home_card_position: bool,
    pub grid_view: GridViewSettings,
    pub scratchpad: ScratchpadSettings,
    /// `library_wall_home_finite` upstream, default false: the home wall stops
    /// infinitely repeating and ranks around the seam instead.
    #[serde(default)]
    pub library_wall_home_finite: bool,
    /// `library_wall_home_wide_seam`: the home wall's seam opens wider for a dramatic divide.
    #[serde(default)]
    pub library_wall_home_wide_seam: bool,
    /// `library_wall_stack_edges` upstream, default TRUE (stored 'false' opts out).
    #[serde(default = "default_true")]
    pub library_wall_stack_edges: bool,
    /// `library_wall_collection_tilt` upstream, default TRUE: the collection
    /// page's expanded info strip tilts the wall layer.
    #[serde(default = "default_true")]
    pub library_wall_collection_tilt: bool,
    /// `local_library_auto_scan` upstream, default true.
    #[serde(default = "default_true")]
    pub local_library_auto_scan: bool,
}

impl Default for HomeSettings {
    fn default() -> Self {
        Self {
            library_suite: "bravais".to_string(),
            grid3d_card_style: GridCardStyle::Card,
            remember_home_card_position: true,
            grid_view: GridViewSettings::default(),
            scratchpad: ScratchpadSettings::default(),
            library_wall_home_finite: false,
            library_wall_home_wide_seam: false,
            library_wall_stack_edges: true,
            library_wall_collection_tilt: true,
            local_library_auto_scan: true,
        }
    }
}

impl Domain for HomeSettings {
    const FILE: &'static str = "home.toml";
    const SCHEMA_VERSION: u32 = 1;
}

#[cfg(test)]
mod tests {
    use super::{clamp_grid_view_min_card_opacity, clamp_grid_view_min_card_scale};

    #[test]
    fn grid_view_falloff_clamps_match_upstream_bounds() {
        assert_eq!(clamp_grid_view_min_card_scale(0.0), 0.2);
        assert_eq!(clamp_grid_view_min_card_scale(1.2), 1.1);
        assert_eq!(clamp_grid_view_min_card_scale(f32::NAN), 0.45);
        assert_eq!(clamp_grid_view_min_card_scale(f32::INFINITY), 0.45);
        assert_eq!(clamp_grid_view_min_card_opacity(-0.5), 0.0);
        assert_eq!(clamp_grid_view_min_card_opacity(1.5), 1.0);
        assert_eq!(clamp_grid_view_min_card_opacity(f32::NAN), 0.4);
    }
}
