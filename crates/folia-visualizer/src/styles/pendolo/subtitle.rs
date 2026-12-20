// Original pendoloSubtitleTracks.ts: the subtitle rows under a wheel lyric — which rows exist,
// their size, weight fallback and spacing, the single source for pre-measured block heights and
// drawn rows alike.
use folia_core::{Line, SubtitleContentMode};

/// Subtitle row font size at the focal / idle state, before the user's subtitle scale.
const FOCAL_SUBTITLE_PX: f32 = 16.0;
const IDLE_SUBTITLE_PX: f32 = 12.0;
/// Gap between the lyric and the first subtitle row, in em of that row's own font size.
const LEAD_TRACK_GAP_EM: f32 = 0.25;
/// Fallback weight for the first row when the theme sets none.
const LEAD_TRACK_FONT_WEIGHT_FALLBACK: u16 = 500;
// Shared subtitle-track constants (utils/lyrics/subtitleTrackStyle.ts).
const SECONDARY_TRACK_SIZE_FACTOR: f32 = 0.88;
const SECONDARY_TRACK_GAP_EM: f32 = 0.25;
const SECONDARY_TRACK_OPACITY: f32 = 0.82;
const SECONDARY_TRACK_FONT_WEIGHT_FALLBACK: u16 = 400;
// The rows inherit the page's line-height of 1.5, so measure with the same ratio unrounded —
// a smaller ratio under-reserves a few px per wrapped row and lets rows touch the next lyric.
const SUBTITLE_LINE_HEIGHT_RATIO: f32 = 1.5;

/// Placeholder lines ("//", "●●●", dashes) carry no letter or digit and are never shown.
pub fn is_readable_subtitle(text: &str) -> bool {
    text.chars().any(char::is_alphanumeric)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TrackRole {
    Romanization,
    Translation,
}

pub struct SubtitleTrackSpec {
    pub role: TrackRole,
    pub text: String,
    pub font_px: f32,
    pub line_height_px: f32,
    /// Weight used when the theme has no custom weight.
    pub font_weight_fallback: u16,
    /// Space above this row in em of its own font size (the first row sits against the lyric).
    pub gap_em: f32,
    /// Opacity multiplier laid over the row's own colour; 1 for the first row.
    pub opacity_factor: f32,
}

fn trim_nonempty(text: Option<&str>) -> Option<&str> {
    text.map(str::trim).filter(|text| !text.is_empty())
}

/// Ordered subtitle rows: romanization first, translation second. Single-source modes return at
/// most one row; 'both' returns whichever of the two exist. Rows failing the readability check
/// are dropped before counting. The Rust Line carries no role-tagged `alternateTexts` beyond the
/// two direct fields — a documented simplification of the original's fallback.
pub fn subtitle_tracks(
    line: &Line,
    mode: SubtitleContentMode,
    hidden: bool,
    focal: bool,
    subtitle_font_scale: f32,
) -> Vec<SubtitleTrackSpec> {
    if hidden {
        return Vec::new();
    }
    // Each role resolves direct text first, then the alternateTexts fallback — and in 'both'
    // a track whose text duplicates an earlier one is dropped (already-Latin lyrics fill both
    // fields with the same string; the original shows it once).
    let romanization = trim_nonempty(line.alternate_text("romanization")).filter(|text| is_readable_subtitle(text));
    let translation = trim_nonempty(line.alternate_text("translation")).filter(|text| is_readable_subtitle(text));
    let rows: Vec<(TrackRole, &str)> = match mode {
        SubtitleContentMode::None => Vec::new(),
        SubtitleContentMode::Romanization => {
            romanization.map(|text| (TrackRole::Romanization, text)).into_iter().collect()
        }
        SubtitleContentMode::Translation => {
            translation.map(|text| (TrackRole::Translation, text)).into_iter().collect()
        }
        SubtitleContentMode::Both => {
            let translation = translation.filter(|text| Some(*text) != romanization);
            romanization
                .map(|text| (TrackRole::Romanization, text))
                .into_iter()
                .chain(translation.map(|text| (TrackRole::Translation, text)))
                .collect()
        }
    };
    let base_px = (if focal { FOCAL_SUBTITLE_PX } else { IDLE_SUBTITLE_PX }) * subtitle_font_scale;
    rows.into_iter()
        .enumerate()
        .map(|(index, (role, text))| {
            let secondary = index > 0;
            let font_px = (if secondary { base_px * SECONDARY_TRACK_SIZE_FACTOR } else { base_px }).round();
            SubtitleTrackSpec {
                role,
                text: text.to_owned(),
                font_px,
                line_height_px: font_px * SUBTITLE_LINE_HEIGHT_RATIO,
                font_weight_fallback: if secondary {
                    SECONDARY_TRACK_FONT_WEIGHT_FALLBACK
                } else {
                    LEAD_TRACK_FONT_WEIGHT_FALLBACK
                },
                gap_em: if secondary { SECONDARY_TRACK_GAP_EM } else { LEAD_TRACK_GAP_EM },
                opacity_factor: if secondary { SECONDARY_TRACK_OPACITY } else { 1.0 },
            }
        })
        .collect()
}

/// Total height of the stacked rows: each row's wrapped text height plus its own top gap.
/// `measure_text` returns the text-only height.
pub fn sum_track_heights(tracks: &[SubtitleTrackSpec], measure_text: impl Fn(&SubtitleTrackSpec) -> f32) -> f32 {
    tracks.iter().map(|track| measure_text(track) + track.gap_em * track.font_px).sum()
}
