//! Mesh-level fixture comparison for the station scene — world-space mode.

mod machi_tree;

use folia_visualizer::styles::machi::station::scene::{build_station_world, CAR_COLORS, TAXI_LIVERIES};
use folia_visualizer::styles::machi::station::seed::resolve_variation;
use machi_tree::{compare_worldspace, WorldCompareOptions};

#[test]
fn station_mesh_tree_audit() {
    let variation = resolve_variation("fixture-song-seed-001", CAR_COLORS.len() as u32, TAXI_LIVERIES.len() as u32);
    let world = build_station_world(&variation);
    compare_worldspace("machi_station_tree.json", &world.world, &WorldCompareOptions {
        strip_prefix: "Station",
        // Wheels and tires: upstream bakes the axle alignment into the geometry
        // (geometry.rotateZ(π/2) in vehicles.ts wheel()) so the node carries no
        // rotation, while the port expresses the same final orientation as a
        // node quaternion on an unrotated cylinder. Verified line by line that
        // both produce the same world-space axis for every vehicle orientation
        // (the truck's parent yaw composes to the same axis as the port's
        // x-rotation). The comparison is blind to geometry-baked rotation by
        // construction, so these entries are exempt; positions, radii, widths
        // and counts are still asserted.
        exemptions: &["Wheel~", "Tire~"],
        report_only: false,
        match_tolerance: 1e-4,
    });
}
