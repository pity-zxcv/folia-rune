//! Reel light math against cinemaReel.ts semantics, cross-checked with values computed
//! from the Electron TypeScript.

use folia_ui_rune::cinema_reel::*;

#[test]
fn white_picture_throws_white_light() {
    let pixels = vec![255u8; 24 * 8 * 4];
    let colors = third_colors(&pixels);
    for third in colors {
        // Pure white stays white: srgb 1.0 is linear 1.0, saturation lift is a no-op.
        assert!((third[0] - 1.0).abs() < 1e-9, "{third:?}");
        assert!((third[1] - 1.0).abs() < 1e-9);
        assert!((third[2] - 1.0).abs() < 1e-9);
    }
}

#[test]
fn saturation_is_lifted_by_point_three() {
    // A mid grey-violet: the lift pushes channels 1.3x away from luminance.
    let mut pixels = vec![0u8; 24 * 8 * 4];
    for px in pixels.chunks_exact_mut(4) {
        px[0] = 200; px[1] = 100; px[2] = 100; px[3] = 255;
    }
    let colors = third_colors(&pixels);
    let [r, g, _b] = colors[0];
    let l = 0.2126 * r + 0.7152 * g + 0.0722 * g; // g == b here
    let _ = l;
    // Red is further above green than the plain srgb ratio would give.
    assert!(r > g, "red above green");
    // srgb(200/255) linearized:
    let lin_r = ((200.0 / 255.0 + 0.055) / 1.055f64).powf(2.4);
    let lin_g = ((100.0 / 255.0 + 0.055) / 1.055f64).powf(2.4);
    let lum = 0.2126 * lin_r + 0.7152 * lin_g + 0.0722 * lin_g;
    let expect_r = lum + (lin_r - lum) * 1.3;
    assert!((r - expect_r).abs() < 1e-9, "{r} vs {expect_r}");
}

#[test]
fn dark_cover_is_lifted_not_out() {
    // Luminance under 0.05: scaled up so the hall never goes black.
    let mut pixels = vec![0u8; 24 * 8 * 4];
    for px in pixels.chunks_exact_mut(4) {
        px[0] = 10; px[1] = 8; px[2] = 6; px[3] = 255;
    }
    let colors = third_colors(&pixels);
    let lum = 0.2126 * colors[0][0] + 0.7152 * colors[0][1] + 0.0722 * colors[0][2];
    // The lift: lum' = sqrt(0.05 * lum) — for very dark covers the denominator clamps at
    // 0.004, so the result lands well under 0.05 but far above the unlifted value.
    let unlifted = {
        let l = |c: f64| if c / 255.0 <= 0.04045 { c / 255.0 / 12.92 } else { ((c / 255.0 + 0.055) / 1.055f64).powf(2.4) };
        // vivid lift first (1.3x from luminance — nearly a no-op for these close channels),
        // evaluated with the same math as the port:
        let (r, g, b) = (l(10.0), l(8.0), l(6.0));
        let lum0 = 0.2126 * r + 0.7152 * g + 0.0722 * b;
        let v = |c: f64| (lum0 + (c - lum0) * 1.3).max(0.0);
        0.2126 * v(r) + 0.7152 * v(g) + 0.0722 * v(b)
    };
    let expect = unlifted * (0.05 / unlifted.max(0.004)).sqrt();
    assert!((lum - expect).abs() < 1e-9, "{lum} vs {expect}");
    assert!(lum > unlifted * 2.0, "clearly lifted from {unlifted}");
}

#[test]
fn thirds_split_at_eight_columns() {
    // Left third red, middle green, right blue — each third's light is its own colour.
    let mut pixels = vec![0u8; 24 * 8 * 4];
    for y in 0..8 {
        for x in 0..24 {
            let i = (y * 24 + x) * 4;
            let c = if x < 8 { 0 } else if x < 16 { 1 } else { 2 };
            pixels[i + c] = 255;
            pixels[i + 3] = 255;
        }
    }
    let colors = third_colors(&pixels);
    assert!(colors[0][0] > 0.9 && colors[0][1] < 0.1, "left red: {:?}", colors[0]);
    assert!(colors[1][1] > 0.9 && colors[1][0] < 0.1, "middle green: {:?}", colors[1]);
    assert!(colors[2][2] > 0.9 && colors[2][0] < 0.1, "right blue: {:?}", colors[2]);
}

#[test]
fn seat_fov_capped_for_tall_windows() {
    // Wide window: halfTan/aspect small, fov follows; tall window: capped at 0.78 half-tan.
    let wide = fit_fov(2.0);
    let tall = fit_fov(0.5);
    assert!((tall - (2.0 * 0.78f64.atan()).to_degrees()).abs() < 1e-9);
    assert!(wide < tall);
    assert!(wide > 0.0);
}

#[test]
fn screen_corners_centred() {
    let c = screen_corners();
    assert!((c[0][0] + c[1][0]).abs() < 1e-9, "symmetric in x");
    assert!(c[0][1] > c[2][1], "top above bottom");
    assert_eq!(c[0][2], SURFACE_Z);
}
