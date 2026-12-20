//! Scratchpad 「时刻」页 pure logic, ported from Electron
//! `components/app/scratchpad/commentCards.ts` and `useSongNoteChipLines.ts`:
//! catalog card fields, tag display labels, tag grouping for the expanded
//! sheet, and the chip lines on the other three tabs. Text is produced
//! through injected label functions so the host owns i18n interpolation.

use std::collections::{HashMap, HashSet};

/// `formatNoteAt` from `song-notes/songNotesModel.ts` verbatim: mm:ss, or
/// h:mm:ss past the hour; negative/zero clamps to 0.
pub fn format_note_at(seconds: f64) -> String {
    let total = seconds.max(0.0).floor() as u64;
    let hours = total / 3600;
    let minutes = (total % 3600) / 60;
    let rest = format!("{:02}", total % 60);
    if hours > 0 { format!("{}:{:02}:{}", hours, minutes, rest) } else { format!("{:02}:{}", minutes, rest) }
}

/// A song-note tag as the cards need it.
#[derive(Debug, Clone, PartialEq)]
pub struct SongNoteTag {
    pub key: String,
    pub name: String,
}

/// The song-note row shape the cards read.
#[derive(Debug, Clone, PartialEq)]
pub struct SongNoteRow {
    pub key: String,
    pub tags: Vec<String>,
    /// tag key → when this song got that tag (sort key within a group).
    pub tag_added_at: HashMap<String, f64>,
    pub updated_at: f64,
    pub comment_count: u32,
    pub timed_count: u32,
    pub latest_comment: Option<LatestComment>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct LatestComment {
    pub text: String,
    pub at: Option<f64>,
}

/// 一个标签显示成什么：有写法用写法，没有（标签表里丢了）就用 key。
pub fn tag_label<'a>(key: &'a str, tags: &'a HashMap<String, SongNoteTag>) -> &'a str {
    match tags.get(key) {
        Some(tag) => tag.name.as_str(),
        None => key,
    }
}

/// 计数：「3 条」，挂着时刻的另写「· 2 处」。i18n keys verbatim.
#[derive(Debug, Clone, PartialEq)]
pub struct CommentCounts {
    /// `songNotes.commentCount` interpolation input.
    pub count: u32,
    /// `songNotes.timedCount` when > 0.
    pub timed: Option<u32>,
}

pub fn comment_counts_parts(row_comment_count: u32, row_timed_count: u32) -> CommentCounts {
    CommentCounts {
        count: row_comment_count,
        timed: if row_timed_count > 0 { Some(row_timed_count) } else { None },
    }
}

/// 目录卡上的字。`mark_only` 把「标记在 01:47」整句渲染好传进来（i18n 在宿主）。
#[derive(Debug, Clone, PartialEq)]
pub struct CatalogCardFields {
    pub tag_line: String,
    pub quote: String,
    /// true → 用 `songNotes.tagsOnly`（count = tags.len()）；false → 计数行。
    pub counts_tags_only: bool,
    pub counts: CommentCounts,
}

pub fn catalog_card_fields(
    row: &SongNoteRow,
    tags: &HashMap<String, SongNoteTag>,
    mark_only: impl FnOnce(String) -> String,
) -> CatalogCardFields {
    let quote = match &row.latest_comment {
        Some(latest) if !latest.text.is_empty() => latest.text.clone(),
        Some(latest) if latest.at.is_some() => mark_only(format_note_at(latest.at.unwrap())),
        _ => String::new(),
    };
    CatalogCardFields {
        tag_line: row
            .tags
            .iter()
            .take(2)
            .map(|key| format!("#{}", tag_label(key, tags)))
            .collect::<Vec<_>>()
            .join("  "),
        quote,
        counts_tags_only: row.comment_count == 0,
        counts: comment_counts_parts(row.comment_count, row.timed_count),
    }
}

/// 「未加标签」那一组的 key（标签的 key 是规整后的小写字，不会以 \u{0} 开头）。
pub const UNTAGGED_GROUP_KEY: &str = "\u{0}untagged";

/// 展开整页里的一组。
#[derive(Debug, Clone, PartialEq)]
pub struct SongNoteTagGroup {
    pub key: String,
    pub tag_key: Option<String>,
    pub name: String,
    pub rows: Vec<SongNoteRow>,
}

/// `buildSongNoteTagGroups` verbatim: 标签按先后（丢了的排最后，用 key 当名字），
/// 组里的歌按打上这个标签的先后；一首歌有几个标签就出现在几组里。没打标签的
/// 放在最后一组，新评论过的在前。matches 给了就只留搜到的歌，空组不要。
pub fn build_song_note_tag_groups(
    rows: &[SongNoteRow],
    tags: &[SongNoteTag],
    matches: Option<&HashSet<String>>,
    untagged_name: &str,
) -> Vec<SongNoteTagGroup> {
    let kept: Vec<SongNoteRow> = match matches {
        Some(set) => rows.iter().filter(|row| set.contains(&row.key)).cloned().collect(),
        None => rows.to_vec(),
    };
    let mut by_tag: HashMap<String, Vec<SongNoteRow>> = HashMap::new();
    let mut untagged: Vec<SongNoteRow> = Vec::new();
    for row in &kept {
        if row.tags.is_empty() {
            untagged.push(row.clone());
        }
        for key in &row.tags {
            by_tag.entry(key.clone()).or_default().push(row.clone());
        }
    }
    let known: HashSet<&str> = tags.iter().map(|tag| tag.key.as_str()).collect();
    let mut order: Vec<(String, String)> = tags.iter().map(|tag| (tag.key.clone(), tag.name.clone())).collect();
    // 标签表里丢了的排在最后，用 key 当名字 — upstream iterates insertion
    // order of the byTag map; the port uses the row scan order of first use.
    let mut seen: HashSet<String> = HashSet::new();
    for row in &kept {
        for key in &row.tags {
            if !known.contains(key.as_str()) && seen.insert(key.clone()) {
                order.push((key.clone(), key.clone()));
            }
        }
    }
    let mut groups = Vec::new();
    for (key, name) in order {
        let Some(list) = by_tag.get(&key) else { continue };
        if list.is_empty() {
            continue;
        }
        let mut sorted = list.clone();
        sorted.sort_by(|a, b| {
            let one = a.tag_added_at.get(&key).copied().unwrap_or(a.updated_at);
            let other = b.tag_added_at.get(&key).copied().unwrap_or(b.updated_at);
            one.partial_cmp(&other).unwrap_or(std::cmp::Ordering::Equal)
        });
        groups.push(SongNoteTagGroup { key: key.clone(), tag_key: Some(key), name, rows: sorted });
    }
    if !untagged.is_empty() {
        let mut sorted = untagged;
        sorted.sort_by(|a, b| b.updated_at.partial_cmp(&a.updated_at).unwrap_or(std::cmp::Ordering::Equal));
        groups.push(SongNoteTagGroup {
            key: UNTAGGED_GROUP_KEY.to_owned(),
            tag_key: None,
            name: untagged_name.to_owned(),
            rows: sorted,
        });
    }
    groups
}

/// 另外三页卡片、行上的那一小行：前两个标签、评论数。没写过评论、没打标签
/// 的歌是空的。`count_label` 渲染「3 条」（i18n 在宿主）。
pub fn song_note_chip_line(
    row: Option<&SongNoteRow>,
    tags: &HashMap<String, SongNoteTag>,
    count_label: impl FnOnce(u32) -> String,
) -> String {
    let Some(row) = row else { return String::new() };
    let mut parts: Vec<String> = row.tags.iter().take(2).map(|key| format!("#{}", tag_label(key, tags))).collect();
    if row.tags.len() > 2 {
        parts.push(format!("+{}", row.tags.len() - 2));
    }
    let head = parts.join(" ");
    if row.comment_count == 0 {
        return head;
    }
    let count = count_label(row.comment_count);
    if head.is_empty() { count } else { format!("{} · {}", head, count) }
}

/// `useSongNoteChipLines` 的纯核：歌的 key → 那一行字。空行不进表。
pub fn song_note_chip_lines(
    rows: &[SongNoteRow],
    tags: &[SongNoteTag],
    count_label: &dyn Fn(u32) -> String,
) -> HashMap<String, String> {
    let tag_map: HashMap<String, SongNoteTag> = tags.iter().map(|tag| (tag.key.clone(), tag.clone())).collect();
    let mut lines = HashMap::new();
    for row in rows {
        let line = song_note_chip_line(Some(row), &tag_map, |count| count_label(count));
        if !line.is_empty() {
            lines.insert(row.key.clone(), line);
        }
    }
    lines
}
