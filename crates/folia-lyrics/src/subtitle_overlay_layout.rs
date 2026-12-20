//! Shared bottom-subtitle row layout editing from upstream `subtitleOverlayLayout.ts`.

pub const SUBTITLE_OVERLAY_SINGLE_ROWS: [&str; 3] = ["current", "translation", "romanization"];
pub const SUBTITLE_OVERLAY_FOLLOW_ROWS: [&str; 3] = ["next", "translation", "romanization"];
pub const DEFAULT_SUBTITLE_OVERLAY_LAYOUT: &str = "translation";
const ROWS_ONLY_SUFFIX: &str = "|only";

fn is_single_row(value: &str) -> bool { SUBTITLE_OVERLAY_SINGLE_ROWS.contains(&value) }
fn is_follow_row(value: &str) -> bool { SUBTITLE_OVERLAY_FOLLOW_ROWS.contains(&value) }

fn parse_rows_layout(value: &str) -> Option<String> {
    let rows: Vec<&str> = value.split('+').collect();
    if rows.len() > 3 || rows.first().is_none_or(|row| !is_single_row(row)) { return None; }
    rows[1..].iter().all(|row| is_follow_row(row)).then(|| value.to_owned())
}

pub fn parse_subtitle_overlay_layout(value: &str) -> Option<String> {
    let rows_only = value.ends_with(ROWS_ONLY_SUFFIX);
    let base = if rows_only { &value[..value.len() - ROWS_ONLY_SUFFIX.len()] } else { value };
    let rows = parse_rows_layout(base)?;
    Some(if rows_only { format!("{rows}{ROWS_ONLY_SUFFIX}") } else { rows })
}

pub fn subtitle_overlay_previews_upcoming(layout: &str) -> bool { !layout.ends_with(ROWS_ONLY_SUFFIX) }

fn rows_layout_of(layout: &str) -> &str {
    if subtitle_overlay_previews_upcoming(layout) { layout } else { &layout[..layout.len() - ROWS_ONLY_SUFFIX.len()] }
}

pub fn with_subtitle_overlay_upcoming_preview(layout: &str, previews_upcoming: bool) -> String {
    let rows = rows_layout_of(layout);
    if previews_upcoming { rows.to_owned() } else { format!("{rows}{ROWS_ONLY_SUFFIX}") }
}

pub fn get_subtitle_overlay_rows(layout: &str) -> Vec<&str> { rows_layout_of(layout).split('+').collect() }
pub fn get_subtitle_overlay_row_count(layout: &str) -> usize { get_subtitle_overlay_rows(layout).len() }

fn replace_rows(layout: &str, rows: &[&str]) -> Option<String> {
    let parsed = parse_rows_layout(&rows.join("+"))?;
    Some(with_subtitle_overlay_upcoming_preview(&parsed, subtitle_overlay_previews_upcoming(layout)))
}

pub fn with_subtitle_overlay_row_count(layout: &str, count: usize) -> String {
    let rows = get_subtitle_overlay_rows(layout);
    if count == 1 {
        if rows.len() == 1 { return layout.to_owned(); }
        let single = rows.iter().copied().find(|row| *row == "translation" || *row == "romanization").unwrap_or("current");
        return replace_rows(layout, &[single]).unwrap_or_else(|| layout.to_owned());
    }
    let first = if rows.len() == 1 { "current" } else { rows[0] };
    let mut follows: Vec<&str> = if rows.len() == 1 {
        vec![if rows[0] == "current" { "next" } else { rows[0] }]
    } else { rows[1..].to_vec() };
    while follows.len() < count.saturating_sub(1) {
        follows.push(["translation", "romanization", "next"].into_iter().find(|row| *row != first && !follows.contains(row)).unwrap_or("next"));
    }
    let mut next_rows = vec![first];
    next_rows.extend(follows[..count.saturating_sub(1).min(follows.len())].iter().copied());
    replace_rows(layout, &next_rows).unwrap_or_else(|| layout.to_owned())
}

pub fn with_subtitle_overlay_row(layout: &str, index: isize, source: &str) -> String {
    let rows = get_subtitle_overlay_rows(layout);
    if index < 0 || index as usize >= rows.len() { return layout.to_owned(); }
    let index = index as usize;
    let mut next: Vec<&str> = rows.iter().enumerate().map(|(at, row)| if at == index { source } else { *row }).collect();
    if index == 0 {
        for at in 1..next.len() {
            if next[at] != source { continue; }
            next[at] = ["translation", "romanization"].into_iter().find(|row| !next.contains(row)).unwrap_or("next");
        }
    }
    replace_rows(layout, &next).unwrap_or_else(|| layout.to_owned())
}

pub fn subtitle_overlay_layout_from_content_mode(mode: &str) -> &'static str {
    match mode {
        "romanization" => "romanization",
        "both" => "current+romanization+translation",
        "none" => "current+next",
        _ => "translation",
    }
}
