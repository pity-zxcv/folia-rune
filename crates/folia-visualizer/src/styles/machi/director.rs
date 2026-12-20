// Port of machi/engine/director.ts — the town's direction, pure functions shared by all three
// scenes: which line the lyric board shows (or the title card), what the ticker writes, the
// chorus weight, the lightning at chorus starts, the sign flicker schedule, the audio
// envelope. Board, chorus and lightning follow song time (seeks line up); flicker follows the
// ambient clock.

use crate::seed_hash::{hash_seed, hash01};
use folia_core::Line;
use folia_lyrics::RenderHints;

/// What the board shows: the current line or the title card.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum BoardTarget {
    Line(usize),
    Card,
}

/// After a line finishes, the board holds it this long before falling back to the card.
const BOARD_HOLD_SECONDS: f64 = 2.6;
/// The board lights slightly ahead of the line so the flip animation lands on the first syllable.
const BOARD_LEAD_SECONDS: f64 = 0.12;

/// The board at `time`: the line being sung or just finished; the title card in interludes,
/// before the first line, and in long gaps.
pub fn resolve_board_target(lines: &[Line], time: f64) -> BoardTarget {
    let mut index: i64 = -1;
    for (i, line) in lines.iter().enumerate() {
        if line.start <= time + BOARD_LEAD_SECONDS {
            index = i as i64;
        } else {
            break;
        }
    }
    if index < 0 {
        return BoardTarget::Card;
    }
    let index = index as usize;
    let line = &lines[index];
    if line.is_interlude() || line.text.trim().is_empty() {
        return BoardTarget::Card;
    }
    let next = lines.get(index + 1);
    let hold = RenderHints::of(line).render_end + BOARD_HOLD_SECONDS;
    if time > hold && next.map(|n| n.start - BOARD_LEAD_SECONDS > time).unwrap_or(true) {
        return BoardTarget::Card;
    }
    BoardTarget::Line(index)
}

pub fn is_chorus_line(line: Option<&Line>) -> bool {
    let Some(line) = line else { return false };
    line.is_chorus
        || line
            .song_part
            .as_deref()
            .map(|part| {
                let lower = part.to_lowercase();
                lower.contains("chorus") || part.contains("副歌")
            })
            .unwrap_or(false)
}

/// The chorus weight: 1 while a chorus line is sung (or just finished with the next line still
/// chorus). The runtime smooths it further.
pub fn resolve_chorus(lines: &[Line], target: BoardTarget) -> f64 {
    match target {
        BoardTarget::Line(index) if is_chorus_line(lines.get(index)) => 1.0,
        _ => 0.0,
    }
}

/// Sign flicker: every 6.5 seconds a window, the hash decides whether this window hosts a
/// quick triple-dip; returns a brightness multiplier 0.5..1. Upstream's seed is `string |
/// number` interpolated raw into the key — pass the seed text itself, never a pre-hash.
pub fn resolve_flicker(time: f64, seed: &str, rate: f64) -> f64 {
    let window = 6.5 / rate.max(0.3);
    let index = (time / window).floor() as u32;
    let key = hash_seed(&format!("flicker:{seed}"));
    if hash01(key, index, 0x51) > 0.42 {
        return 1.0;
    }
    let offset = hash01(key, index, 0x7a) * (window - 0.6);
    let local = time - index as f64 * window - offset;
    if !(0.0..=0.46).contains(&local) {
        return 1.0;
    }
    // Three dips, each shorter and shallower.
    for (from, to, depth) in [(0.0, 0.07, 0.5), (0.15, 0.2, 0.68), (0.32, 0.36, 0.8)] {
        if local >= from && local <= to {
            return depth;
        }
    }
    1.0
}

/// The audio envelope: values above 1 normalize as 0..255 (the main player), otherwise
/// treated as 0..1 (previews, OBS); attack fast, release slow.
pub struct AudioFollower {
    pub value: f64,
    byte_scale: bool,
}

impl AudioFollower {
    pub fn new() -> Self {
        AudioFollower { value: 0.0, byte_scale: false }
    }

    pub fn step(&mut self, raw: f64, delta_seconds: f64) -> f64 {
        self.step_tuned(raw, delta_seconds, 0.06, 0.25)
    }

    pub fn step_tuned(&mut self, raw: f64, delta_seconds: f64, attack: f64, release: f64) -> f64 {
        if raw > 1.0001 {
            self.byte_scale = true;
        }
        let target = (if self.byte_scale { raw / 255.0 } else { raw }).clamp(0.0, 1.0);
        let tau = if target > self.value { attack } else { release };
        let k = if delta_seconds <= 0.0 { 0.0 } else { 1.0 - (-delta_seconds / tau).exp() };
        self.value += (target - self.value) * k;
        self.value
    }
}

/// The start of every chorus section (adjacent chorus lines count as one).
pub fn build_lightning_times(lines: &[Line]) -> Vec<f64> {
    lines
        .iter()
        .enumerate()
        .filter(|(index, line)| is_chorus_line(Some(line)) && !is_chorus_line(index.checked_sub(1).map(|i| &lines[i])))
        .map(|(_, line)| line.start)
        .collect()
}

/// Lightning brightness 0..1: two flashes, the second weaker, decaying within a second.
pub fn resolve_lightning(times: &[f64], time: f64) -> f64 {
    let mut since = f64::INFINITY;
    for flash_time in times.iter().rev() {
        if *flash_time <= time {
            since = time - *flash_time;
            break;
        }
    }
    if since > 1.2 {
        return 0.0;
    }
    let flash = |at: f64, width: f64, height: f64| height * (-((since - at).powi(2)) / (width * width)).exp();
    (flash(0.04, 0.05, 1.0) + flash(0.24, 0.06, 0.7) + 0.25 * (-since * 3.5).exp()).min(1.0)
}

