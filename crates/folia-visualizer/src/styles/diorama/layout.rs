// Port of the structural half of dioramaSceneLayout.ts — which lines mount (the forward-
// weighted window, plus the outgoing cluster during a transition) and each mounted line
// staged on its path frame. The corridor/cluster anchors ride with the particle milestone;
// the active-line unit layout rides with the text raster.
use super::camera_path::{MotionParams, TextPlacement, build_formation, diorama_shot, text_placement};
use super::constants::{LINES_AHEAD, LINES_BEHIND, OUTGOING_LINES_AHEAD, OUTGOING_LINES_BEHIND};
use super::geometry::{CLUSTER_COLLISION_LINE_SPAN, GeometryVisibility, select_visible_clusters};
use super::sequencer::Sequencer;
use super::units::{Quat, frame_quaternion};
use folia_core::Line;
/// Which GLOBAL indices to mount: a forward-weighted window around the current line, plus one
/// around the outgoing line during a transition.
pub fn resolve_mounted_indices(global_index: i64, transition_outgoing_index: Option<i64>, total: i64) -> Vec<i64> {
    let mut indices = std::collections::BTreeSet::new();
    let mut add_window = |center: i64, behind: i64, ahead: i64| {
        let start = (center - behind).max(0);
        let end = (center + ahead).min(total - 1);
        for i in start..=end {
            indices.insert(i);
        }
    };
    add_window(global_index, LINES_BEHIND, LINES_AHEAD);
    if let Some(outgoing) = transition_outgoing_index {
        add_window(outgoing, OUTGOING_LINES_BEHIND, OUTGOING_LINES_AHEAD);
    }
    indices.into_iter().collect()
}
/// One mounted line staged on its path frame, tagged with its cluster membership.
pub struct VisibleLine<'a> {
    pub index: i64,
    pub line: &'a Line,
    pub placement: TextPlacement,
    pub position: [f64; 3],
    pub quaternion: Quat,
    /// True for lines nearer the outgoing centre than the current one — a receding departing
    /// cluster rather than current-song neighbours.
    pub outgoing: bool,
    /// The segment's lyric epoch — raster caches key on it so late lyric swaps re-raster.
    pub lines_epoch: u32,
}
/// Each mounted line staged on its path frame (offset, roll, yaw).
pub fn build_visible_lines<'a>(
    sequencer: &'a Sequencer,
    mounted_indices: &[i64],
    global_index: i64,
    transition_outgoing_index: Option<i64>,
    weave_scale: f64,
) -> Vec<VisibleLine<'a>> {
    let mut result = Vec::new();
    for &i in mounted_indices {
        let Some(resolved) = sequencer.resolve(i) else { continue };
        let Some(line) = resolved.line else { continue };
        let frame = &resolved.frame;
        let placement = text_placement(resolved.local_index, &resolved.segment.seed, weave_scale);
        let position = [
            frame.position.x + frame.right.x * placement.offset_r + frame.up.x * placement.offset_u,
            frame.position.y + frame.right.y * placement.offset_r + frame.up.y * placement.offset_u,
            frame.position.z + frame.right.z * placement.offset_r + frame.up.z * placement.offset_u,
        ];
        result.push(VisibleLine {
            index: i,
            line,
            placement,
            position,
            quaternion: frame_quaternion(frame, placement.roll, placement.yaw),
            outgoing: transition_outgoing_index
                .map(|outgoing| (i - outgoing).abs() <= (i - global_index).abs())
                .unwrap_or(false),
            lines_epoch: resolved.segment.lines_epoch,
        });
    }
    result
}
/// Clouds mode formation anchors over the mounted window. The collision margin behind the
/// window is built only so its clusters can vote in the stable earlier-line-wins pass, then
/// dropped again — exactly the original's camera-independent verdict rule.
pub fn build_particle_clusters(
    sequencer: &Sequencer,
    mounted_indices: &[i64],
    clouds_mode: bool,
    motion: MotionParams,
    visibility: GeometryVisibility,
    particle_scale: f64,
) -> Vec<super::particle_model::ClusterAnchor> {
    if !clouds_mode {
        return Vec::new();
    }
    let mounted: std::collections::BTreeSet<i64> = mounted_indices.iter().copied().collect();
    let mut cluster_indices = std::collections::BTreeSet::new();
    for &index in mounted_indices {
        for back in 0..=CLUSTER_COLLISION_LINE_SPAN {
            if index - back >= 0 {
                cluster_indices.insert(index - back);
            }
        }
    }
    let mut anchors = Vec::new();
    for index in cluster_indices {
        let Some(resolved) = sequencer.resolve(index) else { continue };
        let placement = text_placement(resolved.local_index, &resolved.segment.seed, motion.weave_scale);
        let shot = diorama_shot(resolved.local_index, &resolved.segment.lines, &resolved.segment.seed, motion.sub_mode);
        for (slot, piece) in build_formation(
            resolved.local_index,
            &resolved.segment.seed,
            shot,
            &resolved.frame,
            &placement,
            particle_scale,
        )
        .into_iter()
        .enumerate()
        {
            anchors.push(super::geometry::ClusterAnchor {
                placement: piece,
                key: format!("{index}-{slot}"),
                source_line: index,
                particle_seed: format!("{}:{}:{}:{}", resolved.segment.seed, resolved.local_index, slot, piece.kind.seed_name()),
            });
        }
    }
    let refs: Vec<&super::geometry::ClusterAnchor> = anchors.iter().collect();
    let kept = select_visible_clusters(&refs, &visibility);
    kept.into_iter()
        .filter(|cluster| mounted.contains(&cluster.source_line))
        .map(|cluster| super::particle_model::ClusterAnchor {
            kind: cluster.placement.kind,
            position: cluster.placement.position,
            scale: cluster.placement.scale,
            stretch_y: cluster.placement.stretch_y,
            color_slot: f32::from(cluster.placement.color_slot),
            particle_seed: cluster.particle_seed.clone(),
            far: cluster.placement.far,
        })
        .collect()
}
#[cfg(test)]
mod tests {
    use super::*;
    use crate::styles::diorama::camera_path::DioramaVec;
    fn lines(count: usize) -> Vec<Line> {
        (0..count)
            .map(|i| Line {
                text: format!("line {i}"),
                start: i as f64 * 3.0,
                end: i as f64 * 3.0 + 2.5,
                ..Default::default()
            })
            .collect()
    }
    fn seeded_sequencer() -> Sequencer {
        let mut seq = Sequencer::new();
        seq.append("layout-test", lines(12), 0, DioramaVec::default());
        seq
    }
    #[test]
    fn mounted_window_is_forward_weighted() {
        let indices = resolve_mounted_indices(5, None, 12);
        assert_eq!(indices, vec![3, 4, 5, 6, 7, 8], "two behind, three ahead");
        // At the song start the window clamps to zero.
        let start = resolve_mounted_indices(0, None, 12);
        assert_eq!(start, vec![0, 1, 2, 3]);
    }
    #[test]
    fn transition_adds_the_outgoing_window() {
        let indices = resolve_mounted_indices(8, Some(1), 12);
        assert!(indices.contains(&0) && indices.contains(&1) && indices.contains(&2), "outgoing cluster mounted");
        assert!(indices.contains(&8), "live centre mounted");
    }
    #[test]
    fn visible_lines_stage_on_frames() {
        let seq = seeded_sequencer();
        let indices = resolve_mounted_indices(4, None, 12);
        let lines = build_visible_lines(&seq, &indices, 4, None, 1.0);
        assert_eq!(lines.len(), 6);
        for line in &lines {
            assert!(!line.outgoing, "no transition — nothing outgoing");
            // Position is finite and off the exact path anchor by the placement offset.
            assert!(line.position.iter().all(|c| c.is_finite()));
        }
    }
    #[test]
    fn outgoing_cluster_marks_membership() {
        let seq = seeded_sequencer();
        let indices = resolve_mounted_indices(8, Some(1), 12);
        let lines = build_visible_lines(&seq, &indices, 8, Some(1), 1.0);
        let outgoing_count = lines.iter().filter(|l| l.outgoing).count();
        assert!(outgoing_count >= 2, "the departing cluster is tagged");
        assert!(lines.iter().any(|l| !l.outgoing), "live lines stay current");
    }
}
