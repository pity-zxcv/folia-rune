//! Replication of upstream scratchpad paper/greeting/comment logic:
//! `historyGreeting.test.ts` verbatim, plus behavior tests for the paper
//! frame geometry, slim-order conveyor, motion memo, and comment cards
//! (upstream has no dedicated commentCards test; scenarios derive from the
//! documented behavior in the file header and its callers).

use std::collections::{HashMap, HashSet};

use folia_ui_rune::scratchpad_comments::*;
use folia_ui_rune::scratchpad_layout::*;
use folia_ui_rune::scratchpad_paper::*;

// --- historyGreeting.test.ts 1:1 ---

#[test]
fn picks_one_fixed_slot_per_part_of_day() {
    assert_eq!(history_greeting_slot(0), "lateNight");
    assert_eq!(history_greeting_slot(4), "lateNight"); // 4:59 same hour bucket
    assert_eq!(history_greeting_slot(5), "dawn");
    assert_eq!(history_greeting_slot(9), "morning");
    assert_eq!(history_greeting_slot(12), "noon");
    assert_eq!(history_greeting_slot(15), "afternoon");
    assert_eq!(history_greeting_slot(19), "evening");
    assert_eq!(history_greeting_slot(23), "night");
}

#[test]
fn picks_one_of_the_variants_never_past_last() {
    assert_eq!(pick_greeting_variant(0.0, GREETING_VARIANTS), "v1");
    assert_eq!(pick_greeting_variant(0.5, GREETING_VARIANTS), "v4");
    assert_eq!(pick_greeting_variant(0.999999, GREETING_VARIANTS), format!("v{GREETING_VARIANTS}"));
    assert_eq!(pick_greeting_variant(1.0, GREETING_VARIANTS), format!("v{GREETING_VARIANTS}"));
    assert_eq!(pick_greeting_variant(0.999999, GREETING_SHORT_VARIANTS), format!("v{GREETING_SHORT_VARIANTS}"));
}

#[test]
fn counts_down_to_next_slot_start() {
    // 13:30 → 14:00 in 30 minutes
    assert_eq!(ms_until_next_greeting_slot(13, 30.0 * 60_000.0), 30.0 * 60_000.0);
    // 23:00 → midnight in 60 minutes
    assert_eq!(ms_until_next_greeting_slot(23, 0.0), 60.0 * 60_000.0);
}

// --- paper geometry ---

#[test]
fn panel_width_caps_at_368_with_margin() {
    assert_eq!(panel_width_for(1440.0), 368.0);
    assert_eq!(panel_width_for(300.0), 276.0);
}

#[test]
fn panel_paper_frames_match_spec() {
    let band = panel_paper_frame(PaperSlot::Band, 1440.0, 900.0);
    assert_eq!(band, PaperFrame { top: 40.0, left: 0.0, width: 404.0, height: 64.0 });
    let slim0 = panel_paper_frame(PaperSlot::Slim(0), 1440.0, 900.0);
    assert_eq!(slim0, PaperFrame { top: 900.0 - 112.0, left: 0.0, width: 404.0, height: 28.0 });
    let slim2 = panel_paper_frame(PaperSlot::Slim(2), 1440.0, 900.0);
    assert_eq!(slim2.top, 900.0 - 44.0);
    // out-of-range slots clamp to the last
    assert_eq!(panel_paper_frame(PaperSlot::Slim(9), 1440.0, 900.0).top, 900.0 - 44.0);
    assert_eq!(PANEL_SLIM_ROOM, 112.0);
    assert_eq!(PANEL_SLIM_SHIFT, 160.0);
    assert_eq!(SLIM_HEIGHT, 36.0);
}

#[test]
fn slim_order_conveyor() {
    // first collapse: order appears in tab order
    let first = slim_order_step(&[] as &[&str], &["notes", "history", "comments"]);
    assert_eq!(first, vec!["notes", "history", "comments"]);
    // a new strip lands at the bottom; the ones below shift up, the ones above stay
    let next = slim_order_step(&first, &["history", "queue", "comments"]);
    assert_eq!(next, vec!["history", "comments", "queue"]);
    // a strip leaving the slim set drops out; the rest keep their order
    let third = slim_order_step(&next, &["history", "queue"]);
    assert_eq!(third, vec!["history", "queue"]);
}

