// Original hanabi/credits.ts: the pure-data half of the credits card — after the last line is
// sung, a launch trail rises from the bottom edge and a great golden kamuro blooms above the
// title, senrin shells following on both flanks and a double willow-ring finale; the title is
// a "lyric line" of its own, glyphs popping one by one over a colour band (the same text
// engine), artist below and album above fading in slowly. Everything is a function of the
// time since the credits started.

use super::catalog::burst_preset;
use super::collage_plan::{
    CANDY, CollageItem, CollagePlan, HANABI_FALLBACK_ICON, ICON_INKS, StickerShape, StripStyle, Timed,
};
use super::types::{BurstEvent, BurstKind, LaunchEvent};
use folia_core::{Line, Word};

fn smooth(value: f64) -> f64 {
    let t = value.clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// The great bloom / the title's first glyph sung (credits-local time).
pub const BLOOM_AT: f64 = 1.1;
pub const TITLE_START: f64 = 1.45;
const TITLE_STEP: f64 = 0.12;
const TITLE_SPAN: f64 = 2.0;

/// Lyrics fade over 1.2s; the card fades in from 0.3 over 0.8s.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CreditsFrame {
    pub active: bool,
    pub lyric_alpha: f64,
    pub lyric_blur: f64,
    pub poster_alpha: f64,
    pub poster_offset_y: f64,
    pub poster_scale: f64,
}

pub fn resolve_credits_frame(time: f64, final_end_time: f64) -> CreditsFrame {
    let elapsed = time - final_end_time;
    if elapsed <= 0.0 {
        return CreditsFrame {
            active: false,
            lyric_alpha: 1.0,
            lyric_blur: 0.0,
            poster_alpha: 0.0,
            poster_offset_y: 0.0,
            poster_scale: 1.0,
        };
    }
    let exit = smooth(elapsed / 1.2);
    CreditsFrame {
        active: true,
        lyric_alpha: 1.0 - exit,
        lyric_blur: exit * 6.0,
        poster_alpha: smooth((elapsed - 0.3) / 0.8),
        poster_offset_y: 0.0,
        poster_scale: 1.0,
    }
}

/// The title as a "lyric line": each glyph sung in turn.
pub fn title_line(title: &str) -> Line {
    let graphemes = folia_lyrics::graphemes(title);
    let count = graphemes.len().max(1);
    let step = TITLE_STEP.min(TITLE_SPAN / count as f64);
    let words: Vec<Word> = graphemes
        .iter()
        .enumerate()
        .map(|(i, range)| Word {
            text: title[range.clone()].to_string(),
            start: TITLE_START + i as f64 * step,
            end: TITLE_START + (i + 1) as f64 * step,
            syllables: None,
        })
        .collect();
    Line {
        words,
        start: TITLE_START,
        end: TITLE_START + step * count as f64 + 0.4,
        text: title.to_string(),
        translation: None,
        romanization: None,
        alternate_texts: None,
        word_segments: None,
        auto_word_segments: None,
        song_part: None,
        block_index: None,
        agent_id: None,
        background_vocals: Vec::new(),
        is_chorus: false,
    }
}

