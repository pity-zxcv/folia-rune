// The deterministic chat script, ported from `cappellaMessages.ts` and `cappellaMessageLayout.ts`:
// same song, same conversation — senders, sides, interlude and reaction emojis.

use folia_core::Line;
use folia_lyrics::{RenderHints, Reveal, Transition, active_line};

use super::intensity::Config as IntensityConfig;
use super::senders::{Sender, Side, agent_resolver};
use super::{AVATAR_GRID_SIZE, LEFT_AVATAR_INDICES, RIGHT_AVATAR_INDEX, SHORT_LINE_CHAR_LIMIT, SeedPart, seeded};

/// `CappellaMessage`: one row of the conversation.
#[derive(Debug, Clone, PartialEq)]
pub enum Message {
    /// The song title, always first, always on the right.
    Title { text: String, avatar_index: usize },
    /// A lyric line bubble.
    Lyric { line_index: usize, sender: Sender },
    /// An emoji reaction image. `emo_index` selects within the active pack;
    /// activation times gate when it joins and how long it counts as active.
    Emo { line_index: usize, sender: Sender, emo_index: usize, activation_start: f64, activation_end: f64 },
}

impl Message {
    /// The line a message carries, for indexing back into the song.
    pub fn line_index(&self) -> Option<usize> {
        match self {
            Message::Title { .. } => None,
            Message::Lyric { line_index, .. } | Message::Emo { line_index, .. } => Some(*line_index),
        }
    }
}

/// The original's `getTimedMessageState` result.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TimedState {
    pub is_active: bool,
    pub is_passed: bool,
}

/// `getTimedMessageState`: emojis run on their activation window, lyrics on the singing line.
pub fn timed_state(message: &Message, time: f64, current_line_index: Option<usize>) -> TimedState {
    match message {
        Message::Emo { activation_start, activation_end, .. } => TimedState {
            is_active: time >= *activation_start && time < *activation_end,
            is_passed: time >= *activation_end,
        },
        Message::Lyric { line_index, .. } => TimedState {
            is_active: Some(*line_index) == current_line_index,
            is_passed: current_line_index.is_some_and(|current| *line_index < current),
        },
        Message::Title { .. } => TimedState { is_active: false, is_passed: false },
    }
}

/// `getVisibleLineIndexAtTime`: the last line whose start the time has passed.
pub fn visible_line_index_at(lines: &[Line], time: f64) -> Option<usize> {
    lines.iter().rposition(|line| time >= line.start)
}

/// The host's `currentLineIndex` (`findLatestActiveLineIndex`): the latest line whose
/// render window contains the time, or `None` in a gap between lines.
pub fn current_line_index_at(lines: &[Line], time: f64) -> Option<usize> {
    active_line(lines, time)
}

/// Compact characters, the original's `countCompactChars`: code points minus whitespace.
fn compact_chars(text: &str) -> usize {
    text.chars().filter(|c| !c.is_whitespace()).count()
}

