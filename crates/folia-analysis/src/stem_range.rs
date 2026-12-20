// The shared htdemucs segment grid, overlap-add arithmetic, and bounded in-memory segment cache.

use std::collections::HashMap;

use folia_core::StemSource;

use crate::htdemucs::{SEGMENT, Stems};

pub const STEM_SEGMENT: usize = SEGMENT;
pub const STEM_STRIDE: usize = SEGMENT - SEGMENT / 4;
pub const STEM_OVERLAP: usize = SEGMENT / 4;
pub const MAX_CACHE_BYTES: usize = 96 * 1024 * 1024;

/// Segment starts step by three quarters of a segment; the final segment is zero-padded by callers.
pub fn segment_starts(total: usize) -> Vec<usize> {
    segment_starts_with(total, STEM_SEGMENT)
}

pub fn segment_starts_with(total: usize, segment: usize) -> Vec<usize> {
    let stride = segment - segment / 4;
    let count = (total.max(1)).div_ceil(stride).max(1);
    let mut starts = Vec::with_capacity(count);
    for index in 0..count {
        let start = index * stride;
        if start >= total && index > 0 {
            break;
        }
        starts.push(start);
    }
    starts
}

/// The triangular overlap-add window of upstream htdemucs.cjs `buildWindow`.
pub fn segment_window() -> Vec<f32> {
    segment_window_with(STEM_SEGMENT)
}

pub fn segment_window_with(segment: usize) -> Vec<f32> {
    let overlap = segment / 4;
    let mut window = vec![1.0; segment];
    for index in 0..overlap {
        let ramp = index as f32 / (overlap - 1) as f32;
        window[index] = ramp;
        window[segment - 1 - index] = ramp;
    }
    window
}

/// The indices of segments that reach into `[from, to)`.
pub fn segments_over(total: usize, from: usize, to: usize) -> Vec<usize> {
    segment_starts(total)
        .iter()
        .copied()
        .enumerate()
        .filter_map(|(index, start)| (start < to && start + STEM_SEGMENT > from).then_some(index))
        .collect()
}

/// The decode span needed for `[from, to)`: first segment start through the last segment end.
pub fn range_span(total: usize, from: usize, to: usize) -> (usize, usize) {
    let starts = segment_starts(total);
    let indices = segments_over(total, from, to);
    let (Some(first), Some(last)) = (indices.first(), indices.last()) else { return (from, from) };
    (starts[*first], (starts[*last] + STEM_SEGMENT).min(total))
}

/// The first sample whole for a reader starting at segment `from`: where the segment before it ends.
pub fn whole_from(total: usize, from: usize) -> usize {
    if from == 0 {
        return 0;
    }
    let starts = segment_starts(total);
    total.min(starts[from.min(starts.len()) - 1] + STEM_SEGMENT)
}

/// The overlap-add denominator at `at`, in the same ascending contribution order and with the same
/// f32 rounding as upstream `weightAt`.
pub fn weight_at(at: usize, index: usize, starts: &[usize], window: &[f32]) -> f32 {
    let before = if index > 0 && at < starts[index - 1] + STEM_SEGMENT { window[at - starts[index - 1]] } else { 0.0 };
    before + window[at - starts[index]]
}

/// One raw model segment as stereo stems in upstream graph order.
#[derive(Debug, Clone)]
pub struct StemSegment {
    pub stems: [Stereo; 4],
}

#[derive(Debug, Clone)]
pub struct Stereo {
    pub left: Vec<f32>,
    pub right: Vec<f32>,
}

impl StemSegment {
    pub fn from_stems(stems: &Stems) -> Option<Self> {
        let mut out = Vec::with_capacity(4);
        for source in StemSource::ALL {
            let (left, right) = stems.stereo(source)?;
            out.push(Stereo { left: left.to_vec(), right: right.to_vec() });
        }
        let [drums, bass, other, vocals] = <[Stereo; 4]>::try_from(out).ok()?;
        Some(Self { stems: [drums, bass, other, vocals] })
    }

    pub fn bytes(&self) -> usize {
        self.stems.iter().map(|stem| (stem.left.len() + stem.right.len()) * size_of::<f32>()).sum()
    }

    pub fn drums_only(&self) -> Self {
        let drums = self.stems[0].clone();
        let silent = Stereo { left: Vec::new(), right: Vec::new() };
        Self { stems: [drums, silent.clone(), silent.clone(), silent] }
    }

    pub fn full(&self) -> bool {
        self.stems.iter().all(|stem| stem.left.len() == STEM_SEGMENT && stem.right.len() == STEM_SEGMENT)
    }
}

/// A byte-capped LRU of raw segments keyed by caller-supplied analysis key plus segment index.
/// No stem bytes are written to disk; future automix callers share this type through `want` ranges.
#[derive(Debug)]
pub struct StemSegmentCache {
    max_bytes: usize,
    bytes: usize,
    sequence: u64,
    entries: HashMap<(String, usize), Entry>,
    wanted: HashMap<String, Vec<WantedRange>>,
}

