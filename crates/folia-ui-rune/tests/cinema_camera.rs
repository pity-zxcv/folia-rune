//! Fixture-verified port of the YXZ-Euler view matrix: the Electron values come from a
//! node run of three.js (cinema-dump/pqtest2.mjs) with aimCamera's exact inputs.

use folia_ui_rune::cinema_primitives::mat4_view_yxz;

#[test]
fn view_yxz_matches_electron_three() {
    // position (2,3,5), target (0,2.3,0), head yaw 0.3 pitch -0.1:
    // baseYaw 0.3805063771123649, basePitch -0.12926196117416155 (node fixture).
    let total_yaw = 0.3805063771123649 + 0.3;
    let total_pitch = -0.12926196117416155 - 0.1;
    let view = mat4_view_yxz([2.0, 3.0, 5.0], total_pitch, total_yaw);

    // matrixWorldInverse elements from the node run.
    let expected = [
        0.7772542126770248, -0.14298824821939515, 0.6127236324371429, 0.0,
        1.3877787807814457e-17, 0.9738343860752198, 0.2272588579076728, 0.0,
        -0.6291866884127623, -0.1766379046769081, 0.7569168790267087, 0.0,
        1.5914250167097617, -1.7523371384023285, -5.691808233730848, 1.0,
    ];
    for (i, (a, w)) in view.iter().zip(expected.iter()).enumerate() {
        let diff = (a - w).abs();
        assert!(diff < 1e-12, "element {i}: rust {a} vs electron {w} (diff {diff})");
    }
}