/// The credits collage arrangement in screen coordinates. Unlike the lyric-shot collage this
/// is deterministic rather than seeded: the original card pins every strip, sticker and balloon
/// directly from the frame size, candy-table positions and credits-local time. `exit_at` stays
/// at the original's effectively-forever sentinel because the card never leaves once shown.
pub fn credits_collage_plan(width: f64, height: f64, icons: &[String]) -> CollagePlan {
    let unit = width.min(height);
    let stay = Timed { at: 0.0, exit_at: 1e6, exit_duration: 1.0 };
    let band = |style: StripStyle, y: f64, rotation: f64, color: u32, at: f64, from: i32| CollageItem::Strip {
        style,
        x: width / 2.0,
        y,
        length: width.hypot(height) * 1.25,
        thickness: 18.0f64.max(unit * if style == StripStyle::Film { 0.075 } else { 0.06 }),
        rotation,
        color,
        speed: from as f64 * unit * if style == StripStyle::Film { 0.12 } else { 0.05 },
        from,
        timed: Timed { at, ..stay },
    };
    let mut items = vec![
        band(StripStyle::Film, height * 0.85, 0.06, CANDY[0], TITLE_START + 0.4, -1),
        band(StripStyle::Lace, height * 0.13, -0.05, CANDY[3], TITLE_START + 0.7, 1),
        CollageItem::Pop {
            x: width * 0.72,
            y: height * 0.22,
            icon: icons.first().cloned().unwrap_or_else(|| HANABI_FALLBACK_ICON.to_owned()),
            color: ICON_INKS[0],
            size: unit * 0.12,
            rotation: 0.16,
            at: BLOOM_AT + 0.04,
            duration: 1.4,
        },
    ];
    let shapes = [StickerShape::Heart, StickerShape::Star, StickerShape::Ribbon, StickerShape::Sparkle];
    for (k, shape) in shapes.iter().copied().enumerate() {
        items.push(CollageItem::Sticker {
            shape,
            x: width / 2.0 + if k == 0 || k == 3 { -1.0 } else { 1.0 } * (width * 0.38).min(unit * 0.62),
            y: height * 0.5 + if k < 2 { -1.0 } else { 1.0 } * unit * 0.1,
            size: unit * 0.08,
            rotation: if k % 2 == 0 { -1.0 } else { 1.0 } * 0.25,
            color: CANDY[(k + 3) % CANDY.len()],
            label: None,
            front: true,
            timed: Timed { at: TITLE_START + 0.5 + k as f64 * 0.12, ..stay },
        });
    }
    for k in 0..6usize {
        items.push(CollageItem::Floater {
            shape: shapes[k % shapes.len()],
            x: width * (0.12 + ((k as f64 * 0.37) % 1.0) * 0.76),
            y: height * 1.08,
            rise: height * 1.3,
            size: unit * (0.05 + (k % 3) as f64 * 0.012),
            color: CANDY[k % CANDY.len()],
            at: 2.4 + k as f64 * 0.9,
            duration: 4.2,
            sway: unit * 0.03,
        });
    }
    CollagePlan { recipe: None, items }
}

/// The credits collage clock: once the first full balloon cycle has played, wrap it into the
/// original's repeating 5.6-second window so a card parked at the end of the song keeps moving.
pub fn credits_collage_time(time: f64) -> f64 {
    let time = time.max(0.0);
    if time < 8.0 { time } else { 2.4 + ((time - 2.4) % 5.6) }
}

