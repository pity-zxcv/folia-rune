//! Pure rules of upstream `library/suites/grid/home/Grid3DSlider.tsx`.
//!
//! These are the DOM-free parts of the home collection slider: wheel-unit
//! normalization, focus-window geometry, distant-focus leap planning, item
//! signatures and the card text projection. Function names are snake_case but
//! the arithmetic and branch order are upstream-verbatim; behavior is pinned
//! by `tests/grid3dSliderFixture.json`, captured through upstream vitest.

pub const DISCRETE_WHEEL_PIXEL_THRESHOLD: f64 = 40.0;
pub const DISCRETE_WHEEL_DISTANCE_MULTIPLIER: f64 = 3.0;
pub const GRID3D_CARD_GAP: f32 = 48.0;
pub const GRID3D_WINDOW_RADIUS: usize = 18;
pub const GRID3D_LEAP_CARDS: usize = 4;
pub const PROGRAMMATIC_SCROLL_SETTLE_PX: f64 = 3.0;
pub const PROGRAMMATIC_SCROLL_TIMEOUT_MS: u64 = 600;
pub const PROGRAMMATIC_SCROLL_IDLE_TIMEOUT_MS: u64 = 250;
pub const WHEEL_SMOOTHING_SETTLE_DISTANCE: f64 = 0.5;
pub const WHEEL_SMOOTHING_MIN_PROGRESS: f64 = 0.01;
pub const WHEEL_SMOOTHING_MAX_DURATION_MS: u64 = 800;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Grid3DWheelInput {
    pub delta: f64,
    pub is_discrete_mouse_wheel: bool,
}

/// Normalizes browser wheel units while keeping high-frequency trackpad input
/// on the direct-scroll path. `delta_mode` uses the DOM values: 0 pixel,
/// 1 line, 2 page.
pub fn resolve_grid3d_wheel_input(
    delta_x: f64,
    delta_y: f64,
    delta_mode: u32,
    page_size: f64,
) -> Grid3DWheelInput {
    let raw_delta = if delta_x.abs() > delta_y.abs() { delta_x } else { delta_y };
    let unit_scale = match delta_mode {
        1 => 32.0,
        2 => page_size.max(1.0),
        _ => 1.0,
    };
    Grid3DWheelInput {
        delta: raw_delta * unit_scale,
        is_discrete_mouse_wheel: delta_mode != 0 || raw_delta.abs() >= DISCRETE_WHEEL_PIXEL_THRESHOLD,
    }
}

/// Upstream `formatGridMapFolderTitle`: keep two or fewer path segments,
/// otherwise abbreviate the middle as `first/…/last`.
pub fn format_grid_map_folder_title(path: &str) -> String {
    let segments: Vec<&str> = path
        .trim()
        .split(|ch| ch == '/' || ch == '\\')
        .filter(|segment| !segment.is_empty())
        .collect();
    if segments.len() <= 2 {
        segments.join("/")
    } else {
        format!("{}/…/{}", segments[0], segments[segments.len() - 1])
    }
}

fn compact_description(description: Option<&str>, max_length: usize) -> String {
    let Some(description) = description else { return String::new() };
    let mut normalized = String::new();
    let mut in_whitespace = false;
    for ch in description.chars() {
        if ch.is_whitespace() {
            in_whitespace = true;
        } else {
            if in_whitespace && !normalized.is_empty() {
                normalized.push(' ');
            }
            normalized.push(ch);
            in_whitespace = false;
        }
    }
    let normalized = normalized.trim();
    // JavaScript counts UTF-16 code units. Rust cannot hold the lone surrogate
    // produced when an astral character straddles the boundary, so truncation
    // keeps the last whole scalar; BMP text (the library metadata case) is exact.
    let mut units = 0usize;
    let mut end = normalized.len();
    for (byte_index, ch) in normalized.char_indices() {
        let width = ch.len_utf16();
        if units + width > max_length {
            end = byte_index;
            break;
        }
        units += width;
    }
    if end < normalized.len() {
        format!("{}...", &normalized[..end])
    } else {
        normalized.to_string()
    }
}

/// The text item fields upstream's text projection reads.
#[derive(Debug, Clone, Copy, Default)]
pub struct Grid3DSliderTextItem<'a> {
    pub kind: &'a str,
    pub name: Option<&'a str>,
    pub description: Option<&'a str>,
    pub summary: Option<&'a str>,
    pub is_virtual: bool,
}

/// Display name: local folder paths abbreviate their middle segments; all
/// other cards use the collection name unchanged.
pub fn grid3d_slider_display_name(item: &Grid3DSliderTextItem<'_>) -> String {
    let name = item.name.unwrap_or("");
    if item.kind == "folder" && !name.is_empty() {
        format_grid_map_folder_title(name)
    } else {
        name.to_string()
    }
}

