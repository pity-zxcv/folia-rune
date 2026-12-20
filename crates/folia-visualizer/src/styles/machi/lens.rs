// Port of machi/engine/lens.ts — depth-of-field parameters: the settings' aperture, strength,
// focus range and tilt-shift plus the current zoom versus the default framing become the lens
// pass's focus band width and circle-of-confusion size (pure, shared by runtime and tests).

/// The circle of confusion radius at f/8 and strength 1, as a fraction of frame height — the
/// original miniature feel.
pub const BASE_COC: f64 = 0.012;
/// The aperture this scale references: f/8 is the original look.
pub const REFERENCE_APERTURE: f64 = 8.0;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct LensParams {
    pub focus_band: f64,
    pub focus_falloff: f64,
    pub coc: f64,
    pub tilt: f64,
}

/// The sharp slice (metres, half-width and transition) widens with the focus range and
/// shallows as you zoom in; each aperture stop (f-number ÷ √2) thins the sharp slice to 1/√2
/// and grows the blur circle by √2. The transition narrows only by the aperture's square
/// root: blur keeps grading away with distance instead of hitting maximum a metre or two out
/// (which would smear the frame edges and cut a hard line where the focus plane slices
/// through walls and signs), while a shallow scene still blurs at f/1.4. The tilt-shift
/// circle follows strength only, not aperture.
pub fn resolve_lens(aperture: f64, dof: f64, dof_range: f64, tilt_shift: f64, zoom: f64) -> LensParams {
    let open = REFERENCE_APERTURE / aperture;
    let depth = dof_range / zoom.max(1e-3);
    LensParams {
        focus_band: (3.4 * depth) / open,
        focus_falloff: (7.5 * depth) / open.sqrt(),
        coc: BASE_COC * dof * open,
        tilt: BASE_COC * dof.max(1.0) * tilt_shift,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wider_aperture_thins_the_sharp_slice() {
        let f8 = resolve_lens(8.0, 1.0, 1.0, 0.5, 1.0);
        let f2 = resolve_lens(2.0, 1.0, 1.0, 0.5, 1.0);
        assert!(f2.focus_band < f8.focus_band, "wide aperture is shallow");
        assert!(f2.coc > f8.coc, "and blurs wider");
    }

    #[test]
    fn falloff_narrows_by_square_root_only() {
        let f8 = resolve_lens(8.0, 1.0, 1.0, 0.5, 1.0);
        let f2 = resolve_lens(2.0, 1.0, 1.0, 0.5, 1.0);
        // open ratio 4: band shrinks by 4, falloff only by 2.
        assert!((f8.focus_band / f2.focus_band - 4.0).abs() < 1e-9);
        assert!((f8.focus_falloff / f2.focus_falloff - 2.0).abs() < 1e-9);
    }

    #[test]
    fn zoom_in_shallows_depth() {
        let near = resolve_lens(8.0, 1.0, 1.0, 0.5, 2.0);
        let far = resolve_lens(8.0, 1.0, 1.0, 0.5, 1.0);
        assert!(near.focus_band < far.focus_band);
    }

    #[test]
    fn tilt_ignores_aperture() {
        let f8 = resolve_lens(8.0, 1.0, 1.0, 0.5, 1.0);
        let f2 = resolve_lens(2.0, 1.0, 1.0, 0.5, 1.0);
        assert_eq!(f8.tilt, f2.tilt);
    }
}