/// `pickStableEmoImage` reduced to an index: the renderer resolves it against the pack.
fn pick_stable_emo_index(pool_len: usize, parts: &[SeedPart<'_>]) -> usize {
    if pool_len == 0 {
        return 0;
    }
    (seeded(parts) * pool_len as f64) as usize % pool_len
}

/// `getEffectiveRenderEndTime`: the line's own render end, capped by the next line's start.
fn effective_render_end(line: &Line, next: Option<&Line>) -> f64 {
    RenderHints::of(line).render_end.min(next.map_or(f64::INFINITY, |line| line.start))
}

/// Whether the original's `renderHints?.timingClass === 'normal'` holds: both dimensions normal.
fn is_normal_timing(line: &Line) -> bool {
    let hints = RenderHints::of(line);
    hints.transition == Transition::Normal && hints.reveal == Reveal::Normal
}

/// The original's `buildCappellaMessages`.
///
/// - `lines`: the song's parsed lines.
/// - `title`: the song title (already fallback-resolved).
/// - `config`: the intensity config in effect.
/// - `show_emo`: `tuning.showEmoMessages && pool non-empty` resolved by the caller.
/// - `pool_len`: number of images in the active emo pack (0 disables emo messages).
/// - `force_preview_emo`: the style picker's `isPreviewMode`.
pub fn build_messages(
    lines: &[Line],
    title: &str,
    config: &IntensityConfig,
    show_emo: bool,
    pool_len: usize,
    force_preview_emo: bool,
) -> Vec<Message> {
    let grid_last = AVATAR_GRID_SIZE * AVATAR_GRID_SIZE - 1;
    let mut messages = vec![Message::Title { text: title.to_string(), avatar_index: grid_last }];
    let show_emo = show_emo && pool_len > 0;

    if lines.is_empty() {
        if show_emo {
            let index = pick_stable_emo_index(
                pool_len,
                &[
                    SeedPart::Text("no-lyrics"),
                    SeedPart::Text(title),
                    SeedPart::Index(config.sequencing.force_right_every_lines),
                ],
            );
            messages.push(Message::Emo {
                line_index: 0,
                sender: Sender { side: Side::Right, avatar_index: grid_last },
                emo_index: index,
                activation_start: 0.0,
                activation_end: 999999.0,
            });
        }
        return messages;
    }

    let sequencing = &config.sequencing;
    let mut side_cursor = 0usize;
    let mut next_left_avatar_cursor = 0usize;
    let mut last_lyric_sender: Option<Sender> = None;
    let mut lyrics_since_random_emo = usize::MAX;
    let mut random_emo_count = 0usize;
    let random_emo_cap = (lines.len() as f64 * sequencing.max_random_emo_ratio) as usize;
    let resolver = agent_resolver(lines, RIGHT_AVATAR_INDEX, LEFT_AVATAR_INDICES.len());

    for (line_index, line) in lines.iter().enumerate() {
        let next_line = lines.get(line_index + 1);
        let is_short_line = compact_chars(&line.text) <= SHORT_LINE_CHAR_LIMIT;
        let agent_sender = resolver.as_ref().and_then(|resolver| resolver.resolve(line));
        let force_right = agent_sender.is_none() && (line_index + 1) % sequencing.force_right_every_lines == 0;
        let carry_sender = agent_sender.is_none()
            && is_short_line
            && last_lyric_sender.is_some()
            && seeded(&[SeedPart::Text("carry"), SeedPart::Number(line.start), SeedPart::Index(line_index)])
                <= sequencing.short_line_carry_chance;
        let base_side = sequencing.side_sequence[side_cursor % sequencing.side_sequence.len()];
        let flip_side = !force_right
            && seeded(&[SeedPart::Text("flip"), SeedPart::Number(line.start), SeedPart::Index(line_index)])
                < sequencing.side_flip_chance;
        let resolved_side = if flip_side { base_side.flipped() } else { base_side };

        let sender = if let Some(agent) = agent_sender {
            agent
        } else if force_right {
            Sender { side: Side::Right, avatar_index: RIGHT_AVATAR_INDEX }
        } else if carry_sender {
            last_lyric_sender.expect("carry_sender implies a previous sender")
        } else {
            Sender {
                side: resolved_side,
                avatar_index: if resolved_side == Side::Left { next_left_avatar_cursor } else { RIGHT_AVATAR_INDEX },
            }
        };

        let is_interlude = line.is_interlude();
        let render_end = effective_render_end(line, next_line);
        if is_interlude && show_emo {
            let emo_index = pick_stable_emo_index(
                pool_len,
                &[SeedPart::Text("interlude"), SeedPart::Number(line.start), SeedPart::Index(line_index)],
            );
            messages.push(Message::Emo {
                line_index,
                sender,
                emo_index,
                activation_start: line.start,
                activation_end: (line.start + 0.12).max(render_end),
            });
        } else {
            messages.push(Message::Lyric { line_index, sender });
        }
        lyrics_since_random_emo = lyrics_since_random_emo.saturating_add(1);

        let can_append_random_emo = !is_interlude
            && show_emo
            && sequencing.random_emo_chance > 0.0
            && random_emo_count < random_emo_cap
            && lyrics_since_random_emo >= sequencing.min_lines_between_random_emos
            && is_normal_timing(line);

        if can_append_random_emo {
            let score = seeded(&[
                SeedPart::Text("random-emo"),
                SeedPart::Number(line.start),
                SeedPart::Number(line.end),
                SeedPart::Index(line_index),
                SeedPart::Number(sequencing.random_emo_chance),
            ]);
            if score < sequencing.random_emo_chance {
                let side_key = match sender.side {
                    Side::Left => "left",
                    Side::Right => "right",
                };
                let emo_index = pick_stable_emo_index(
                    pool_len,
                    &[
                        SeedPart::Text("reaction"),
                        SeedPart::Number(line.start),
                        SeedPart::Number(line.end),
                        SeedPart::Index(line_index),
                        SeedPart::Text(side_key),
                    ],
                );
                messages.push(Message::Emo {
                    line_index,
                    sender,
                    emo_index,
                    activation_start: line.end,
                    activation_end: (line.end + 0.08).max(render_end),
                });
                random_emo_count += 1;
                lyrics_since_random_emo = 0;
            }
        }

        if agent_sender.is_some() {
            last_lyric_sender = Some(sender);
        } else if force_right {
            side_cursor = 0;
            last_lyric_sender = None;
        } else if !carry_sender {
            if sender.side == Side::Left {
                next_left_avatar_cursor += 1;
            }
            side_cursor += 1;
            last_lyric_sender = Some(sender);
        } else {
            last_lyric_sender = Some(sender);
        }
    }

    if force_preview_emo && show_emo && !messages.iter().any(|message| matches!(message, Message::Emo { .. })) {
        let emo_index = pick_stable_emo_index(
            pool_len,
            &[SeedPart::Text("preview-emo"), SeedPart::Text(title), SeedPart::Index(lines.len())],
        );
        messages.insert(
            1,
            Message::Emo {
                line_index: usize::MAX,
                sender: Sender { side: Side::Right, avatar_index: RIGHT_AVATAR_INDEX },
                emo_index,
                activation_start: 0.0,
                activation_end: f64::INFINITY,
            },
        );
    }

    messages
}

#[cfg(test)]
mod tests {
    use super::*;

    fn line(start: f64, end: f64) -> Line {
        Line { start, end, text: "lyric".to_owned(), ..Line::default() }
    }

    #[test]
    fn lyric_state_neutral_in_the_gap_before_the_next_line() {
        let lines = vec![line(0.0, 1.0), line(5.0, 6.0)];
        let message = Message::Lyric { line_index: 0, sender: Sender { side: Side::Left, avatar_index: 0 } };

        assert_eq!(visible_line_index_at(&lines, 2.0), Some(0));
        assert_eq!(current_line_index_at(&lines, 2.0), None);
        assert_eq!(
            timed_state(&message, 2.0, current_line_index_at(&lines, 2.0)),
            TimedState { is_active: false, is_passed: false }
        );

        assert_eq!(current_line_index_at(&lines, 5.0), Some(1));
        assert_eq!(
            timed_state(&message, 5.0, current_line_index_at(&lines, 5.0)),
            TimedState { is_active: false, is_passed: true }
        );
    }
}