/// Secondary line: folders show the full path (including the virtual
/// all-songs card's own name), playlists prefer summary over description,
/// every other kind prefers description over summary.
pub fn grid3d_slider_secondary_text(item: &Grid3DSliderTextItem<'_>) -> String {
    let name = item.name.unwrap_or("");
    if item.kind == "folder" && !name.is_empty() {
        return name.to_string();
    }
    if item.kind == "playlist" {
        let summary = compact_description(item.summary, 72);
        if !summary.is_empty() {
            return summary;
        }
        return compact_description(item.description, 72);
    }
    let description = compact_description(item.description, 72);
    if !description.is_empty() {
        description
    } else {
        compact_description(item.summary, 72)
    }
}

/// The third text line is suppressed when it duplicates the secondary line.
pub fn grid3d_slider_summary_text(item: &Grid3DSliderTextItem<'_>) -> String {
    let summary = compact_description(item.summary, 72);
    if !summary.is_empty() && summary != grid3d_slider_secondary_text(item) {
        summary
    } else {
        String::new()
    }
}

fn format_js_number(value: f64) -> String {
    if value.is_finite() && value.fract() == 0.0 && value.abs() <= 9_007_199_254_740_992.0 {
        format!("{value:.0}")
    } else {
        value.to_string()
    }
}

/// Serializes item IDs through JSON exactly like upstream; commas inside IDs
/// therefore cannot collide with item boundaries.
pub fn grid3d_items_signature(ids: &[String]) -> String {
    serde_json::to_string(ids).unwrap_or_else(|_| "[]".to_string())
}

/// Layout identity key for cached card centers.
pub fn grid3d_card_geometry_key(
    card_count: usize,
    viewport_width: f64,
    first_card_width: f64,
    first_card_offset_left: f64,
) -> String {
    format!(
        "{}:{}:{}:{}",
        card_count,
        format_js_number(viewport_width),
        format_js_number(first_card_width),
        format_js_number(first_card_offset_left)
    )
}

