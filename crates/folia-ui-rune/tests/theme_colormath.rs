//! Fixture verification of the theme color math against the Electron original:
//! `theme-dump/dump.mjs` runs folia-major's own oklab.ts / themeColorMath.ts
//! under node and the outputs are compared here. Float probes match to 1e-9
//! (identical f64 op order); hex strings are exact.

use folia_ui_rune::oklab::*;
use folia_ui_rune::thememath::*;

const EPS: f64 = 1e-9;

fn close(a: f64, b: f64) -> bool {
    (a - b).abs() < EPS * a.abs().max(1.0)
}

#[test]
fn oklab_fixture() {
    let red = srgb_to_oklab(255.0, 0.0, 0.0);
    assert!(close(red.l, 0.6279553606145516), "L {}", red.l);
    assert!(close(red.a, 0.22486306106597398), "a {}", red.a);
    assert!(close(red.b, 0.1258462985307351), "b {}", red.b);

    let grey = srgb_to_oklab(128.0, 128.0, 128.0);
    assert!(close(grey.l, 0.5998708017071177), "grey L {}", grey.l);
    assert!(grey.a.abs() < 1e-9, "grey a {}", grey.a);
    assert!(grey.b.abs() < 1e-7, "grey b {}", grey.b);

    let redlch = srgb_to_oklch(255.0, 0.0, 0.0);
    assert!(close(redlch.c, 0.2576833077361567), "C {}", redlch.c);
    assert!(close(redlch.h, 29.233885192342633), "h {}", redlch.h);

    let [r, g, b] = oklab_to_srgb(srgb_to_oklab(123.0, 45.0, 210.0));
    assert!(close(r, 123.00000040184563), "rt r {r}");
    assert!(close(g, 45.00000439181279), "rt g {g}");
    assert!(close(b, 209.99998983132335), "rt b {b}");

    let fit = fit_oklch_to_srgb(Oklch { l: 0.7, c: 0.4, h: 30.0 });
    assert!(close(fit.c, 0.191534423828125), "fit C {}", fit.c);

    let d = oklab_distance(srgb_to_oklab(10.0, 20.0, 30.0), srgb_to_oklab(200.0, 100.0, 50.0));
    assert!(close(d, 0.4578799958119921), "dist {d}");
}

#[test]
fn hsl_and_hex_fixture() {
    let hsl = rgb_to_hsl(Rgb { r: 255.0, g: 128.0, b: 0.0 });
    assert!(close(hsl.h, 30.117647058823536), "hsl1 h {}", hsl.h);
    assert!(close(hsl.s, 1.0), "hsl1 s");
    assert!(close(hsl.l, 0.5), "hsl1 l");

    let rgb = hsl_to_rgb(Hsl { h: 210.0, s: 0.5, l: 0.4 });
    assert_eq!((rgb.r, rgb.g, rgb.b), (51.0, 102.0, 153.0));

    let hex = hex_to_hsl("#3a7bd5").unwrap();
    assert!(close(hex.h, 214.8387096774194), "hex1 h {}", hex.h);
    assert!(close(hex.s, 0.6485355648535566), "hex1 s {}", hex.s);
    assert!(close(hex.l, 0.5313725490196078), "hex1 l {}", hex.l);

    assert_eq!(hsl_to_hex(Hsl { h: 123.4, s: 0.55, l: 0.44 }), "#32ae39");
    assert_eq!(mix_hex_colors("#ff0000", "#0000ff", 0.3), "#b3004d");
    assert_eq!(oklch_to_hex(Oklch { l: 0.75, c: 0.1, h: 250.0 }), "#7cb3eb");
}

#[test]
fn contrast_and_solvers_fixture() {
    assert!(close(relative_luminance("#4f7cff"), 0.23297567858953538));
    assert!(close(contrast_ratio("#ffffff", "#4f7cff"), 3.710566241005667));
    assert!(close(hue_distance(350.0, 10.0), 20.0));

    assert_eq!(adjust_lightness_for_contrast_default("#888888", "#101010", 9.0), "#b6b6b6");
    assert_eq!(adjust_lightness_for_contrast_default("#336699", "#f0f0f0", 4.5), "#336699");
    assert_eq!(
        adjust_oklch_lightness_for_contrast_default(Oklch { l: 0.6, c: 0.12, h: 80.0 }, "#202020", 3.2),
        "#a57710"
    );
}