#[test]
fn paper_motion_direct_vs_wrap() {
    let mut memo = PaperMotionMemo::new();
    let options = PaperMotionOptions { calm: false, above: -100.0, below: 900.0 };
    let band_frame = PaperFrame { top: 40.0, left: 0.0, width: 404.0, height: 64.0 };
    // first appearance: direct
    let first = memo.motion("notes", "band", "slim", band_frame, options);
    assert_eq!(first.kind, PaperMotionKind::Direct);
    assert_eq!(first.transition_duration, 0.52);
    // same frame again: reused identically
    let again = memo.motion("notes", "band", "slim", band_frame, options);
    assert_eq!(again, first);
    // moving to slim: wraps around out of the viewport
    let slim_frame = PaperFrame { top: 788.0, left: 0.0, width: 404.0, height: 28.0 };
    let wrap = memo.motion("notes", "slim", "slim", slim_frame, options);
    assert_eq!(wrap.kind, PaperMotionKind::Wrap);
    assert_eq!(wrap.transition_duration, WRAP_DURATION);
    assert_eq!(wrap.face_in, (0.01, WRAP_DURATION * WRAP_LEAVE));
    assert_eq!(wrap.face_out, (0.01, WRAP_DURATION * WRAP_LEAVE));
    assert_eq!(PaperMotion::wrap_times(), [0.0, WRAP_LEAVE, WRAP_LEAVE + 0.0005, 1.0]);
    // the wrap keyframes: out above, jump below, rise to the slim top
    let tops = wrap.wrap_top_keyframes(band_frame, -100.0, 900.0);
    assert_eq!(tops, [-100.0 - 64.0, 900.0, 788.0]);
    // settled in slim: further slim-frame updates reuse
    let settled = memo.motion("notes", "slim", "slim", slim_frame, options);
    assert_eq!(settled, wrap);
    // moving between slim slots is a direct move
    let other_slot = PaperFrame { top: 822.0, left: 0.0, width: 404.0, height: 28.0 };
    let shifted = memo.motion("notes", "slim", "slim", other_slot, options);
    assert_eq!(shifted.kind, PaperMotionKind::Direct);
}

#[test]
fn paper_motion_calm_is_instant_and_never_wraps() {
    let mut memo = PaperMotionMemo::new();
    let calm = PaperMotionOptions { calm: true, above: -100.0, below: 900.0 };
    let frame = PaperFrame { top: 40.0, left: 0.0, width: 404.0, height: 64.0 };
    memo.motion("queue", "band", "slim", frame, calm);
    let slim_frame = PaperFrame { top: 788.0, left: 0.0, width: 404.0, height: 28.0 };
    let motion = memo.motion("queue", "slim", "slim", slim_frame, calm);
    assert_eq!(motion.kind, PaperMotionKind::Direct);
    assert_eq!(motion.transition_duration, 0.0);
    assert_eq!(motion.face_in, (0.12, 0.0));
    assert_eq!(motion.face_out, (0.08, 0.0));
}

// --- greeting/model glue ---

#[test]
fn scratchpad_tips_match_upstream_per_tab() {
    let notes = scratchpad_tip_keys("notes", true);
    assert_eq!(notes.len(), 4);
    assert_eq!(notes[2], ("tipReorderKey", "tipReorderGroup"));
    assert_eq!(notes[3], ("tipEscKey", "tipEsc"));
    let history = scratchpad_tip_keys("history", true);
    assert_eq!(history[2], ("tipPlayKey", "tipPlay"));
    assert_eq!(history[3], ("tipDeleteKey", "tipDelete"));
    let comments = scratchpad_tip_keys("comments", true);
    assert_eq!(comments[2], ("tipOpenKey", "tipOpen"));
    assert_eq!(comments[3], ("tipTagKey", "tipTag"));
    // queue: reorder tip only when allowed
    let queue = scratchpad_tip_keys("queue", true);
    assert_eq!(queue.len(), 4);
    assert_eq!(queue[2], ("tipReorderKey", "tipReorder"));
    let queue_fixed = scratchpad_tip_keys("queue", false);
    assert_eq!(queue_fixed.len(), 3);
    assert_eq!(queue_fixed[2], ("tipPlayKey", "tipPlay"));
}