#[derive(Debug)]
struct Entry {
    segment: StemSegment,
    bytes: usize,
    total: usize,
    sequence: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct WantedRange {
    from: usize,
    to: usize,
    total: usize,
}

impl Default for StemSegmentCache {
    fn default() -> Self {
        Self::new(MAX_CACHE_BYTES)
    }
}

impl StemSegmentCache {
    pub fn new(max_bytes: usize) -> Self {
        Self { max_bytes, bytes: 0, sequence: 0, entries: HashMap::new(), wanted: HashMap::new() }
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn bytes(&self) -> usize {
        self.bytes
    }

    /// Counted range registration. Keeping counts separately matters for short tracks whose head
    /// and tail spans are identical: one forget must not release the other claimant.
    pub fn want_range(&mut self, key: &str, from: usize, to: usize, total: usize) {
        self.wanted.entry(key.to_owned()).or_default().push(WantedRange { from, to, total });
    }

    pub fn forget_range(&mut self, key: &str, from: usize, to: usize, total: usize) {
        let empty = if let Some(ranges) = self.wanted.get_mut(key) {
            if let Some(index) = ranges.iter().position(|range| *range == (WantedRange { from, to, total })) {
                ranges.remove(index);
            }
            ranges.is_empty()
        } else {
            false
        };
        if empty {
            self.wanted.remove(key);
        }
        for index in segments_over(total, from, to) {
            if self.in_wanted_range(key, index, total) {
                continue;
            }
            let id = (key.to_owned(), index);
            if let Some(entry) = self.entries.remove(&id) {
                self.bytes = self.bytes.saturating_sub(entry.bytes);
                if entry.segment.full() {
                    self.put(key, index, entry.segment.drums_only(), total);
                }
            }
        }
    }

    pub fn get(&mut self, key: &str, index: usize, total: usize) -> Option<&StemSegment> {
        let id = (key.to_owned(), index);
        let entry = self.entries.get_mut(&id)?;
        if entry.total != total {
            return None;
        }
        self.sequence += 1;
        entry.sequence = self.sequence;
        Some(&entry.segment)
    }

    pub fn put(&mut self, key: &str, index: usize, segment: StemSegment, total: usize) {
        let id = (key.to_owned(), index);
        if let Some(previous) = self.entries.remove(&id) {
            self.bytes = self.bytes.saturating_sub(previous.bytes);
        }
        self.sequence += 1;
        let bytes = segment.bytes();
        self.entries.insert(id, Entry { segment, bytes, total, sequence: self.sequence });
        self.bytes = self.bytes.saturating_add(bytes);
        while self.bytes > self.max_bytes {
            let Some(oldest) = self.entries.iter().min_by_key(|(_, entry)| entry.sequence).map(|(id, _)| id.clone())
            else {
                break;
            };
            if let Some(entry) = self.entries.remove(&oldest) {
                self.bytes = self.bytes.saturating_sub(entry.bytes);
            }
        }
    }

    pub fn drop_key(&mut self, key: &str) {
        let ids: Vec<_> = self.entries.keys().filter(|(entry_key, _)| entry_key == key).cloned().collect();
        for id in ids {
            if let Some(entry) = self.entries.remove(&id) {
                self.bytes = self.bytes.saturating_sub(entry.bytes);
            }
        }
        self.wanted.remove(key);
    }

    fn in_wanted_range(&self, key: &str, index: usize, total: usize) -> bool {
        self.wanted.get(key).is_some_and(|ranges| {
            ranges
                .iter()
                .any(|range| range.total == total && segments_over(total, range.from, range.to).contains(&index))
        })
    }
}

/// Samples per minute-long decode retained by the upstream stem mixer refuses tracks over twenty minutes.
pub const STEM_MIXER_MAX_SECONDS: usize = 20 * 60;
const TO_INT16: f32 = 32767.0 / 2.0;

/// Latest segment whose output is complete at sample `at`, matching upstream `segmentWholeAt`.
pub fn segment_whole_at(total: usize, at: usize) -> usize {
    let starts = segment_starts(total);
    let mut from = 0;
    for index in 1..starts.len() {
        if whole_from(total, index) <= at {
            from = index;
        } else {
            break;
        }
    }
    from
}

pub fn to_int16(samples: &[f32], from: usize, to: usize) -> Vec<i16> {
    (from..to)
        .map(|at| {
            let scaled = samples.get(at).copied().unwrap_or(0.0) * TO_INT16;
            // JavaScript Math.round rounds half values toward +infinity, unlike f32::round.
            let value = (scaled + 0.5).floor();
            value.clamp(-32767.0, 32767.0) as i16
        })
        .collect()
}

/// Packs one mixed interval in the exact channel order consumed by folia-player's realtime mixer:
/// original L/R, drums L/R, bass L/R, vocals L/R. `other` remains derived in the render path.
pub fn pack_chunk(
    generation: u64,
    original_left: &[f32],
    original_right: &[f32],
    segment: &StemSegment,
    stem_base: usize,
    from: usize,
    to: usize,
) -> Option<folia_core::StemChunk> {
    if !segment.full() || to <= from || from < stem_base || to > stem_base + STEM_SEGMENT {
        return None;
    }
    let segment_from = from - stem_base;
    let segment_to = to - stem_base;
    let mut data = Vec::with_capacity(8 * (to - from));
    data.extend(to_int16(original_left, from, to));
    data.extend(to_int16(original_right, from, to));
    for stem in [0usize, 1, 3] {
        data.extend(to_int16(&segment.stems[stem].left, segment_from, segment_to));
        data.extend(to_int16(&segment.stems[stem].right, segment_from, segment_to));
    }
    folia_core::StemChunk::new(generation, from, to, data)
}

/// Lays one stereo stem into `samples` with upstream ordering and divides the newly final prefix.
/// `samples` is whole-track storage for this foundation type; moving-window readers can be built on
/// the same arithmetic without changing contribution order.
pub fn lay_into_total(
    samples: &mut [f32],
    stem: &Stereo,
    index: usize,
    total: usize,
    starts: &[usize],
    window: &[f32],
    divided: &mut usize,
    channel: Option<bool>,
) -> usize {
    let start = starts[index];
    let count = stem.left.len().min(stem.right.len()).min(STEM_SEGMENT);
    for at in 0..count {
        let value = match channel {
            Some(false) => stem.left[at],
            Some(true) => stem.right[at],
            None => (stem.left[at] + stem.right[at]) * 0.5,
        };
        samples[start + at] += value * window[at];
    }
    if *divided > start {
        let len = samples.len();
        samples[..(*divided).min(len)].fill(0.0);
    }
    let final_at = if index + 1 < starts.len() { starts[index + 1] } else { total };
    for at in (*divided).max(start)..final_at.min(samples.len()) {
        samples[at] /= weight_at(at, index, starts, window).max(1e-8);
    }
    *divided = (*divided).max(final_at);
    final_at
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn starts_use_three_quarter_stride_and_cover_the_last_sample() {
        let starts = segment_starts_with(1000, 100);
        assert_eq!(starts, vec![0, 75, 150, 225, 300, 375, 450, 525, 600, 675, 750, 825, 900, 975]);
        assert_eq!(segment_starts_with(1, 100), vec![0]);
    }

    #[test]
    fn window_is_triangular_at_the_edges_and_flat_in_the_middle() {
        let window = segment_window_with(100);
        assert_eq!(window[0], 0.0);
        assert_eq!(window[24], 1.0);
        assert_eq!(window[50], 1.0);
        assert_eq!(window[99], 0.0);
    }

    #[test]
    fn overlapping_segments_have_unit_weight_where_complete() {
        let total = 350;
        let starts = segment_starts_with(total, 100);
        let window = segment_window_with(100);
        for at in 75..100 {
            let weight = weight_at(at, 1, &starts, &window);
            assert!((weight - 1.0).abs() < 1e-6, "{at}: {weight}");
        }
    }

    #[test]
    fn whole_from_is_where_the_previous_segment_ends() {
        assert_eq!(whole_from(1000, 0), 0);
        assert_eq!(whole_from(1000, 1), STEM_SEGMENT.min(1000));
    }

    #[test]
    fn cache_is_lru_and_byte_capped() {
        let stereo = Stereo { left: vec![0.0; 64], right: vec![0.0; 64] };
        let segment = StemSegment { stems: [stereo.clone(), stereo.clone(), stereo.clone(), stereo] };
        let mut cache = StemSegmentCache::new(segment.bytes() * 2);
        cache.put("a", 0, segment.clone(), 1000);
        cache.put("a", 1, segment.clone(), 1000);
        assert!(cache.get("a", 0, 1000).is_some());
        cache.put("a", 2, segment.clone(), 1000);
        assert!(cache.get("a", 1, 1000).is_none());
        assert!(cache.get("a", 0, 1000).is_some());
    }

    #[test]
    fn quantization_matches_plus_minus_two_full_scale() {
        assert_eq!(to_int16(&[2.0, -2.0, 1.0, -1.0], 0, 4), vec![32767, -32767, 16384, -16383]);
    }

    #[test]
    fn forget_range_shrinks_full_segments_to_drums() {
        let stereo = Stereo { left: vec![1.0; STEM_SEGMENT], right: vec![1.0; STEM_SEGMENT] };
        let segment = StemSegment { stems: [stereo.clone(), stereo.clone(), stereo.clone(), stereo] };
        let mut cache = StemSegmentCache::new(MAX_CACHE_BYTES);
        cache.put("a", 0, segment, STEM_SEGMENT);
        cache.forget_range("a", 0, 1, STEM_SEGMENT);
        let kept = cache.get("a", 0, STEM_SEGMENT).expect("drums kept");
        assert_eq!(kept.stems[0].left.len(), STEM_SEGMENT);
        assert!(kept.stems[1].left.is_empty());
    }
}
