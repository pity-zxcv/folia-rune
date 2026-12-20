//! Design tokens extracted from Electron upstream `chthollyphile/folia-major` (`main`).
//! Each value names its upstream file/line. Hex colors are upstream gamma sRGB;
//! conversion into rune's linear `Color` happens once here, and rune's default
//! `premul_srgb` paint path re-encodes them for browser-like gamma-space blending.

use rune::Color;

/// Upstream `#rrggbb` integer plus straight alpha as a rune linear color.
pub fn srgba(hex: u32, alpha: f32) -> Color {
    let ch = |shift: u32| rune::color::srgb_decode(((hex >> shift) & 0xff) as f32 / 255.0);
    Color { r: ch(16), g: ch(8), b: ch(0), a: alpha }
}

fn white(a: f32) -> Color { Color { r: 1.0, g: 1.0, b: 1.0, a } }
fn black(a: f32) -> Color { Color { r: 0.0, g: 0.0, b: 0.0, a } }

/// Application colors and scrollbars (`src/index.css`).
pub mod app {
    use super::{srgba, Color};
    /// `src/index.css:49` — body background `#09090b`.
    pub const BACKGROUND_HEX: u32 = 0x09090b;
    /// `src/index.css:50` — body text `#e4e4e7`.
    pub const TEXT_HEX: u32 = 0xe4e4e7;
    pub fn background() -> Color { srgba(BACKGROUND_HEX, 1.0) }
    pub fn text() -> Color { srgba(TEXT_HEX, 1.0) }

    /// `src/index.css:83-85` — scrollbar track/thumb/hover.
    pub const SCROLLBAR_TRACK_HEX: u32 = 0x18181b;
    pub const SCROLLBAR_THUMB_HEX: u32 = 0x3f3f46;
    pub const SCROLLBAR_THUMB_HOVER_HEX: u32 = 0x52525b;
    /// `src/index.css:90` — width 8px; `src/index.css:100` — radius 4px.
    pub const SCROLLBAR_WIDTH: f32 = 8.0;
    pub const SCROLLBAR_RADIUS: f32 = 4.0;
    pub fn scrollbar_track() -> Color { srgba(SCROLLBAR_TRACK_HEX, 1.0) }
    pub fn scrollbar_thumb() -> Color { srgba(SCROLLBAR_THUMB_HEX, 1.0) }
    pub fn scrollbar_thumb_hover() -> Color { srgba(SCROLLBAR_THUMB_HOVER_HEX, 1.0) }

    /// `src/index.css:136,145` — overlay width 6px, radius 999px.
    pub const OVERLAY_SCROLLBAR_WIDTH: f32 = 6.0;
    pub const OVERLAY_SCROLLBAR_RADIUS: f32 = 999.0;
    /// `src/index.css:144,151` — overlay thumb white 0.18, hover 0.3.
    pub const OVERLAY_SCROLLBAR_THUMB_ALPHA: f32 = 0.18;
    pub const OVERLAY_SCROLLBAR_HOVER_ALPHA: f32 = 0.3;
}

/// Command-palette glass (`src/index.css`).
pub mod command_palette {
    /// `src/index.css:174` — bg color at 85%; `:175` — text-primary border at 12%.
    pub const GLASS_BG_ALPHA: f32 = 0.85;
    pub const GLASS_BORDER_ALPHA: f32 = 0.12;
    pub const RADIUS: f32 = 24.0;
    pub const BLUR: f32 = 24.0;
}

/// Floating player capsule glass (`FloatingPlayerControls.tsx`, `capsuleGlass.ts`).
pub mod capsule {
    use super::{black, srgba, white, Color};
    /// `FloatingPlayerControls.tsx:826` — `backdrop-blur-xl` = blur(24px).
    pub const BLUR: f32 = 24.0;
    /// `FloatingPlayerControls.tsx:222-223` — dark black 40%/20%, daylight white 60%/40%.
    pub const EXPANDED_DARK_ALPHA: f32 = 0.40;
    pub const COLLAPSED_DARK_ALPHA: f32 = 0.20;
    pub const EXPANDED_DAYLIGHT_ALPHA: f32 = 0.60;
    pub const COLLAPSED_DAYLIGHT_ALPHA: f32 = 0.40;
    /// `FloatingPlayerControls.tsx:222-223` — border white 20% daylight, white 5% dark.
    pub const EDGE_DAYLIGHT_ALPHA: f32 = 0.20;
    pub const EDGE_DARK_ALPHA: f32 = 0.05;
    /// `FloatingPlayerControls.tsx:224` — progress track white 10% dark, black 5% daylight.
    pub const TRACK_DARK_ALPHA: f32 = 0.10;
    pub const TRACK_DAYLIGHT_ALPHA: f32 = 0.05;
    /// `capsuleGlass.ts:17` — popover shadow `0 25px 50px -12px` black 25%.
    pub const POPOVER_SHADOW_Y: f32 = 25.0;
    pub const POPOVER_SHADOW_BLUR: f32 = 50.0;
    pub const POPOVER_SHADOW_SPREAD: f32 = -12.0;
    pub const POPOVER_SHADOW_ALPHA: f32 = 0.25;

