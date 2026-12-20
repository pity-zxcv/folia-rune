// Port of dioramaGeometry.ts — pure visibility and cross-line spacing rules for the clouds
// point-cloud formation layer. The collision verdict is a pure function of the SONG, not of
// the camera: the earlier line always wins and a candidate tests every rival within the
// collision span whether or not that rival itself survived — so a given cluster is kept or
// dropped identically forever, and the sliding mounted window can only add or remove
// clusters at its far edges, where the distance fade already hides them.

use super::camera_path::{DIORAMA_PARTICLE_AUDIO_SCALE_MAX, ShapeKind, ShapePlacement};

/// Per-kind visibility toggles from the diorama tuning.
#[derive(Debug, Clone, Copy)]
pub struct GeometryVisibility {
    pub enabled: bool,
    pub clouds_mode: bool,
    /// box formations.
    pub strands: bool,
    /// sphere (cylinder) formations.
    pub blobs: bool,
    /// cone (tetrahedron) formations.
    pub ribbons: bool,
    /// torus formations.
    pub rings: bool,
}

impl Default for GeometryVisibility {
    fn default() -> Self {
        GeometryVisibility { enabled: true, clouds_mode: true, strands: true, blobs: true, ribbons: true, rings: true }
    }
}

/// A formation anchor as the particle layer consumes it.
pub struct ClusterAnchor {
    pub placement: ShapePlacement,
    pub key: String,
    pub source_line: i64,
    /// Stable per-cluster seed (excludes global index) so a loop rebuilds the same pattern.
    pub particle_seed: String,
}

fn kind_visible(kind: ShapeKind, visibility: &GeometryVisibility) -> bool {
    match kind {
        ShapeKind::Box => visibility.strands,
        ShapeKind::Sphere => visibility.blobs,
        ShapeKind::Cone => visibility.ribbons,
        ShapeKind::Torus => visibility.rings,
    }
}

fn cluster_radius(shape: &ShapePlacement) -> f64 {
    let family_radius: f64 = match shape.kind {
        ShapeKind::Box => 0.5,
        ShapeKind::Sphere => 0.74,
        ShapeKind::Cone => 0.68,
        ShapeKind::Torus => 0.9,
    };
    shape.scale * family_radius.max(shape.stretch_y * 0.55) * DIORAMA_PARTICLE_AUDIO_SCALE_MAX
}

fn distance_between(a: &ShapePlacement, b: &ShapePlacement) -> f64 {
    ((a.position.x - b.position.x).powi(2)
        + (a.position.y - b.position.y).powi(2)
        + (a.position.z - b.position.z).powi(2))
    .sqrt()
}

/// How many lines apart two clusters can still collide — lines sit STEP_DISTANCE apart and
/// no cluster's clearance comes close to 16 units, so a rival this far away can never block.
pub const CLUSTER_COLLISION_LINE_SPAN: i64 = 2;

/// Removes only cross-line collisions: a line's intentional multi-piece composition is never
/// thinned, but neighbouring lines whose independently-placed clouds converge in world space
/// don't pile into one bright knot. Input must be sorted by source_line ascending.
pub fn select_visible_clusters<'a>(
    anchors: &[&'a ClusterAnchor],
    visibility: &GeometryVisibility,
) -> Vec<&'a ClusterAnchor> {
    if !visibility.enabled || !visibility.clouds_mode {
        return Vec::new();
    }
    let candidates: Vec<&&ClusterAnchor> =
        anchors.iter().filter(|a| kind_visible(a.placement.kind, visibility)).collect();
    let mut kept = Vec::new();
    for (index, candidate) in candidates.iter().enumerate() {
        let candidate_radius = cluster_radius(&candidate.placement);
        let mut blocked = false;
        for rival_index in (0..index).rev() {
            let rival = candidates[rival_index];
            if candidate.source_line - rival.source_line > CLUSTER_COLLISION_LINE_SPAN {
                break;
            }
            if rival.source_line == candidate.source_line {
                continue;
            }
            let clearance = ((cluster_radius(&rival.placement) + candidate_radius) * 1.18).max(1.8);
            if distance_between(&rival.placement, &candidate.placement) < clearance {
                blocked = true;
                break;
            }
        }
        if !blocked {
            kept.push(**candidate);
        }
    }
    kept
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::styles::diorama::camera_path::DioramaVec;

    fn anchor(line: i64, x: f64, y: f64, z: f64, scale: f64) -> ClusterAnchor {
        ClusterAnchor {
            placement: ShapePlacement {
                kind: ShapeKind::Torus,
                position: DioramaVec { x, y, z },
                scale,
                stretch_y: 1.0,
                upright: false,
                spin_speed: 0.0,
                color_slot: 0,
                far: false,
            },
            key: format!("{line}-0"),
            source_line: line,
            particle_seed: format!("seed:{line}"),
        }
    }

    #[test]
    fn distant_clusters_all_survive() {
        let a = anchor(0, 0.0, 0.0, 0.0, 1.0);
        let b = anchor(1, 20.0, 0.0, 0.0, 1.0);
        let refs: Vec<&ClusterAnchor> = vec![&a, &b];
        let kept = select_visible_clusters(&refs, &GeometryVisibility::default());
        assert_eq!(kept.len(), 2);
    }

    #[test]
    fn converging_neighbour_lines_are_thinned() {
        // Two clouds on neighbouring lines at nearly the same world spot.
        let a = anchor(0, 0.0, 0.0, 0.0, 1.0);
        let b = anchor(1, 0.3, 0.0, 0.0, 1.0);
        let refs: Vec<&ClusterAnchor> = vec![&a, &b];
        let kept = select_visible_clusters(&refs, &GeometryVisibility::default());
        assert_eq!(kept.len(), 1, "the earlier line wins");
    }

    #[test]
    fn same_line_composition_never_thinned() {
        let a = anchor(2, 0.0, 0.0, 0.0, 1.0);
        let mut b = anchor(2, 0.2, 0.0, 0.0, 1.0);
        b.key = "2-1".to_string();
        let refs: Vec<&ClusterAnchor> = vec![&a, &b];
        let kept = select_visible_clusters(&refs, &GeometryVisibility::default());
        assert_eq!(kept.len(), 2, "intentional multi-piece composition preserved");
    }

    #[test]
    fn verdict_is_camera_independent() {
        // A chain: a blocks b, but b still blocks c even though b itself is dropped.
        let a = anchor(0, 0.0, 0.0, 0.0, 1.0);
        let b = anchor(1, 0.3, 0.0, 0.0, 1.0);
        let c = anchor(2, 0.5, 0.0, 0.0, 1.0);
        let refs: Vec<&ClusterAnchor> = vec![&a, &b, &c];
        let kept = select_visible_clusters(&refs, &GeometryVisibility::default());
        assert_eq!(kept.len(), 1, "dropped rivals still block — verdict stable forever");
    }
}