#[test]
fn source_label_chain() {
    assert_eq!(scratchpad_source_label_kind("online"), ScratchpadSourceLabel::OnlineProvider);
    assert_eq!(scratchpad_source_label_kind("navidrome"), ScratchpadSourceLabel::Navidrome);
    assert_eq!(scratchpad_source_label_kind("local"), ScratchpadSourceLabel::Local);
}

// --- commentCards ---

fn tags() -> HashMap<String, SongNoteTag> {
    [("night".to_owned(), SongNoteTag { key: "night".into(), name: "夜车".into() }),
     ("citypop".to_owned(), SongNoteTag { key: "citypop".into(), name: "City Pop".into() })]
    .into_iter()
    .collect()
}

fn row(key: &str, tags: &[&str], comment_count: u32) -> SongNoteRow {
    SongNoteRow {
        key: key.to_owned(),
        tags: tags.iter().map(|tag| tag.to_string()).collect(),
        tag_added_at: HashMap::new(),
        updated_at: 0.0,
        comment_count,
        timed_count: 0,
        latest_comment: None,
    }
}

#[test]
fn format_note_at_styles() {
    assert_eq!(format_note_at(107.0), "01:47");
    assert_eq!(format_note_at(0.0), "00:00");
    assert_eq!(format_note_at(-5.0), "00:00");
    assert_eq!(format_note_at(3600.0 + 65.0), "1:01:05");
    assert_eq!(format_note_at(59.7), "00:59");
}

#[test]
fn tag_label_falls_back_to_key() {
    let tags = tags();
    assert_eq!(tag_label("night", &tags), "夜车");
    assert_eq!(tag_label("lost", &tags), "lost");
}

#[test]
fn chip_line_examples() {
    let tags = tags();
    // 「#夜车 #City Pop · 3 条」
    let mut r = row("s1", &["night", "citypop"], 3);
    let line = song_note_chip_line(Some(&r), &tags, |count| format!("{count} 条"));
    assert_eq!(line, "#夜车 #City Pop · 3 条");
    // more than two tags collapse into +N
    r.tags.push("extra".to_owned());
    let line = song_note_chip_line(Some(&r), &tags, |count| format!("{count} 条"));
    assert_eq!(line, "#夜车 #City Pop +1 · 3 条");
    // no comments: just the head
    let r2 = row("s2", &["night"], 0);
    assert_eq!(song_note_chip_line(Some(&r2), &tags, |_| unreachable!()), "#夜车");
    // no tags, only a count
    let r3 = row("s3", &[], 2);
    assert_eq!(song_note_chip_line(Some(&r3), &tags, |count| format!("{count} 条")), "2 条");
    // empty everything, and missing row
    let r4 = row("s4", &[], 0);
    assert_eq!(song_note_chip_line(Some(&r4), &tags, |_| unreachable!()), "");
    assert_eq!(song_note_chip_line(None, &tags, |_| unreachable!()), "");
}

#[test]
fn chip_lines_map_drops_empty() {
    let tag_list = vec![
        SongNoteTag { key: "night".into(), name: "夜车".into() },
    ];
    let rows = vec![row("a", &["night"], 1), row("b", &[], 0)];
    let map = song_note_chip_lines(&rows, &tag_list, &|count| format!("{count} 条"));
    assert_eq!(map.len(), 1);
    assert_eq!(map["a"], "#夜车 · 1 条");
}