    pub fn glass(expanded: bool, daylight: bool) -> Color {
        let a = match (expanded, daylight) {
            (true, true) => EXPANDED_DAYLIGHT_ALPHA,
            (false, true) => COLLAPSED_DAYLIGHT_ALPHA,
            (true, false) => EXPANDED_DARK_ALPHA,
            (false, false) => COLLAPSED_DARK_ALPHA,
        };
        if daylight { white(a) } else { black(a) }
    }
    pub fn edge(daylight: bool) -> Color {
        white(if daylight { EDGE_DAYLIGHT_ALPHA } else { EDGE_DARK_ALPHA })
    }
    pub fn track(daylight: bool) -> Color {
        if daylight { black(TRACK_DAYLIGHT_ALPHA) } else { white(TRACK_DARK_ALPHA) }
    }
}

/// Playing-page panel tokens (`panelTab/shell/panelTheme.ts`).
pub mod player_panel {
    use super::{black, srgba, white, Color};
    /// `panelTheme.ts:17` — edge black 6% daylight / white 9% dark.
    pub const EDGE_DAYLIGHT_ALPHA: f32 = 0.06;
    pub const EDGE_DARK_ALPHA: f32 = 0.09;
    /// `panelTheme.ts:29` — glass rgb(244,244,245)/rgb(28,28,31), both alpha 0.8.
    pub const GLASS_DAYLIGHT_HEX: u32 = 0xf4f4f5;
    pub const GLASS_DARK_HEX: u32 = 0x1c1c1f;
    pub const GLASS_ALPHA: f32 = 0.8;
    /// `panelTheme.ts:28` — dark raised white 18%.
    pub const RAISE_DARK_ALPHA: f32 = 0.18;
    /// `panelTheme.ts:30-32` — shadow `0 30px 80px`, black 24%/55%.
    pub const SHADOW_Y: f32 = 30.0;
    pub const SHADOW_BLUR: f32 = 80.0;
    pub const SHADOW_DAYLIGHT_ALPHA: f32 = 0.24;
    pub const SHADOW_DARK_ALPHA: f32 = 0.55;
    /// `panelTheme.ts:33` — liked heart `#e0354f`/`#f2607a`.
    pub const LIKE_DAYLIGHT_HEX: u32 = 0xe0354f;
    pub const LIKE_DARK_HEX: u32 = 0xf2607a;

    pub fn edge(daylight: bool) -> Color {
        if daylight { black(EDGE_DAYLIGHT_ALPHA) } else { white(EDGE_DARK_ALPHA) }
    }
    pub fn glass(daylight: bool) -> Color {
        srgba(if daylight { GLASS_DAYLIGHT_HEX } else { GLASS_DARK_HEX }, GLASS_ALPHA)
    }
    pub fn raise_dark() -> Color { white(RAISE_DARK_ALPHA) }
    pub fn like(daylight: bool) -> Color {
        srgba(if daylight { LIKE_DAYLIGHT_HEX } else { LIKE_DARK_HEX }, 1.0)
    }
}

