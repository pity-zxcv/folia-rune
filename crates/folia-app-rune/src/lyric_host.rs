//! The karaoke lyric surface wiring: [`KaraokeState`] for [`AppState`] plus
//! the producer's effect slot. The lyric clock is `lyric_time` — position plus
//! the per-track timeline shift, matching the iced controller and upstream's
//! offset semantics (lyric = audio - offset, so the lyric-clock time of the
//! audio position adds the offset back).

use folia_core::Line;
use folia_text_rune::producer::KaraokeState;

use crate::state::AppState;

impl KaraokeState for AppState {
    fn karaoke_lines(&self) -> &[Line] {
        &self.playback.lyrics().lines
    }

    fn karaoke_position(&self) -> f64 {
        self.playback.lyric_time()
    }

    fn karaoke_style(&self) -> folia_text_rune::karaoke::KaraokeStyle {
        let mut style = folia_text_rune::karaoke::KaraokeStyle::default();
        // Dark-mode palette until the daylight system lands: base text is the
        // theme's secondary color, the sung-word highlight its accent.
        if let Some(theme) = crate::capsule_host::current_theme(self) {
            let srgb = |hex: &str| -> Option<[f32; 4]> {
                folia_ui_rune::thememath::parse_theme_color(hex)
                    .map(|rgb| [(rgb.r / 255.0) as f32, (rgb.g / 255.0) as f32, (rgb.b / 255.0) as f32, 1.0])
            };
            if let Some(c) = srgb(&theme.dark.secondary_color) {
                style.color = c;
            }
            if let Some(c) = srgb(&theme.dark.accent_color) {
                style.accent = c;
            }
        }
        style
    }

    fn karaoke_subtitle_mode(&self) -> folia_core::SubtitleContentMode {
        self.settings.appearance.subtitle.content_mode
    }

    fn karaoke_subtitle_font_scale(&self) -> f32 {
        self.settings.appearance.subtitle.font_scale
    }

    fn karaoke_show_harmony(&self) -> bool {
        self.settings.appearance.subtitle.show_harmony
    }

    fn karaoke_hide_translation(&self) -> bool {
        self.settings.appearance.subtitle.hide_translation
    }

    fn karaoke_subtitle_layout(&self) -> &str {
        // The stored layout is the source of truth; unparseable values fall
        // back inside the producer exactly as upstream's parser null does.
        self.settings.appearance.subtitle.layout.as_str()
    }

    fn karaoke_subtitle_opacity(&self) -> f32 {
        self.settings.appearance.subtitle.opacity
    }

    fn karaoke_subtitle_bottom_px(&self) -> f32 {
        // Upstream resolvePlayerSubtitleBottomFromPresence: desktop geometry
        // base 32 clearance 80, compact (progress-bar v3) 16 + 72, presence
        // springing with the control bar. The spring is collapsed to the
        // instantaneous switch here — documented in the audit.
        let compact = self.bottom_layout == folia_ui_rune::playerbar::BottomLayout::Compact;
        let (base, clearance) = if compact { (16.0_f32, 72.0_f32) } else { (32.0, 80.0) };
        let offset = self.bar_live_offset.unwrap_or(self.settings.player.bottom_bar_offset as f64) as f32;
        let presence = if self.settings.player.hide_progress_bar { 0.0_f32 } else { 1.0 };
        base + presence * ((offset - 32.0) + clearance)
    }
}
