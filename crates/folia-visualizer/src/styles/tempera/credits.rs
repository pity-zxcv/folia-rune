// Original tempera/temperaCreditsLayer.ts plus buildTemperaCreditsPoster from
// temperaSceneBuilder.ts: the seek-stable fade and the deterministic print poster. Meshes are
// built in poster-local logical pixels; the view poses each item every frame, exactly like the
// original's updateTime closure.
use folia_core::Rgb;

use crate::seed_hash::{hash_seed, hash01};

use super::compositions::rgba;
use super::hatch::{circle_polygon, cross_row, crossing_lines, hatch_lines, hatch_spec, rect_polygon};
use super::motion::ease_in_out;
use super::palette::Palette;
use super::tgart::{Fill, Mesh, fill_polygon, stroke_polyline, stroke_segments};

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CreditsFrame {
    pub active: bool,
    /// Multiplies the whole lyric scene — the composition fades out under the poster.
    pub lyric_alpha: f64,
    pub poster_alpha: f64,
    /// Fractional rise of the poster, 0.06 of frame height at the start easing to zero.
    pub poster_offset_y: f64,
    pub poster_scale: f64,
}

pub const IDLE_CREDITS_FRAME: CreditsFrame =
    CreditsFrame { active: false, lyric_alpha: 1.0, poster_alpha: 0.0, poster_offset_y: 0.06, poster_scale: 0.96 };

pub fn credits_frame(time: f64, final_end_time: f64) -> CreditsFrame {
    if time <= final_end_time {
        return IDLE_CREDITS_FRAME;
    }
    let lyric_alpha = 1.0 - ease_in_out((time - final_end_time - 0.1) / 0.9);
    let poster_progress = ease_in_out((time - final_end_time - 0.9) / 1.1);
    CreditsFrame {
        active: time > final_end_time + 0.35,
        lyric_alpha,
        poster_alpha: poster_progress,
        poster_offset_y: (1.0 - poster_progress) * 0.06,
        poster_scale: 0.96 + poster_progress * 0.04,
    }
}

pub fn has_metadata(title: &str, artist: &str, album: &str) -> bool {
    !title.trim().is_empty() || !artist.trim().is_empty() || !album.trim().is_empty()
}

fn gradient_fill(palette: &Palette, seed: u32, tone: Rgb, alpha: f64) -> Fill {
    match palette.gradient.as_ref().filter(|colors| colors.len() > 1) {
        Some(colors) => Fill::Gradient {
            colors: colors.iter().map(|&stop| rgba(stop, alpha)).collect(),
            angle: hash01(seed, 3, 197) * std::f64::consts::TAU,
            tone: rgba(tone, alpha),
        },
        None => Fill::Solid(rgba(tone, alpha)),
    }
}

fn fill_mesh(polygon: &[(f32, f32)], fill: &Fill) -> Mesh {
    let mut mesh = Mesh::default();
    fill_polygon(&mut mesh, polygon, &[], fill);
    mesh
}

fn outline_mesh(polygon: &[(f32, f32)], color: Rgb, width: f32, alpha: f64) -> Mesh {
    let mut mesh = Mesh::default();
    stroke_polyline(&mut mesh, polygon, width, rgba(color, alpha), true);
    mesh
}

fn hatch_mesh(polygon: &[(f32, f32)], spec: super::hatch::HatchSpec, color: Rgb, alpha: f64) -> Mesh {
    let mut mesh = Mesh::default();
    stroke_segments(&mut mesh, &hatch_lines(polygon, spec, 1.0), spec.width as f32, rgba(color, alpha));
    mesh
}

fn lines_mesh(lines: &[((f32, f32), (f32, f32))], color: Rgb, width: f32, alpha: f64) -> Mesh {
    let mut mesh = Mesh::default();
    stroke_segments(&mut mesh, lines, width, rgba(color, alpha));
    mesh
}