/// Settings-window kit tokens (`modal/settings/kit/kitTheme.ts`, `kit/Group.tsx`, `kit/Row.tsx`).
pub mod settings {
    use super::{srgba, white, Color};
    /// `kitTheme.ts:29-34` — dark surfaces.
    pub const WIN_DARK_HEX: u32 = 0x1a1a1d;
    pub const SIDE_DARK_HEX: u32 = 0x141416;
    pub const CARD_DARK_HEX: u32 = 0x232327;
    pub const MENU_DARK_HEX: u32 = 0x2b2b30;
    pub const RAISE_DARK_HEX: u32 = 0x45454c;
    pub const PREVIEW_DARK_HEX: u32 = 0x151517;
    /// `kitTheme.ts:25-28,49` — default dark accent and toggle ink.
    pub const ACCENT_DARK_HEX: u32 = 0xf4f4f5;
    pub const ON_ACCENT_DARK_HEX: u32 = 0x17171a;
    pub const KNOB_DARK_HEX: u32 = 0xececee;
    /// `kitTheme.ts:42-48` — text-derived alphas over the dark window.
    pub const TEXT2_ALPHA: f32 = 0.62;
    pub const TEXT3_ALPHA: f32 = 0.42;
    pub const LINE_ALPHA: f32 = 0.08;
    pub const LINE2_ALPHA: f32 = 0.16;
    pub const FILL_ALPHA: f32 = 0.07;
    pub const FILL2_ALPHA: f32 = 0.12;
    pub const TRACK_ALPHA: f32 = 0.17;
    /// `Group.tsx` — card radius and group heading metrics.
    pub const CARD_RADIUS: f32 = 12.0;
    pub const GROUP_TITLE_SIZE: f32 = 13.0;
    pub const GROUP_TITLE_WEIGHT: f32 = 600.0;
    /// `Row.tsx` — row padding and label typography.
    pub const ROW_PAD_X: f32 = 16.0;
    pub const ROW_PAD_Y: f32 = 12.0;
    pub const ROW_LABEL_SIZE: f32 = 14.0;
    pub const ROW_LABEL_WEIGHT: f32 = 500.0;
    pub const ROW_DESC_SIZE: f32 = 12.0;

    pub fn window_dark() -> Color { srgba(WIN_DARK_HEX, 1.0) }
    pub fn side_dark() -> Color { srgba(SIDE_DARK_HEX, 1.0) }
    pub fn card_dark() -> Color { srgba(CARD_DARK_HEX, 1.0) }
    pub fn raise_dark() -> Color { srgba(RAISE_DARK_HEX, 1.0) }
    pub fn accent_dark() -> Color { srgba(ACCENT_DARK_HEX, 1.0) }
    pub fn on_accent_dark() -> Color { srgba(ON_ACCENT_DARK_HEX, 1.0) }
    pub fn knob_dark() -> Color { srgba(KNOB_DARK_HEX, 1.0) }
    pub fn line() -> Color { white(LINE_ALPHA) }
    pub fn line2() -> Color { white(LINE2_ALPHA) }
    pub fn fill() -> Color { white(FILL_ALPHA) }
    pub fn fill2() -> Color { white(FILL2_ALPHA) }
    pub fn track() -> Color { white(TRACK_ALPHA) }
}

/// Wall-tools panel and queue island (`wall/WallToolsButton.css`, `WallToolsQueueIsland.css`).
pub mod wall_tools {
    use super::{black, srgba, white, Color};
    /// `WallToolsButton.css:64` panel radius 24; `WallToolsQueueIsland.css:16` island radius 20.
    pub const PANEL_RADIUS: f32 = 24.0;
    pub const ISLAND_RADIUS: f32 = 20.0;
    /// `WallToolsButton.css:67`, `WallToolsQueueIsland.css:19` — blur(24px).
    pub const BLUR: f32 = 24.0;
    /// `WallToolsButton.css:65,72`, island `:17,24` — black 40% dark, white 62% daylight.
    pub const FILL_DARK_ALPHA: f32 = 0.40;
    pub const FILL_DAYLIGHT_ALPHA: f32 = 0.62;
    /// `WallToolsButton.css:63,71`, island `:15,23` — white 8% dark, black 7% daylight.
    pub const BORDER_DARK_ALPHA: f32 = 0.08;
    pub const BORDER_DAYLIGHT_ALPHA: f32 = 0.07;
    /// `WallToolsButton.css:66,73`, island `:18,25` — shadow `0 24px 64px` black 42%, warm 18%.
    pub const SHADOW_DARK_ALPHA: f32 = 0.42;
    pub const SHADOW_DAYLIGHT_RGB: u32 = 0x2a231b;
    pub const SHADOW_DAYLIGHT_ALPHA: f32 = 0.18;
    pub const SHADOW_Y: f32 = 24.0;
    pub const SHADOW_BLUR: f32 = 64.0;
    /// `WallToolsButton.css:87-88` — action text 13px/500; `:96,101` hover white 10%/black 7%.
    pub const ACTION_FONT_SIZE: f32 = 13.0;
    pub const ACTION_FONT_WEIGHT: f32 = 500.0;
    pub const ACTION_HOVER_DARK_ALPHA: f32 = 0.10;
    pub const ACTION_HOVER_DAYLIGHT_ALPHA: f32 = 0.07;

