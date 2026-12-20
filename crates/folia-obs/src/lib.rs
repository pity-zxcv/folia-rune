//! OBS browser-source helpers.
//!
//! Upstream OBS integration is a local browser-source HTTP/SSE system, not obs-websocket. This
//! crate starts with the pure URL/query contract shared by copied links and overlay pages.

mod ai_theme;
mod appearance;
mod browser_source;
mod current_url;
mod custom_css;
mod custom_css_encoder;
mod overlay_assets;
mod params;
mod publisher;
mod server;
mod target;
mod url;
mod visual_settings;

pub use ai_theme::{OBS_AI_THEME_DEBOUNCE_MS, ObsAiThemeController, ObsAiThemeRequest};
pub use appearance::{ObsAppearanceOptions, build_obs_appearance_from_shortcode, resolve_obs_now_playing_card};
pub use browser_source::{
    OBS_SPECTRUM_BIN_LIMIT, ObsBrowserSourceConfigPublication, ObsBrowserSourceConfigPublicationTracker,
    build_legacy_obs_browser_source_background_config, build_obs_browser_source_clock,
    build_obs_browser_source_config_signature, downsample_obs_spectrum, encode_obs_data_url,
    is_obs_browser_source_blob_cover_url, resolve_main_window_visualizer_mode, resolve_obs_browser_source_clock_time,
    resolve_obs_browser_source_cover_url, resolve_obs_browser_source_image_asset,
    resolve_obs_browser_source_image_assets, resolve_published_obs_cover_url,
};
pub use current_url::{
    CurrentObsUrlInput, LastAppliedThemePointer, apply_animation_intensity_to_dual_theme, base_dual_theme,
    build_current_obs_url, select_effective_export_theme,
};
pub use custom_css::{
    BuildObsCustomCssResult, NamedImageAsset, OBS_CSS_BACKGROUND_MAX_SIZE, OBS_CSS_BACKGROUND_QUALITY,
    OBS_CSS_CAPPELLA_AVATAR_MAX_SIZE, OBS_CSS_CAPPELLA_EMOJI_MAX_SIZE, OBS_CSS_PORTRAIT_MAX_SIZE,
    OBS_CSS_RAW_CAPPELLA_ITEM_MAX_BYTES, OBS_CSS_RAW_PORTRAIT_MAX_BYTES, OBS_CSS_TOTAL_MAX_BYTES, ObsCssAssetEncoder,
    ObsCssCanvasMime, ObsCssSourceBlob, ObsCustomCssAssets, ObsCustomCssTuningSources, build_obs_custom_css,
    parse_obs_css_data_url, parse_obs_css_image_list,
};
pub use custom_css_encoder::ObsCssMemoryAssetEncoder;
pub use overlay_assets::{
    OBS_OVERLAY_ASSET_ARCHIVE, OBS_OVERLAY_ASSET_ARCHIVE_SHA256, OBS_OVERLAY_ASSET_COUNT, ObsOverlayAssetInstall,
    install_obs_overlay_assets, install_obs_overlay_assets_from_bytes,
};
pub use params::{ObsThemeMode, ObsWebParams, parse_obs_ai_params, parse_obs_web_params};
pub use publisher::{
    OBS_AUDIO_INTERVAL_MS, OBS_CLOCK_INTERVAL_MS, OBS_CLOCK_JUMP_MIN_INTERVAL_MS, OBS_CLOCK_JUMP_THRESHOLD_SEC,
    ObsBrowserSourceAudioBands, ObsBrowserSourceConfigParts, ObsBrowserSourcePublisher, build_obs_browser_source_audio,
    build_obs_browser_source_config, should_publish_obs_clock_jump,
};
pub use server::{ObsBrowserSourceStatus, ObsServerConfig, ObsServerHandle};
pub use target::{WebObsTarget, WebObsTargetInput, resolve_web_obs_target};
pub use url::{build_obs_source_url, extract_cfg_from_input, read_cfg_param};
pub use visual_settings::{
    ObsCopyHint, ObsCopyHintType, VisualSettingsStores, build_visual_settings_config, compute_has_uploaded_obs_asset,
    has_custom_obs_font, resolve_obs_copy_hint_key,
};

/// Browser-direct OBS source selected on the web stage.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WebObsSource {
    NowPlaying,
    PlayerCap,
}

impl WebObsSource {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::NowPlaying => "now-playing",
            Self::PlayerCap => "playercap",
        }
    }
}

/// `selectWebObsSource`: PlayerCap wins when both stage toggles are on.
pub fn select_web_obs_source(enable_now_playing_stage: bool, enable_player_cap_stage: bool) -> Option<WebObsSource> {
    if enable_player_cap_stage {
        Some(WebObsSource::PlayerCap)
    } else if enable_now_playing_stage {
        Some(WebObsSource::NowPlaying)
    } else {
        None
    }
}