fn cross_mesh(marks: &[super::hatch::DecorMark], color: Rgb, width: f32, alpha: f64) -> Mesh {
    let mut segments = Vec::new();
    for mark in marks {
        let cos = ((mark.rotation + std::f64::consts::FRAC_PI_4).cos() * mark.size) as f32;
        let sin = ((mark.rotation + std::f64::consts::FRAC_PI_4).sin() * mark.size) as f32;
        let (x, y) = (mark.x as f32, mark.y as f32);
        segments.push(((x - cos, y - sin), (x + cos, y + sin)));
        segments.push(((x - sin, y + cos), (x + sin, y - cos)));
    }
    lines_mesh(&segments, color, width, alpha)
}

/// One poster node with the exact credits update coefficients from the original.
#[derive(Debug, Clone)]
pub struct PosterItem {
    pub mesh: Mesh,
    pub base_x: f64,
    pub base_y: f64,
    pub base_alpha: f64,
    pub enter_dx: f64,
    pub enter_dy: f64,
    pub delay: f64,
    pub drift_x: f64,
    pub drift_y: f64,
    pub grow: f64,
}

impl PosterItem {
    fn new(mesh: Mesh, x: f64, y: f64) -> Self {
        Self {
            mesh,
            base_x: x,
            base_y: y,
            base_alpha: 1.0,
            enter_dx: 0.0,
            enter_dy: 0.0,
            delay: 0.0,
            drift_x: 0.0,
            drift_y: 0.0,
            grow: 0.0,
        }
    }
}

/// Text data for the poster's fixed title layer. The title is still glyph-wrapped in the
/// view, but its measured wrapped height is resolved here — the same build-time input the
/// original reads as `title.height` before placing the subtitle.
#[derive(Debug, Clone)]
pub struct PosterText {
    pub title: String,
    pub subtitle: String,
    pub title_size: f64,
    pub subtitle_size: f64,
    pub title_y: f64,
    pub subtitle_y: f64,
    pub wrap_width: f64,
    pub enter_dy: f64,
    pub delay: f64,
    pub ink: Rgb,
}

#[derive(Debug, Clone)]
pub struct CreditsPoster {
    pub items: Vec<PosterItem>,
    pub text: PosterText,
}

/// Asymptotic poster drift: always moving, never running away.
pub fn credits_creep(elapsed: f64) -> f64 {
    1.0 - (-elapsed.max(0.0) / 7.0).exp()
}