    pub fn fill(daylight: bool) -> Color {
        if daylight { white(FILL_DAYLIGHT_ALPHA) } else { black(FILL_DARK_ALPHA) }
    }
    pub fn border(daylight: bool) -> Color {
        if daylight { black(BORDER_DAYLIGHT_ALPHA) } else { white(BORDER_DARK_ALPHA) }
    }
    pub fn action_hover(daylight: bool) -> Color {
        if daylight { black(ACTION_HOVER_DAYLIGHT_ALPHA) } else { white(ACTION_HOVER_DARK_ALPHA) }
    }
    pub fn shadow(daylight: bool) -> Color {
        if daylight { srgba(SHADOW_DAYLIGHT_RGB, SHADOW_DAYLIGHT_ALPHA) } else { black(SHADOW_DARK_ALPHA) }
    }
}

/// Player type, timing, and spring values.
pub mod motion {
    /// `FloatingPlayerControls.tsx:1051`, `TrackTitleNavigator.tsx:73` — capsule title text-sm bold.
    pub const CAPSULE_TITLE_SIZE: f32 = 14.0;
    pub const CAPSULE_TITLE_WEIGHT: f32 = 700.0;
    /// `compact/CompactCapsuleViews.tsx:155` — compact title 13px semibold.
    pub const COMPACT_TITLE_SIZE: f32 = 13.0;
    pub const COMPACT_TITLE_WEIGHT: f32 = 600.0;
    /// `FloatingPlayerControls.tsx:59-63` — layout spring stiffness 280, damping 24.
    pub const CONTROL_LAYOUT_SPRING_STIFFNESS: f32 = 280.0;
    pub const CONTROL_LAYOUT_SPRING_DAMPING: f32 = 24.0;
    /// `FloatingPlayerControls.tsx:68,79` — compact close 280ms, touch reveal 4000ms.
    pub const COMPACT_CLOSE_MS: u64 = 280;
    pub const TOUCH_REVEAL_MS: u64 = 4000;
    /// `WallToolsButton.css:91` — action hover 160ms ease.
    pub const WALL_ACTION_TRANSITION_MS: u64 = 160;
    /// `wall/wallReflowMotion.ts:14` — wall reflow spring stiffness 300, damping 34, mass 1.
    pub const WALL_REFLOW_SPRING_STIFFNESS: f64 = 300.0;
    pub const WALL_REFLOW_SPRING_DAMPING: f64 = 34.0;
    pub const WALL_REFLOW_SPRING_MASS: f64 = 1.0;
    /// `wall/useWallCameraPan.ts:57-58` — camera flight 420ms, cubic-bezier(0.22, 1, 0.36, 1).
    pub const WALL_CAMERA_TWEEN_MS: u64 = 420;
    pub const WALL_CAMERA_TWEEN_S: f64 = 0.42;
    pub const WALL_CAMERA_TWEEN_EASE: [f64; 4] = [0.22, 1.0, 0.36, 1.0];
    /// `app/lattice/tileMotion.ts:19` — tile entrance 280ms, cubic-bezier(0.4, 0, 1, 1).
    pub const WALL_TILE_ENTER_MS: u64 = 280;
    pub const WALL_TILE_ENTER_S: f64 = 0.28;
    pub const WALL_TILE_ENTER_EASE: [f64; 4] = [0.4, 0.0, 1.0, 1.0];
    /// `app/lattice/LatticePoster.tsx:217-218` — wall hover pop 300ms easeOut.
    pub const WALL_HOVER_POP_MS: u64 = 300;
    pub const WALL_HOVER_POP_S: f64 = 0.3;
    /// `library/suites/grid/artist/ArtistGridView.tsx:766-767` — wheel/drag spring 560/48 mass 0.65.
    pub const GRID_WHEEL_SPRING_STIFFNESS: f64 = 560.0;
    pub const GRID_WHEEL_SPRING_DAMPING: f64 = 48.0;
    pub const GRID_WHEEL_SPRING_MASS: f64 = 0.65;
    /// `library/suites/grid/artist/ArtistGridView.tsx:687-688` — focus-centering spring 220/28 mass 1.
    pub const GRID_CENTER_SPRING_STIFFNESS: f64 = 220.0;
    pub const GRID_CENTER_SPRING_DAMPING: f64 = 28.0;
    pub const GRID_CENTER_SPRING_MASS: f64 = 1.0;
    /// `app/lattice/lyrics/createLatticeLyricRuntime.ts:18,128-132` — lyric lifecycle ease/timings.
    pub const LATTICE_LYRIC_LIFECYCLE_EASE: [f64; 4] = [0.32, 0.72, 0.0, 1.0];
    pub const LATTICE_LYRIC_FADE_S: f64 = 0.28;
    pub const LATTICE_LYRIC_BLUR_FADE_S: f64 = 0.32;
    /// `wall/WallToolsQueueIslandHeader.tsx:43-44` — tools search open 260ms/close 200ms.
    pub const WALL_SEARCH_OPEN_MS: u64 = 260;
    pub const WALL_SEARCH_CLOSE_MS: u64 = 200;
    pub const WALL_SEARCH_OPEN_EASE: [f64; 4] = [0.32, 0.72, 0.0, 1.0];
    pub const WALL_SEARCH_CLOSE_EASE: [f64; 4] = [0.4, 0.0, 0.2, 1.0];
    /// `wall/WallToolsQueueIsland.tsx:355-357`, `WallToolsButton.tsx:194,235`, `WallToolsDock.tsx:65`.
    pub const WALL_PANEL_REVEAL_MS: u64 = 180;
    pub const WALL_PANEL_DOCK_MS: u64 = 250;
}