#[test]
fn catalog_card_fields_quote_paths() {
    let tags = tags();
    // text wins
    let mut r = row("s1", &["night"], 2);
    r.latest_comment = Some(LatestComment { text: "副歌前的呼吸".into(), at: Some(47.0) });
    let fields = catalog_card_fields(&r, &tags, |_| unreachable!());
    assert_eq!(fields.quote, "副歌前的呼吸");
    assert_eq!(fields.tag_line, "#夜车");
    assert!(!fields.counts_tags_only);
    // mark-only: 只是一道刻痕时写「标记在 01:47」
    r.latest_comment = Some(LatestComment { text: String::new(), at: Some(107.0) });
    let fields = catalog_card_fields(&r, &tags, |at| format!("标记在 {at}"));
    assert_eq!(fields.quote, "标记在 01:47");
    // nothing: empty quote; zero comments → tagsOnly counts
    let mut r2 = row("s2", &["night", "citypop"], 0);
    r2.latest_comment = None;
    let fields = catalog_card_fields(&r2, &tags, |_| unreachable!());
    assert_eq!(fields.quote, "");
    assert!(fields.counts_tags_only);
    assert_eq!(fields.tag_line, "#夜车  #City Pop");
}

#[test]
fn tag_groups_order_and_sorting() {
    let tags = vec![
        SongNoteTag { key: "night".into(), name: "夜车".into() },
        SongNoteTag { key: "citypop".into(), name: "City Pop".into() },
    ];
    let mut a = row("a", &["night"], 1);
    a.tag_added_at.insert("night".into(), 100.0);
    a.updated_at = 5.0;
    let mut b = row("b", &["night", "citypop"], 1);
    b.tag_added_at.insert("night".into(), 50.0);
    b.tag_added_at.insert("citypop".into(), 70.0);
    b.updated_at = 9.0;
    let mut c = row("c", &[], 3);
    c.updated_at = 12.0;
    let mut d = row("d", &[], 1);
    d.updated_at = 30.0;
    let mut e = row("e", &["lost"], 1);
    e.tag_added_at.insert("lost".into(), 10.0);
    let rows = vec![a.clone(), b.clone(), c.clone(), d.clone(), e.clone()];
    let groups = build_song_note_tag_groups(&rows, &tags, None, "未加标签");
    // tag order: night, citypop, lost (unknown last), untagged very last
    assert_eq!(groups.iter().map(|group| group.key.as_str()).collect::<Vec<_>>(), vec!["night", "citypop", "lost", UNTAGGED_GROUP_KEY]);
    // within night: b tagged before a
    let night = &groups[0];
    assert_eq!(night.rows.iter().map(|row| row.key.as_str()).collect::<Vec<_>>(), vec!["b", "a"]);
    // untagged sorted by updatedAt desc
    let untagged = groups.last().unwrap();
    assert_eq!(untagged.tag_key, None);
    assert_eq!(untagged.name, "未加标签");
    assert_eq!(untagged.rows.iter().map(|row| row.key.as_str()).collect::<Vec<_>>(), vec!["d", "c"]);
    // a song with two tags appears in both groups
    assert!(groups[1].rows.iter().any(|row| row.key == "b"));
}

#[test]
fn tag_groups_matches_filter_drops_empty() {
    let tags = vec![SongNoteTag { key: "night".into(), name: "夜车".into() }];
    let a = row("a", &["night"], 1);
    let b = row("b", &[], 2);
    let rows = vec![a.clone(), b.clone()];
    let matches: HashSet<String> = ["b".to_owned()].into_iter().collect();
    let groups = build_song_note_tag_groups(&rows, &tags, Some(&matches), "未加标签");
    assert_eq!(groups.len(), 1);
    assert_eq!(groups[0].key, UNTAGGED_GROUP_KEY);
}

// --- scratchpadCover ---

#[test]
fn scratchpad_cover_scales_by_device_pixel_ratio() {
    use folia_ui_rune::scratchpad_layout::scratchpad_cover_url;
    // 44px at 2x = 88 → step 256; apple CDN url gets rewritten
    let url = "https://is1.mzstatic.com/image/thumb/Music/512x512bb.jpg";
    let sized = scratchpad_cover_url(url, 44.0, 2.0);
    assert!(sized.contains("256x256"), "{sized}");
    // huge css px at 3x climbs a step
    let big = scratchpad_cover_url(url, 200.0, 3.0);
    assert!(big.contains("512x512") || big.contains("1024x1024"), "{big}");
    // blob urls are not resizable: returned as-is
    assert_eq!(scratchpad_cover_url("blob:local/xyz", 44.0, 2.0), "blob:local/xyz");
}
