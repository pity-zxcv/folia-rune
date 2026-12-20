//! The warp's correctness rests on one geometric fact: the screen is a planar
//! rectangle, so its projected homogeneous corner triples satisfy the
//! parallelogram constraint h2 = h1 + h3 - h0 — which is what makes the
//! upstream fast-path matrix (using only p0, p1, p3) and the GPU warp (using
//! all four corners) the same projective map. Verified here against the real
//! production projection chain.

use folia_ui_rune::cinema_primitives::{mat4_look_at, mat4_multiply, mat4_perspective};
use folia_ui_rune::cinema_reel::{project_quad, screen_corners};

#[test]
fn published_quad_satisfies_planar_parallelogram_constraint() {
    // A plausible cinema seat: off-center, elevated, looking at the screen.
    let proj = mat4_perspective(60.0, 16.0 / 9.0, 0.1, 100.0);
    for (eye, target) in [
        ([-4.0, 3.0, 9.0], [0.0, 4.885, 0.0]),
        ([5.5, 5.0, 12.0], [0.0, 4.885, 0.02]),
        ([0.0, 2.0, 6.0], [0.0, 4.885, 0.02]),
    ] {
        let view = mat4_look_at(eye, target, [0.0, 1.0, 0.0]);
        let view_proj = mat4_multiply(&proj, &view);
        let quad = project_quad(&screen_corners(), &view_proj, 1920.0, 1080.0);
        let [p0, p1, p2, p3] = quad;
        for i in 0..3 {
            let expected = p1_i(p1, i) + p1_i(p3, i) - p1_i(p0, i);
            let actual = p1_i(p2, i);
            assert!(
                (actual - expected).abs() < 1e-6,
                "eye {eye:?} component {i}: h2 {actual} != h1+h3-h0 {expected}"
            );
        }
    }
}

fn p1_i(p: (f64, f64, f64), i: usize) -> f64 {
    match i {
        0 => p.0,
        1 => p.1,
        _ => p.2,
    }
}

#[test]
fn published_quad_corner_order_is_tl_tr_br_bl() {
    // A centered camera sees the screen head-on: TL must be left+up (smaller
    // x/w, smaller y/w than BR) — the order the warp shader assumes.
    let proj = mat4_perspective(60.0, 16.0 / 9.0, 0.1, 100.0);
    let view = mat4_look_at([0.0, 4.885, 10.0], [0.0, 4.885, 0.0], [0.0, 1.0, 0.0]);
    let view_proj = mat4_multiply(&proj, &view);
    let quad = project_quad(&screen_corners(), &view_proj, 1920.0, 1080.0);
    let px = |p: (f64, f64, f64)| (p.0 / p.2, p.1 / p.2);
    let (tl, tr, br, bl) = (px(quad[0]), px(quad[1]), px(quad[2]), px(quad[3]));
    assert!(tl.0 < tr.0 && tl.1 < bl.1, "TL is left+up: {tl:?}");
    assert!(br.0 > bl.0 && br.1 > tr.1, "BR is right+down: {br:?}");
    assert!((tl.1 - tr.1).abs() < 1e-6, "head-on: top edge level");
    assert!((tl.0 - bl.0).abs() < 1e-6, "head-on: left edge vertical");
}