#[cfg(test)]
mod tests {
    use super::{app, capsule, srgba, wall_tools};
    use rune::Color;

    fn composited_bytes(src: Color, dst: Color) -> [u8; 3] {
        let out = rune::color::over(src.premul_srgb(1.0), dst.premul_srgb(1.0));
        [(out[0] * 255.0).round() as u8, (out[1] * 255.0).round() as u8, (out[2] * 255.0).round() as u8]
    }

    fn assert_close(actual: [u8; 3], expected: [u8; 3]) {
        for ch in 0..3 {
            assert!(actual[ch].abs_diff(expected[ch]) <= 2, "channel {ch}: got {actual:?}, browser wants {expected:?}");
        }
    }

    /// Browser CSS blending is straight-alpha source-over on gamma sRGB bytes.
    /// Rune stores colors linear, but `premul_srgb` re-encodes before the same
    /// arithmetic on its default non-sRGB targets; these are precomputed CSS results.
    #[test]
    fn css_colors_blend_like_the_browser_in_gamma_space() {
        let body = srgba(app::BACKGROUND_HEX, 1.0);
        assert_close(composited_bytes(Color { r: 1.0, g: 1.0, b: 1.0, a: 0.08 }, body), [29, 29, 31]);
        let light = srgba(0xf7f8fa, 1.0);
        assert_close(composited_bytes(Color { r: 0.0, g: 0.0, b: 0.0, a: 0.19 }, light), [200, 201, 203]);
        let dark = srgba(0x2b2d30, 1.0);
        assert_close(composited_bytes(Color { r: 1.0, g: 1.0, b: 1.0, a: 0.10 }, dark), [64, 66, 69]);
        let wall = srgba(0x101418, 1.0);
        assert_close(composited_bytes(wall_tools::fill(true), wall), [164, 165, 166]);
    }

    #[test]
    fn upstream_glass_tokens_carry_the_css_alphas() {
        assert_eq!(wall_tools::fill(false).hex(), "#00000066");
        assert_eq!(wall_tools::fill(true).hex(), "#ffffff9e");
        assert_eq!(capsule::glass(true, false).hex(), "#00000066");
        assert_eq!(capsule::edge(false).hex(), "#ffffff0d");
        assert_eq!(capsule::track(false).hex(), "#ffffff1a");
        assert_eq!(capsule::track(true).hex(), "#0000000d");
    }
}
