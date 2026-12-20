// Original pendoloColorRuns.ts: same-colour graphemes coalesce into shaping-safe runs.
use folia_core::{Rgb, WordColorRange};

pub struct ColorRun {
    pub start: usize,
    /// Grapheme count in `text`; the caller uses it to find the run's right boundary.
    pub len: usize,
    pub text: String,
    pub color_index: usize,
}

/// Index 0 is the sweep fallback colour; every distinct word colour follows in first-use order.
pub fn palette(fallback: Rgb, ranges: &[WordColorRange]) -> Vec<Rgb> {
    let mut out = vec![fallback];
    for range in ranges {
        if !out.contains(&range.color) {
            out.push(range.color);
        }
    }
    out
}

fn overlaps(a: &std::ops::Range<usize>, b: &std::ops::Range<usize>) -> bool {
    a.start < b.end && b.start < a.end
}

/// The palette index of every grapheme in a whole lyric line. This is the byte-range form of
/// `resolveTokenColorMap`: a grapheme takes the first selected colour range it overlaps.
pub fn grapheme_color_indices(text: &str, ranges: &[WordColorRange], palette: &[Rgb]) -> Vec<usize> {
    folia_lyrics::graphemes(text)
        .iter()
        .map(|grapheme| {
            ranges
                .iter()
                .find(|range| overlaps(&range.range, grapheme))
                .and_then(|range| palette.iter().position(|color| *color == range.color))
                .unwrap_or(0)
        })
        .collect()
}

/// Coalesces adjacent graphemes with the same resolved colour into one shaping-safe text run.
/// Colours arrive as an index per absolute grapheme position (the caller's palette lookup).
pub fn build_color_runs(text: &str, grapheme_start: usize, color_of: impl Fn(usize) -> usize) -> Vec<ColorRun> {
    let mut runs: Vec<ColorRun> = Vec::new();
    for (local, range) in folia_lyrics::graphemes(text).iter().enumerate() {
        let absolute = grapheme_start + local;
        let color = color_of(absolute);
        let grapheme = &text[range.start..range.end];
        if let Some(previous) = runs.last_mut() {
            if previous.color_index == color {
                previous.text.push_str(grapheme);
                previous.len += 1;
                continue;
            }
        }
        runs.push(ColorRun { start: absolute, len: 1, text: grapheme.to_owned(), color_index: color });
    }
    runs
}

#[cfg(test)]
mod tests {
    use super::{build_color_runs, grapheme_color_indices, palette};
    use folia_core::{Rgb, WordColorRange};

    #[test]
    fn grapheme_indices_follow_overlapping_ranges() {
        let color = Rgb::hex(0xff0000);
        let ranges = vec![WordColorRange { range: 1..3, color }];
        let palette = palette(Rgb::hex(0x111111), &ranges);
        assert_eq!(grapheme_color_indices("abcde", &ranges, &palette), vec![0, 1, 1, 0, 0]);
    }

    #[test]
    fn adjacent_same_colour_graphemes_coalesce() {
        let runs = build_color_runs("abcde", 10, |index| if (11..13).contains(&index) { 1 } else { 0 });
        assert_eq!(runs.len(), 3);
        assert_eq!(runs[1].text, "bc");
        assert_eq!(runs[1].len, 2);
        assert_eq!(runs[1].start, 11);
    }
}
