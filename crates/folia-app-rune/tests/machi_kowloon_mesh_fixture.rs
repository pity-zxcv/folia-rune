//! Mesh-level fixture comparison for the kowloon scene — world-space mode.

mod machi_tree;

use folia_visualizer::styles::machi::view::build_kowloon;
use machi_tree::{compare_worldspace, WorldCompareOptions};

#[test]
fn kowloon_mesh_tree_audit() {
    let (world, _assembly) = build_kowloon("fixture-song-seed-001");


    compare_worldspace("machi_kowloon_tree.json", &world, &WorldCompareOptions {
        strip_prefix: "Kowloon",
        exemptions: &[],
        report_only: false,
        match_tolerance: 1e-4,
    });
}
