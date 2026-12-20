// Port of dioramaSequencer.ts — the continuous-tunnel state machine. Every song (and every
// loop round) is a corridor SEGMENT at its own place in one shared world; transitions spawn
// the new segment at a deliberate offset and the camera flies the gap. Line indices are
// global across segments so the mounted window can straddle a graft joint — the outgoing
// scene receding into the fog behind while the incoming one emerges ahead. No overlay.

use folia_core::Line;

use super::camera_path::{DioramaFrame, DioramaVec, build_diorama_path, get_frame, translate_frames};

/// One song (or one loop-round) as a corridor grafted into the continuous tunnel.
pub struct CorridorSegment {
    /// Unique per (song, round) so the active segment can be identity-compared.
    pub key: String,
    pub seed: String,
    pub round: u32,
    pub lines: Vec<Line>,
    /// World-space frames, already grafted to continue from the previous segment's tail.
    pub frames: Vec<DioramaFrame>,
    /// Global index of this segment's local line 0.
    pub global_start: i64,
    /// Global index slots this segment occupies (>= 1 so instrumental songs advance).
    pub span: i64,
    /// World position of this segment's local line 0 — kept so a late lyric load rebuilds in place.
    pub placement_origin: DioramaVec,
    /// Bumped every time the segment's lyrics swap in place — caches derived from lines must read it.
    pub lines_epoch: u32,
}

pub struct Sequencer {
    /// Kept segments, oldest first, newest (active) last.
    pub segments: Vec<CorridorSegment>,
    /// Next free global index — monotonic.
    pub next_global_start: i64,
}

/// A resolved global line: which segment/local line it is, its world frame, its lyric.
pub struct ResolvedGlobal<'a> {
    pub segment: &'a CorridorSegment,
    pub local_index: usize,
    pub frame: DioramaFrame,
    pub line: Option<&'a Line>,
}

impl Sequencer {
    pub fn new() -> Self {
        Sequencer { segments: Vec::new(), next_global_start: 0 }
    }

    /// The active (newest) segment — the one currently playing.
    pub fn active(&self) -> Option<&CorridorSegment> {
        self.segments.last()
    }

    /// Append a song/round as a new segment placed at `placement_origin` and make it active.
    pub fn append(&mut self, seed: &str, lines: Vec<Line>, round: u32, placement_origin: DioramaVec) -> usize {
        let raw = build_diorama_path(lines.len(), seed);
        let frames = translate_frames(&raw, placement_origin);
        let span = (lines.len() as i64).max(1);
        let segment = CorridorSegment {
            key: format!("{seed}#{round}"),
            seed: seed.to_string(),
            round,
            lines,
            frames,
            global_start: self.next_global_start,
            span,
            placement_origin,
            lines_epoch: 0,
        };
        self.segments.push(segment);
        self.next_global_start += span;
        self.segments.len() - 1
    }

    /// Rebuild the ACTIVE segment's lines/frames in place at the same world origin — a late
    /// lyric load keeps the corridor's identity and place; only its geometry catches up.
    pub fn update_active_lines(&mut self, lines: Vec<Line>) {
        let Some(seg) = self.segments.last_mut() else { return };
        let raw = build_diorama_path(lines.len(), &seg.seed.clone());
        let span = (lines.len() as i64).max(1);
        self.next_global_start += span - seg.span;
        seg.lines = lines;
        seg.frames = translate_frames(&raw, seg.placement_origin);
        seg.span = span;
        seg.lines_epoch += 1;
    }

    /// Exclusive upper bound of the global index space.
    pub fn total_global_lines(&self) -> i64 {
        self.next_global_start
    }

    /// Resolve a global index to its segment/local line/world frame/lyric.
    pub fn resolve(&self, global_index: i64) -> Option<ResolvedGlobal<'_>> {
        for segment in &self.segments {
            let local = global_index - segment.global_start;
            if local >= 0 && local < segment.span {
                return Some(ResolvedGlobal {
                    segment,
                    local_index: local as usize,
                    frame: get_frame(&segment.frames, local),
                    line: segment.lines.get(local as usize),
                });
            }
        }
        None
    }

    /// Drop segments lying entirely behind `keep_from_global` — the camera has flown past.
    pub fn prune(&mut self, keep_from_global: i64) {
        if self.segments.len() <= 1 {
            return;
        }
        self.segments.retain(|segment| segment.global_start + segment.span - 1 >= keep_from_global);
    }
}

impl Default for Sequencer {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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

    #[test]
    fn segments_chain_globally() {
        let mut seq = Sequencer::new();
        seq.append("song-a", lines(4), 0, DioramaVec::default());
        seq.append("song-b", lines(3), 0, DioramaVec { x: 46.0, y: 0.0, z: 0.0 });
        assert_eq!(seq.total_global_lines(), 7);
        let resolved = seq.resolve(5).expect("global 5 resolves");
        assert_eq!(resolved.segment.seed, "song-b");
        assert_eq!(resolved.local_index, 1);
        assert!(seq.resolve(7).is_none(), "past the end");
    }

    #[test]
    fn empty_song_still_advances() {
        let mut seq = Sequencer::new();
        seq.append("instrumental", vec![], 0, DioramaVec::default());
        assert_eq!(seq.total_global_lines(), 1, "lyric-less songs occupy real space");
    }

    #[test]
    fn late_lyrics_rebuild_in_place() {
        let mut seq = Sequencer::new();
        seq.append("song", vec![], 0, DioramaVec::default());
        let origin = seq.active().unwrap().frames[0].position;
        seq.update_active_lines(lines(5));
        let active = seq.active().unwrap();
        assert_eq!(active.lines.len(), 5);
        assert_eq!(active.lines_epoch, 1);
        assert_eq!(active.frames[0].position.x, origin.x, "same world spot");
        assert_eq!(seq.total_global_lines(), 5);
    }

    #[test]
    fn prune_keeps_the_active_segment() {
        let mut seq = Sequencer::new();
        seq.append("a", lines(2), 0, DioramaVec::default());
        seq.append("b", lines(2), 0, DioramaVec::default());
        seq.append("c", lines(2), 0, DioramaVec::default());
        seq.prune(3);
        assert!(seq.segments.iter().any(|s| s.seed == "c"), "active kept");
        assert!(seq.segments.len() < 3, "old segments dropped");
    }
}