/// What the ticker writes: the next line; failing that, the current line's translation; on
/// the title card, the title and artist.
pub fn resolve_ticker_text(target: BoardTarget, lines: &[Line], title: &str, artist: &str) -> String {
    if target == BoardTarget::Card {
        return if artist.is_empty() {
            format!("♪ {title}   ◆   OPEN 24H   ◆")
        } else {
            format!("♪ {title} — {artist}   ◆   OPEN 24H   ◆")
        };
    }
    let BoardTarget::Line(index) = target else { unreachable!() };
    let next = lines[index + 1..].iter().find(|line| !line.text.trim().is_empty());
    let current = &lines[index];
    let mut parts: Vec<String> = Vec::new();
    if let Some(next) = next {
        parts.push(format!("NEXT ▸ {}", next.text));
    }
    if let Some(translation) = current.translation.as_deref().filter(|t| !t.is_empty()) {
        parts.push(format!("◆ {translation}"));
    }
    if parts.is_empty() { format!("♪ {title}   ◆   ") } else { format!("{}   ", parts.join("   ")) }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn line(text: &str, start: f64, end: f64) -> Line {
        Line { text: text.to_string(), start, end, ..Default::default() }
    }

    #[test]
    fn board_shows_the_sung_line() {
        let lines = vec![line("one", 2.0, 5.0), line("two", 6.0, 9.0)];
        assert_eq!(resolve_board_target(&lines, 0.0), BoardTarget::Card, "before the first line");
        assert_eq!(resolve_board_target(&lines, 3.0), BoardTarget::Line(0));
        assert_eq!(resolve_board_target(&lines, 7.0), BoardTarget::Line(1));
    }

    #[test]
    fn board_holds_then_falls_back_to_the_card() {
        let lines = vec![line("one", 2.0, 5.0), line("two", 20.0, 23.0)];
        // Just after the line: still held.
        assert_eq!(resolve_board_target(&lines, 6.0), BoardTarget::Line(0));
        // Past the hold window with the next line far away: the card.
        assert_eq!(resolve_board_target(&lines, 12.0), BoardTarget::Card);
    }

    #[test]
    fn interlude_lines_show_the_card() {
        // Empty-text lines are interludes for the board's purposes.
        let empty = line("", 4.0, 10.0);
        assert_eq!(resolve_board_target(&[empty], 5.0), BoardTarget::Card);
    }

    #[test]
    fn chorus_detection() {
        let mut chorus = line("hook", 0.0, 3.0);
        chorus.is_chorus = true;
        let verse = line("verse", 4.0, 7.0);
        let lines = vec![chorus, verse];
        assert_eq!(resolve_chorus(&lines, BoardTarget::Line(0)), 1.0);
        assert_eq!(resolve_chorus(&lines, BoardTarget::Line(1)), 0.0);
        assert_eq!(resolve_chorus(&lines, BoardTarget::Card), 0.0);
        // Lightning fires at the chorus start only.
        assert_eq!(build_lightning_times(&lines), vec![0.0]);
    }

    #[test]
    fn lightning_flashes_twice_then_decays() {
        let times = vec![10.0];
        assert_eq!(resolve_lightning(&times, 5.0), 0.0, "before the chorus");
        let peak = resolve_lightning(&times, 10.04);
        assert!(peak > 0.8, "first flash peaks: {peak}");
        let second = resolve_lightning(&times, 10.24);
        assert!(second > 0.3, "second flash present");
        assert_eq!(resolve_lightning(&times, 12.0), 0.0, "done within a second or so");
    }

    #[test]
    fn flicker_is_deterministic_and_bounded() {
        assert_eq!(resolve_flicker(13.7, "42", 1.0), resolve_flicker(13.7, "42", 1.0));
        for tick in 0..200 {
            let value = resolve_flicker(tick as f64 * 0.1, "7", 1.0);
            assert!((0.5..=1.0).contains(&value), "bounded: {value}");
        }
        // Some window somewhere flickers for some seed.
        let dips = (0..500).filter(|t| resolve_flicker(*t as f64 * 0.1, "3", 1.0) < 1.0).count();
        assert!(dips > 0, "flicker happens");
    }

    #[test]
    fn audio_follower_attacks_fast_releases_slow() {
        let mut follower = AudioFollower::new();
        follower.step(1.0, 0.05);
        let attacked = follower.value;
        follower.step(0.0, 0.05);
        let released_once = follower.value;
        assert!(attacked > 0.3, "fast attack: {attacked}");
        assert!(released_once > attacked * 0.5, "slow release: {released_once}");
        // Byte scale: 128/255 ≈ 0.5.
        let mut byte = AudioFollower::new();
        for _ in 0..200 {
            byte.step(128.0, 0.05);
        }
        assert!((byte.value - 0.5).abs() < 0.05, "byte input normalizes: {}", byte.value);
    }

    #[test]
    fn ticker_prefers_the_next_line() {
        let mut current = line("now", 0.0, 3.0);
        current.translation = Some("現在".into());
        let lines = vec![current, line("next up", 4.0, 7.0)];
        let text = resolve_ticker_text(BoardTarget::Line(0), &lines, "Title", "Artist");
        assert!(text.contains("NEXT ▸ next up"), "next line leads: {text}");
        assert!(text.contains("◆ 現在"), "translation follows");
        // Card: title and artist.
        let card = resolve_ticker_text(BoardTarget::Card, &lines, "Title", "Artist");
        assert!(card.contains("Title — Artist") && card.contains("OPEN 24H"));
    }
}