pub fn clamp_focused_index(index: f64, item_count: usize) -> usize {
    if item_count == 0 || !index.is_finite() {
        return 0;
    }
    index.trunc().clamp(0.0, (item_count - 1) as f64) as usize
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Grid3DWindowRange {
    pub start: usize,
    pub end: usize,
}

pub fn grid3d_window_range(focused_index: f64, item_count: usize, radius: usize) -> Grid3DWindowRange {
    let safe_index = clamp_focused_index(focused_index, item_count);
    Grid3DWindowRange {
        start: safe_index.saturating_sub(radius),
        end: (safe_index + radius + 1).min(item_count),
    }
}

pub fn grid3d_default_window_range(focused_index: f64, item_count: usize) -> Grid3DWindowRange {
    grid3d_window_range(focused_index, item_count, GRID3D_WINDOW_RADIUS)
}

/// Width of the scrollable content: both edge paddings, every cover, and the
/// gaps between cards. This is the DOM `scrollWidth` the upstream math reads.
pub fn grid3d_scroll_width(item_count: usize, container_width: f32, cover_size: f32, card_gap: f32) -> f32 {
    if item_count == 0 {
        return container_width.max(0.0);
    }
    let edge_padding = ((container_width - cover_size) / 2.0).max(0.0);
    edge_padding * 2.0 + item_count as f32 * cover_size + item_count.saturating_sub(1) as f32 * card_gap
}

/// The card index nearest the viewport center for a scroll position.
pub fn grid3d_closest_index(
    scroll_left: f32,
    viewport_width: f32,
    edge_padding: f32,
    cover_size: f32,
    card_pitch: f32,
    item_count: usize,
) -> usize {
    let container_center = scroll_left + viewport_width / 2.0;
    clamp_focused_index(
        ((container_center - edge_padding - cover_size / 2.0) / card_pitch).round() as f64,
        item_count,
    )
}

/// Clamped target `scrollLeft` that centers the card at `index`.
pub fn grid3d_target_scroll_left(
    index: usize,
    container_width: f64,
    scroll_width: f64,
    card_pitch: f64,
    cover_size: f64,
    edge_padding: f64,
) -> f64 {
    let max_scroll_left = (scroll_width - container_width).max(0.0);
    let raw_target = edge_padding + index as f64 * card_pitch + cover_size / 2.0 - container_width / 2.0;
    raw_target.clamp(0.0, max_scroll_left)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Grid3DTransitionMode {
    None,
    Direct,
    Leap,
}

pub fn resolve_grid3d_transition_mode(
    is_list_changed: bool,
    prev_index: usize,
    next_index: usize,
    reduce_micro_motion: bool,
) -> Grid3DTransitionMode {
    if reduce_micro_motion || is_list_changed || prev_index == next_index {
        return Grid3DTransitionMode::None;
    }
    if next_index.abs_diff(prev_index) <= GRID3D_WINDOW_RADIUS {
        Grid3DTransitionMode::Direct
    } else {
        Grid3DTransitionMode::Leap
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Grid3DLeapPlan {
    pub direction: i32,
    pub staging_index: usize,
}

pub fn resolve_grid3d_leap_plan(
    prev_index: usize,
    next_index: usize,
    item_count: usize,
    leap_cards: usize,
) -> Grid3DLeapPlan {
    let direction = match next_index.cmp(&prev_index) {
        std::cmp::Ordering::Greater => 1,
        std::cmp::Ordering::Less => -1,
        std::cmp::Ordering::Equal => 0,
    };
    let staged = next_index as f64 - direction as f64 * leap_cards as f64;
    Grid3DLeapPlan {
        direction,
        staging_index: clamp_focused_index(staged, item_count),
    }
}

/// Breakpoint geometry read from the upstream component body. This is the
/// layout input consumed by the scroll-centering functions above.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Grid3DLayoutMetrics {
    pub is_desktop_width: bool,
    pub is_narrow_layout: bool,
    pub is_short_layout: bool,
    pub use_compact_metrics: bool,
    pub is_large_desktop: bool,
    pub is_ultra_desktop: bool,
    pub cover_size: f32,
    pub edge_padding: f32,
    pub card_pitch: f32,
}

pub fn grid3d_layout_metrics(
    container_width: f32,
    container_height: f32,
    has_floating_player: bool,
    card_gap: f32,
) -> Grid3DLayoutMetrics {
    let is_desktop_width = container_width >= 768.0;
    let is_narrow_layout = container_width > 0.0 && container_width < 768.0;
    let short_threshold = if has_floating_player { 420.0 } else { 380.0 };
    let is_short_layout = container_height > 0.0 && container_height < short_threshold;
    let use_compact_metrics = is_narrow_layout || is_short_layout;
    let is_large_desktop = !use_compact_metrics
        && is_desktop_width
        && container_width >= 1440.0
        && container_height >= if has_floating_player { 660.0 } else { 600.0 };
    let is_ultra_desktop = !use_compact_metrics
        && is_desktop_width
        && container_width >= 2000.0
        && container_height >= if has_floating_player { 780.0 } else { 720.0 };
    let cover_size = if use_compact_metrics {
        if is_desktop_width { 208.0 } else { 192.0 }
    } else if is_desktop_width {
        if is_ultra_desktop {
            360.0
        } else if is_large_desktop {
            312.0
        } else {
            218.0
        }
    } else {
        224.0
    };
    let edge_padding = ((container_width - cover_size) / 2.0).max(0.0);
    Grid3DLayoutMetrics {
        is_desktop_width,
        is_narrow_layout,
        is_short_layout,
        use_compact_metrics,
        is_large_desktop,
        is_ultra_desktop,
        cover_size,
        edge_padding,
        card_pitch: cover_size + card_gap,
    }
}

/// The transform upstream writes for one card relative to the viewport center.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Grid3DCardFrame {
    pub scale: f32,
    pub opacity: f32,
    pub y: f32,
    pub z: i32,
    pub closest_index: usize,
}

pub fn grid3d_card_frame(
    item_index: usize,
    scroll_left: f32,
    viewport_width: f32,
    edge_padding: f32,
    cover_size: f32,
    card_pitch: f32,
    item_count: usize,
    image_style: bool,
) -> Grid3DCardFrame {
    let container_center = scroll_left + viewport_width / 2.0;
    let closest_index = clamp_focused_index(
        ((container_center - edge_padding - cover_size / 2.0) / card_pitch).round() as f64,
        item_count,
    );
    let card_center = edge_padding + item_index as f32 * card_pitch + cover_size / 2.0;
    let pixel_dist = (card_center - container_center).abs();
    let t_value = (pixel_dist / 600.0).min(1.0);
    let peak_scale = if image_style { 1.25 } else { 1.2 };
    let min_scale = 0.5;
    Grid3DCardFrame {
        scale: peak_scale - (peak_scale - min_scale) * t_value,
        opacity: (1.0 - 0.85 * t_value).max(0.15),
        y: -6.0 * (1.0 - t_value),
        z: (10.0 - 9.0 * t_value).round().max(1.0) as i32,
        closest_index,
    }
}
