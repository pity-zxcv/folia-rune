// Shared explicit-content filtering decisions for lists, queues and autoplay.

use crate::Track;

/// Keeps every track when `hide` is off, otherwise only tracks not marked explicit.
pub fn filter_tracks(tracks: Vec<Track>, hide: bool) -> Vec<Track> {
    if hide { tracks.into_iter().filter(|track| !track.explicit).collect() } else { tracks }
}

/// Filters a replacement queue while preserving the intended selection as closely as possible.
/// A selected explicit row chooses the next visible row, or the last visible row before it.
/// `None` means nothing visible remains and the queue should not be replaced.
pub fn play_selection(tracks: Vec<Track>, index: usize, hide: bool) -> Option<(Vec<Track>, usize)> {
    if !hide {
        return (index < tracks.len()).then_some((tracks, index));
    }
    let mut kept = Vec::new();
    let mut selected = None;
    let mut fallback = None;
    for (old, track) in tracks.into_iter().enumerate() {
        if track.explicit {
            continue;
        }
        let new = kept.len();
        if old <= index {
            fallback = Some(new);
        }
        if old >= index && selected.is_none() {
            selected = Some(new);
        }
        kept.push(track);
    }
    let index = selected.or(fallback)?;
    Some((kept, index))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn track(id: i64, explicit: bool) -> Track {
        Track { id, explicit, ..Track::default() }
    }

    #[test]
    fn filtering_removes_only_explicit_tracks() {
        let tracks = vec![track(1, false), track(2, true), track(3, false)];
        let kept = filter_tracks(tracks, true);
        assert_eq!(kept.iter().map(|track| track.id).collect::<Vec<_>>(), [1, 3]);
    }

    #[test]
    fn selection_follows_the_next_visible_track() {
        let tracks = vec![track(1, true), track(2, true), track(3, false), track(4, false)];
        let (kept, index) = play_selection(tracks, 1, true).unwrap();
        assert_eq!(kept[index].id, 3);
    }

    #[test]
    fn selection_falls_back_to_the_previous_visible_track() {
        let tracks = vec![track(1, false), track(2, true)];
        let (kept, index) = play_selection(tracks, 1, true).unwrap();
        assert_eq!(kept[index].id, 1);
    }

    #[test]
    fn all_explicit_has_no_playable_selection() {
        assert_eq!(play_selection(vec![track(1, true)], 0, true), None);
    }
}
