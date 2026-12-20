use folia_ui_rune::ponder_geometry::{ponder_geometry, ponder_geometry_constants};
use serde_json::Value;

#[test]
fn ponder_geometry_constants_match_upstream_fixture() {
    let fixture: Value = serde_json::from_str(include_str!("fixtures/ponder-geometry-fixture.json")).expect("fixture");
    assert_eq!(ponder_geometry_constants(), &fixture);
    assert!(
        ponder_geometry("components/ponder/surfaces/basics/desktopFeatures.geometry.ts", "DESKTOP_FEATURES_GEOMETRY")
            .is_some()
    );
}