/// The credits firework plan (frame-fraction positions scaled by the caller's frame).
pub fn credits_events(width: f64, height: f64, glow: u32) -> (Vec<BurstEvent>, Vec<LaunchEvent>) {
    let mut crown = burst_preset(BurstKind::Kamuro, vec![0, 1, 3]);
    crown.count = 150;
    crown.radius = 0.46;
    crown.duration = 4.2;
    let bursts: Vec<BurstEvent> = vec![
        BurstEvent {
            x: width * 0.5,
            y: height * 0.34,
            at: BLOOM_AT,
            spec: crown,
            seed: "hanabi:credits:crown".to_owned(),
            instance: super::types::next_burst_instance(),
            scale: 1.0,
            squash: 1.0,
            rotation: 0.0,
        },
        BurstEvent {
            x: width * 0.2,
            y: height * 0.3,
            at: BLOOM_AT + 0.55,
            spec: burst_preset(BurstKind::Senrin, vec![1, 2, 3]),
            seed: "hanabi:credits:left".to_owned(),
            instance: super::types::next_burst_instance(),
            scale: 0.8,
            squash: 1.0,
            rotation: 0.0,
        },
        BurstEvent {
            x: width * 0.8,
            y: height * 0.27,
            at: BLOOM_AT + 0.8,
            spec: burst_preset(BurstKind::Senrin, vec![2, 3, 0]),
            seed: "hanabi:credits:right".to_owned(),
            instance: super::types::next_burst_instance(),
            scale: 0.8,
            squash: 1.0,
            rotation: 0.0,
        },
        BurstEvent {
            x: width * 0.5,
            y: height * 0.22,
            at: BLOOM_AT + 2.2,
            spec: burst_preset(BurstKind::WillowRing, vec![3, 0, 1]),
            seed: "hanabi:credits:finale".to_owned(),
            instance: super::types::next_burst_instance(),
            scale: 0.9,
            squash: 1.0,
            rotation: 0.0,
        },
    ];
    let launches: Vec<LaunchEvent> = bursts
        .iter()
        .enumerate()
        .map(|(k, burst)| LaunchEvent {
            from_x: burst.x + if k % 2 == 0 { -1.0 } else { 1.0 } * width * 0.02,
            from_y: height * 1.03,
            to_x: burst.x,
            to_y: burst.y,
            at: burst.at - 0.45,
            duration: 0.45,
            color: glow,
            seed: format!("hanabi:credits:launch{k}"),
        })
        .collect();
    (bursts, launches)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn inactive_before_the_end() {
        let frame = resolve_credits_frame(10.0, 20.0);
        assert!(!frame.active);
        assert_eq!(frame.lyric_alpha, 1.0);
    }

    #[test]
    fn lyrics_fade_as_the_poster_rises() {
        let frame = resolve_credits_frame(20.6, 20.0);
        assert!(frame.active);
        assert!(frame.lyric_alpha < 1.0 && frame.lyric_alpha > 0.0, "mid-fade");
        assert!(frame.poster_alpha > 0.0, "poster coming up");
        let late = resolve_credits_frame(22.0, 20.0);
        assert_eq!(late.lyric_alpha, 0.0, "lyrics fully gone");
        assert_eq!(late.poster_alpha, 1.0, "poster fully in");
    }

    #[test]
    fn title_line_times_each_grapheme() {
        let line = title_line("花火大会");
        assert_eq!(line.words.len(), 4, "one word per grapheme");
        for pair in line.words.windows(2) {
            assert!(pair[0].start < pair[1].start, "sung in turn");
        }
    }

    #[test]
    fn credits_events_crown_first() {
        let (bursts, launches) = credits_events(1280.0, 720.0, 0xffd166);
        assert_eq!(bursts.len(), 4);
        assert_eq!(launches.len(), 4);
        assert_eq!(bursts[0].spec.kind, BurstKind::Kamuro, "the golden crown opens first");
        for launch in &launches {
            assert!(launch.from_y > 720.0, "from below the frame");
        }
    }

    fn close(actual: f64, expected: f64) {
        assert!((actual - expected).abs() < 1e-9, "{actual} != {expected}");
    }

    #[test]
    fn credits_collage_arranges_the_strips_and_icon_pop() {
        let plan = credits_collage_plan(1280.0, 720.0, &[]);
        assert_eq!(plan.items.len(), 13, "two strips, one pop, four stickers and six floaters");
        let CollageItem::Strip { style, x, y, length, thickness, rotation, color, speed, from, timed } = &plan.items[0]
        else {
            panic!("film strip first");
        };
        assert_eq!(*style, StripStyle::Film);
        close(*x, 640.0);
        close(*y, 612.0);
        close(*length, 1280.0f64.hypot(720.0) * 1.25);
        close(*thickness, 54.0);
        close(*rotation, 0.06);
        assert_eq!(*color, CANDY[0]);
        close(*speed, -86.4);
        assert_eq!(*from, -1);
        close(timed.at, 1.85);
        close(timed.exit_at, 1e6);

        let CollageItem::Strip { style, y, rotation, color, speed, from, timed, .. } = &plan.items[1] else {
            panic!("lace strip second");
        };
        assert_eq!(*style, StripStyle::Lace);
        close(*y, 93.6);
        close(*rotation, -0.05);
        assert_eq!(*color, CANDY[3]);
        close(*speed, 36.0);
        assert_eq!(*from, 1);
        close(timed.at, 2.15);

        let CollageItem::Pop { x, y, icon, color, size, rotation, at, duration } = &plan.items[2] else {
            panic!("icon pop third");
        };
        close(*x, 921.6);
        close(*y, 158.4);
        assert_eq!(icon, HANABI_FALLBACK_ICON);
        assert_eq!(*color, ICON_INKS[0]);
        close(*size, 86.4);
        close(*rotation, 0.16);
        close(*at, 1.14);
        close(*duration, 1.4);
    }

    #[test]
    fn credits_collage_uses_the_first_theme_icon() {
        let icons = vec!["Star".to_owned(), "Heart".to_owned()];
        let plan = credits_collage_plan(640.0, 400.0, &icons);
        let CollageItem::Pop { icon, .. } = &plan.items[2] else { panic!("icon pop third") };
        assert_eq!(icon, "Star");
    }

    #[test]
    fn credits_collage_arranges_the_four_corner_stickers() {
        let plan = credits_collage_plan(1280.0, 720.0, &[]);
        let expected_shapes = [StickerShape::Heart, StickerShape::Star, StickerShape::Ribbon, StickerShape::Sparkle];
        let expected_x = [193.6, 1086.4, 1086.4, 193.6];
        let expected_y = [288.0, 288.0, 432.0, 432.0];
        for k in 0..4 {
            let CollageItem::Sticker { shape, x, y, size, rotation, color, label, front, timed } = &plan.items[3 + k]
            else {
                panic!("corner sticker {k}");
            };
            assert_eq!(*shape, expected_shapes[k]);
            close(*x, expected_x[k]);
            close(*y, expected_y[k]);
            close(*size, 57.6);
            close(*rotation, if k % 2 == 0 { -0.25 } else { 0.25 });
            assert_eq!(*color, CANDY[(k + 3) % CANDY.len()]);
            assert!(label.is_none());
            assert!(*front);
            close(timed.at, 1.95 + k as f64 * 0.12);
            close(timed.exit_at, 1e6);
        }
    }

    #[test]
    fn credits_collage_arranges_the_six_floaters() {
        let plan = credits_collage_plan(1280.0, 720.0, &[]);
        let expected_x = [153.6, 513.536, 873.472, 260.608, 620.544, 980.48];
        for k in 0..6 {
            let CollageItem::Floater { x, y, rise, size, color, at, duration, sway, .. } = &plan.items[7 + k] else {
                panic!("floater {k}");
            };
            close(*x, expected_x[k]);
            close(*y, 777.6);
            close(*rise, 936.0);
            close(*size, 720.0 * (0.05 + (k % 3) as f64 * 0.012));
            assert_eq!(*color, CANDY[k % CANDY.len()]);
            close(*at, 2.4 + k as f64 * 0.9);
            close(*duration, 4.2);
            close(*sway, 21.6);
        }
    }

    #[test]
    fn credits_collage_time_replays_the_floater_cycle() {
        close(credits_collage_time(-0.5), 0.0);
        close(credits_collage_time(2.39), 2.39);
        close(credits_collage_time(7.999), 7.999);
        close(credits_collage_time(8.0), 2.4);
        close(credits_collage_time(10.8), 5.2);
        close(credits_collage_time(13.6), 2.4);
    }

    #[test]
    fn credits_collage_evaluates_the_pop_strips_stickers_and_floaters() {
        use super::super::collage_view::{CollagePrim, CollageTexKey, eval_shot_collage};

        let plan = credits_collage_plan(640.0, 400.0, &[]);
        let pop_frame = eval_shot_collage(&plan, 1.35);
        assert!(
            pop_frame.iter().any(|prim| matches!(
                prim,
                CollagePrim::Sprite { key: CollageTexKey::Icon { name, .. }, .. } if name == HANABI_FALLBACK_ICON
            )),
            "the theme icon pops with the crown bloom"
        );

        let arranged = eval_shot_collage(&plan, 6.8);
        let strips = arranged
            .iter()
            .filter(|prim| matches!(prim, CollagePrim::Tile { key: CollageTexKey::Strip { .. }, .. }))
            .count();
        assert_eq!(strips, 2, "the film and lace bands are both tiling");
        let stickers = arranged
            .iter()
            .filter(|prim| matches!(prim, CollagePrim::Sprite { key: CollageTexKey::Sticker { .. }, .. }))
            .count();
        assert_eq!(stickers, 8, "four corner stickers plus the four balloons inside the frame window");
        assert!(
            arranged.iter().all(|prim| !matches!(prim, CollagePrim::Sprite { key: CollageTexKey::Icon { .. }, .. })),
            "the pop has finished by the arrangement frame"
        );
    }
}
