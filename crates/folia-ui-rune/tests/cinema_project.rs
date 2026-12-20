//! Fixture-verified port of threeStage's projectQuad: the Electron values come from
//! a node run of three.js r1xx (folia-major's own copy), cinema-dump/pqtest.mjs.

use folia_ui_rune::cinema_primitives::{mat4_look_at, mat4_multiply, mat4_perspective};
use folia_ui_rune::cinema_reel::project_quad;

#[test]
fn project_quad_matches_electron_three() {
    // Camera: eye (0,1.7,8) lookAt (0,2.5,0), fov 45, aspect 16/9, near 0.05, far 200,
    // viewport 1280x720 — identical inputs to the node fixture run.
    let view = mat4_look_at([0.0, 1.7, 8.0], [0.0, 2.5, 0.0], [0.0, 1.0, 0.0]);
    let proj = mat4_perspective(45.0, 16.0 / 9.0, 0.05, 200.0);
    let view_proj = mat4_multiply(&proj, &view);
    let corners = [[-4.0, 4.0, 0.02], [4.0, 4.0, 0.02], [4.0, 1.0, 0.02], [-4.0, 1.0, 0.02]];
    let quad = project_quad(&corners, &view_proj, 1280.0, 720.0);

    // Electron (three.js) values, cinema-dump/pqtest.mjs output.
    let expected = [
        (1751.85588242211, 1641.996881121172, 8.169255331624012),
        (8704.790942056625, 1641.996881121172, 8.169255331624012),
        (8513.743801536308, 4128.943726622711, 7.870744174561015),
        (1560.808741901792, 4128.943726622711, 7.870744174561015),
    ];
    for (i, (actual, want)) in quad.iter().zip(expected.iter()).enumerate() {
        for (a, w, name) in [(actual.0, want.0, "px"), (actual.1, want.1, "py"), (actual.2, want.2, "w")] {
            let diff = (a - w).abs();
            assert!(
                diff < 1e-6 * w.abs().max(1.0),
                "corner {i} {name}: rust {a} vs electron {w} (diff {diff})"
            );
        }
    }
}
