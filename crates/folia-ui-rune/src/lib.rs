//! # folia-ui-rune — Stage 4 rune UI widgets
//!
//! Production-semantic ports of Folia's custom UI surfaces to rune, per
//! `RUNE-MIGRATION.md` Stage 4. First slices:
//!
//! - [`cover`]: the cover art pipeline and virtualized library grid —
//!   production `resolveGridViewCardBox` breakpoints and cover radii, rune
//!   `ImageCache` decoding, `virtual_grid` virtualization (5,000-cell case
//!   machine-verified in the spike).
//! - [`glass`]: frosted glass panels — production panel geometry (radius,
//!   hairline, alphas from `command_palette.rs`) with the backdrop blur the
//!   Electron original had and iced could not do, restored through rune's
//!   `El::backdrop_blur` at the spike-verified sigmas.

#![deny(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::dbg_macro,
    clippy::print_stdout,
    clippy::print_stderr
)]

pub mod ponder_geometry;
pub mod lyric_window_search;
pub mod login_done;
pub mod login_host;
pub mod login_view;
pub mod login_window;
pub mod popover_place;
mod ponder_catalog;
mod ponder_hold;
mod ponder_motion;
pub mod ponder_registry;
mod ponder_settings;
pub mod ponder_relative_rect;
pub mod bravais_explore_projection;
pub mod execute_shortcuts;
pub mod bravais;
pub mod bravais_camera;
pub mod wall_handoff;
pub mod bravais_entry;
pub mod bravais_wall_shape;
pub mod bravais_display_orchestrator;
pub mod bravais_seam_axis;
pub mod bravais_seam_filter;
pub mod bravais_seam_focus;
pub mod bravais_seam_surface;
pub mod bravais_directory_panel;
pub mod wall_reflow;
pub mod micro_motion;
pub mod bravais_view;
pub mod card;
pub mod collection;
pub mod grid_restore;
pub mod artist_grid;
pub mod artist_surface;
pub mod artist_detail;
pub mod grid3d_slider;
pub mod queue_drag_geometry;
pub mod wall_tools;
pub mod cover;
pub mod glass;
pub mod hexwall;
pub mod infopanel;
pub mod oklab;
pub mod thememath;
pub mod covercolors;
pub mod theme;
pub mod tokens_upstream;
pub mod theme_park_draft;
pub mod themenames;
pub mod slots;
pub mod titlenav;
pub mod cinema;
pub mod cinema_acoustics;
pub mod cinema_mesh;
pub mod cinema_scene;
pub mod cinema_post;
pub mod cinema_reel;
pub mod cinema_render;
pub mod cinema_shaders;
pub mod scene_camera;
pub mod cinema_primitives;
pub mod capsule;
pub mod chromehide;
pub mod lookdrag;
pub mod playback_keys;
pub mod player_panel;
pub mod unfold_motion;
pub mod ponder_present;
pub mod app_presentation;
pub mod local_song_edit;
pub mod dialogs;
pub mod lyric_match_window;
pub mod playing_locator;
pub mod search_surface;
pub mod scratchpad_layout;
pub mod scratchpad_look;
pub mod scratchpad_paper;
pub mod scrollbar;
pub mod scratchpad_comments;
pub mod scratchpad_queue;
pub mod playerbar;
pub mod query;
pub mod sidelist;
pub mod sortlist;
pub mod cover_url;
pub mod overlay_layout;
pub mod morph;
pub mod morph_flight;
pub mod morph_handover;
pub mod suite_registry;
pub mod morph_motion;
pub mod morph_wall;
pub mod lattice;
pub mod lattice_lyrics;
pub mod lattice_wall;
pub mod lattice_wall_data;
mod explore_motion;
pub mod explore_wall_model;
pub mod own_explore_sections;
pub mod remote_lyric_line;
pub mod remote_lyric_text;
pub mod explore_layout;
pub mod radio_wall;
pub mod wall_fixed;
pub mod wall_start_tile;
pub mod wall_motion;
pub mod wall;

pub use remote_lyric_text::{build_remote_lyric_segments, resolve_remote_lyric_block_height, resolve_remote_lyric_fit, resolve_remote_lyric_rows, resolve_remote_lyric_texts, resolve_remote_upcoming_fit, resolve_remote_upcoming_height, REMOTE_LYRIC_BLOCK_MAX_HEIGHT, REMOTE_LYRIC_IDLE_MAX_HEIGHT};
pub use remote_lyric_line::{latest_active_line_index, resolve_remote_lyric_line, resolve_stopped_track_handoff_progress, resolve_transition_clock};
pub use own_explore_sections::{listened_songs_of_lists, own_explore_sections, OWN_SECTION_IDS};
pub use explore_wall_model::{build_explore_tiles, explore_face_of, explore_kind_label_key, further_reads_asked, further_reads_of, handed_entries_projection, has_explore_wall_entries, mark_playing_tile, page_entry_count_of, sections_of_tiles, summary_of_section, with_one_more_read, ENOUGH_ENTRIES, MAX_FURTHER_READS};
pub use explore_motion::{explore_band, explore_caption, explore_from_afar, explore_large, explore_line, explore_picture, explore_rule, explore_section, explore_section_base, explore_section_leave, explore_settle, explore_soft, explore_tile, explore_tilt_values, explore_title};
pub use card::{CardColors, CardGeometry, CardTrack, HexCardFalloff, card, fallback_color, fly_in, format_card_duration, grid_position, hex_transform, hex_transform_with_falloff};
pub use cover::{CoverGridSpec, CoverLibrary, GridViewLayout, cover_cell, cover_grid, grid_view_layout};
pub use wall::{Assignment, Dim, Rect, assign, cover_identity, dots_pixels, duotone, find_spots, mosaic_square, shard_placement};
pub use glass::{GlassSpec, panel, scrim};

pub use ponder_motion::{ponder_layer_motion, ponder_layer_tokens, ponder_motion_tokens, ponder_ms, ponder_swap_motion, ponder_transition, PONDER_BASE_MS, PONDER_EASE_ARRIVE, PONDER_EASE_TRAVEL, PONDER_ENTER_MS, PONDER_MOVE_MS, PONDER_QUICK_MS, PONDER_RISE_PX};

pub mod settings_kit_options;
pub mod settings_page_options;
mod settings_pure;

pub use settings_pure::{build_settings_nav_groups, find_settings_nav_item, flatten_settings_nav_items, kit_motion_tokens, kit_transition, settings_nav_group_specs, KIT_CONFIRM, KIT_EASE_IN_OUT, KIT_EASE_OUT, KIT_EASE_STANDARD, KIT_FAST, KIT_FLASH, KIT_MOVE, KIT_SHOW, KIT_TOOLTIP_DELAY, KIT_UNFOLD};

pub use ponder_registry::{choose_ponder_hover_target, PonderTargetRegistry, PONDER_TARGET_CATEGORIES};

pub use ponder_hold::{PonderHoldModel, PONDER_HOLD_DURATION_MS};

pub use lyric_window_search::build_lyric_style_window_entries;

pub use settings_kit_options::{is_drawn_here, settings_option};

pub use ponder_settings::{settings_panel, settings_region};

pub use ponder_catalog::{ponder_target_catalog, ponder_target_definition, ponder_target_definitions};

pub use bravais_explore_projection::{bravais_format_duration, project_explore_headings, project_explore_items};

pub use login_host::{LoginHostAsyncToken,LoginHostModel,login_host_row_lead,login_phase_under_way,login_row_status};

pub use login_window::{LoginWindowModel,login_platform_row_choosable,login_platform_row_key,login_platform_row_wheel};