/// buildTemperaCreditsPoster: flat ground, three outside-centred tone discs, one hatch pass,
/// hard seams, crossing lines and the corner motif, all seeded from title+artist.
pub fn build_poster(
    palette: &Palette,
    title: &str,
    artist: &str,
    album: &str,
    width: f64,
    height: f64,
    lyrics_font_scale: f64,
    show_decor: bool,
) -> Option<CreditsPoster> {
    if !has_metadata(title, artist, album) || width <= 0.0 || height <= 0.0 {
        return None;
    }
    let seed = hash_seed(&format!("{}|{}", title, artist));
    let diagonal = width.hypot(height);
    let bleed = diagonal * 0.25;
    let half_width = width / 2.0;
    let half_height = height / 2.0;
    let flip = if hash01(seed, 1, 229) > 0.5 { 1.0 } else { -1.0 };
    let mut items = Vec::new();
    let mut add = |item: PosterItem| {
        items.push(item);
    };

    add(PosterItem::new(
        fill_mesh(
            &rect_polygon(
                (-half_width - bleed) as f32,
                (-half_height - bleed) as f32,
                (width + bleed * 2.0) as f32,
                (height + bleed * 2.0) as f32,
            ),
            &gradient_fill(palette, seed, palette.tone1, 1.0),
        ),
        0.0,
        0.0,
    ));

    let tones = [palette.tone2, palette.tone3, palette.tone4];
    let base_angle = hash01(seed, 4, 241) * std::f64::consts::TAU;
    let hatch_index = (hash01(seed, 5, 251) * 3.0).floor() as usize % 3;
    for index in 0..3usize {
        let angle =
            base_angle + index as f64 * std::f64::consts::TAU / 3.0 + (hash01(seed, index as u32, 257) - 0.5) * 0.7;
        let distance = diagonal * (0.58 + hash01(seed, index as u32, 263) * 0.14);
        let radius = distance + diagonal * (0.06 + hash01(seed, index as u32, 269) * 0.1);
        let polygon = circle_polygon(0.0, 0.0, radius as f32, 72);
        let cx = angle.cos() * distance;
        let cy = angle.sin() * distance;
        let delay = 0.08 + index as f64 * 0.16;
        let travel = (
            angle.cos() * diagonal * 0.16,
            angle.sin() * diagonal * 0.16,
            -angle.cos() * diagonal * 0.024,
            -angle.sin() * diagonal * 0.024,
        );
        let mut disc = PosterItem::new(fill_mesh(&polygon, &gradient_fill(palette, seed, tones[index], 1.0)), cx, cy);
        disc.enter_dx = travel.0;
        disc.enter_dy = travel.1;
        disc.drift_x = travel.2;
        disc.drift_y = travel.3;
        disc.delay = delay;
        add(disc);
        if index == hatch_index {
            let mut hatch =
                PosterItem::new(hatch_mesh(&polygon, hatch_spec(seed, 271, 1.0), palette.paper, 0.28), cx, cy);
            hatch.enter_dx = travel.0;
            hatch.enter_dy = travel.1;
            hatch.drift_x = travel.2;
            hatch.drift_y = travel.3;
            hatch.delay = delay + 0.06;
            add(hatch);
        }
        let mut seam = PosterItem::new(outline_mesh(&polygon, palette.ink, 2.4, 0.8), cx, cy);
        seam.enter_dx = travel.0;
        seam.enter_dy = travel.1;
        seam.drift_x = travel.2;
        seam.drift_y = travel.3;
        seam.delay = delay + 0.04;
        add(seam);
    }

    let lines: Vec<_> = crossing_lines(seed, 31, width, height, 2)
        .into_iter()
        .map(|((x1, y1), (x2, y2))| {
            ((x1 - half_width as f32, y1 - half_height as f32), (x2 - half_width as f32, y2 - half_height as f32))
        })
        .collect();
    let mut guide = PosterItem::new(lines_mesh(&lines, palette.tone4, 1.3, 0.6), 0.0, 0.0);
    guide.delay = 0.5;
    guide.enter_dx = width * 0.2;
    add(guide);

    if show_decor {
        let corner_x = half_width * 0.66 * flip;
        let corner_y = half_height * 0.62;
        let marks = cross_row(seed, 71, corner_x - width * 0.1, corner_y, 5, width * 0.05, 8.0, 0.0);
        let mut crosses = PosterItem::new(cross_mesh(&marks, palette.tone4, 2.0, 0.8), 0.0, 0.0);
        crosses.delay = 0.62;
        crosses.enter_dx = -width * 0.06;
        add(crosses);
        let bx = rect_polygon((-corner_x - 19.0) as f32, (-corner_y - 19.0) as f32, 38.0, 38.0);
        let mut box_hatch = PosterItem::new(hatch_mesh(&bx, hatch_spec(seed, 67, 1.0), palette.tone4, 0.7), 0.0, 0.0);
        box_hatch.delay = 0.68;
        box_hatch.grow = 0.06;
        add(box_hatch);
        let mut box_line = PosterItem::new(outline_mesh(&bx, palette.tone4, 1.2, 0.6), 0.0, 0.0);
        box_line.delay = 0.72;
        add(box_line);
    }

    let subtitle =
        [artist.trim(), album.trim()].into_iter().filter(|part| !part.is_empty()).collect::<Vec<_>>().join(" - ");
    let title_size = (26.0f64).max(width.min(height) * 0.085 * lyrics_font_scale);
    let title = if title.trim().is_empty() { "♪".to_string() } else { title.trim().to_string() };
    let wrap_width = (width * 0.72).min(diagonal * 0.52);
    // Original measurement chain: build the wrapped title first, then place the subtitle at
    // `title.height / 2 + titleSize * 0.22`. cosmic-text measures with the same font and wrap
    // width the poster glyph emitter uses; the fallback is only for a host with no fontdb.
    let measured_title_height = {
        let measured = crate::measure(&title, title_size as f32, folia_visualizer_core::core::Font::DEFAULT, wrap_width as f32).height as f64;
        if measured.is_finite() && measured > 0.0 { measured } else { title_size * 1.22 }
    };
    let text = PosterText {
        title,
        subtitle,
        title_size,
        subtitle_size: (14.0f64).max(title_size * 0.34),
        title_y: if artist.trim().is_empty() && album.trim().is_empty() { 0.0 } else { -title_size * 0.35 },
        subtitle_y: measured_title_height / 2.0 + title_size * 0.22,
        wrap_width,
        enter_dy: diagonal * 0.03,
        delay: 0.78,
        ink: palette.ink,
    };
    Some(CreditsPoster { items, text })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::styles::tempera::palette::{ColorMode, resolve_palette};
    use folia_core::Theme;

    #[test]
    fn idle_until_the_tail_ends() {
        assert_eq!(credits_frame(3.0, 4.0), IDLE_CREDITS_FRAME);
        assert_eq!(credits_frame(4.0, 4.0), IDLE_CREDITS_FRAME);
    }

    #[test]
    fn lyric_fades_before_the_poster_rises() {
        let frame = credits_frame(4.5, 4.0);
        assert!(frame.lyric_alpha < 1.0, "lyric receding");
        assert_eq!(frame.poster_alpha, 0.0, "poster waits for the fade");
        let later = credits_frame(5.5, 4.0);
        assert!(later.poster_alpha > 0.0 && later.poster_scale > 0.96, "poster rising");
    }

    #[test]
    fn settles_at_full_poster() {
        let frame = credits_frame(8.0, 4.0);
        assert!((frame.lyric_alpha - 0.0).abs() < 1e-9);
        assert!((frame.poster_alpha - 1.0).abs() < 1e-9);
        assert!((frame.poster_scale - 1.0).abs() < 1e-9);
        assert!(frame.active);
    }

    #[test]
    fn poster_is_seeded_deterministic_and_has_print_layers() {
        let palette = resolve_palette(&Theme::MIDNIGHT, ColorMode::Duo, &[]);
        let a = build_poster(&palette, "Harbor", "Folia", "", 800.0, 500.0, 1.0, true).unwrap();
        let b = build_poster(&palette, "Harbor", "Folia", "", 800.0, 500.0, 1.0, true).unwrap();
        assert_eq!(a.items.len(), b.items.len());
        assert!(a.items.len() >= 12, "ground + discs + hatch + seams + lines + decor");
        assert_eq!(a.items[3].delay, b.items[3].delay);
        assert!(a.items.iter().all(|item| !item.mesh.is_empty()));
    }

    #[test]
    fn subtitle_uses_the_measured_wrapped_title_height() {
        folia_render::typeface::install();
        let palette = resolve_palette(&Theme::MIDNIGHT, ColorMode::Duo, &[]);
        let title = "A very long harbor song title that certainly wraps across several printed lines";
        let poster = build_poster(&palette, title, "Folia", "", 500.0, 400.0, 1.0, true).unwrap();
        let measured = crate::measure(
            &poster.text.title,
            poster.text.title_size as f32,
            folia_visualizer_core::core::Font::DEFAULT,
            poster.text.wrap_width as f32,
        );
        assert!(measured.height as f64 > poster.text.title_size * 1.3, "the test title wraps: {}", measured.height);
        let expected = measured.height as f64 / 2.0 + poster.text.title_size * 0.22;
        assert!((poster.text.subtitle_y - expected).abs() < 1e-6, "title.height/2 + titleSize*0.22");
    }

    #[test]
    fn creep_is_asymptotic() {
        assert_eq!(credits_creep(-1.0), 0.0);
        assert!(credits_creep(7.0) > 0.6);
        assert!(credits_creep(100.0) < 1.0);
    }
}
