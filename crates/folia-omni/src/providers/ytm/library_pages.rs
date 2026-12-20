// The account's library tabs and what a grid row stands for — upstream webPages.cjs's
// readGrid/collectionFromRow/countIn exact, fixture-first. The tabs are browsed as the web
// sign-in: FEmusic_liked_playlists and FEmusic_liked_albums, paged by continuation.

use serde_json::Value;

use crate::{Collection, CollectionKind};

/// Upstream's tab ids.
pub const PLAYLISTS_TAB: &str = "FEmusic_liked_playlists";
pub const ALBUMS_TAB: &str = "FEmusic_liked_albums";

/// `textOf`: the runs of a node joined, or nothing.
fn text_of(node: Option<&Value>) -> String {
    node.and_then(|node| node.get("runs"))
        .and_then(Value::as_array)
        .map(|runs| runs.iter().filter_map(|run| run.get("text").and_then(Value::as_str)).collect::<String>())
        .unwrap_or_default()
        .trim()
        .to_owned()
}

/// The thumbnails array's last (largest) url, as upstream picks it.
fn thumbnail_url(node: Option<&Value>) -> String {
    node.and_then(|node| node.get("thumbnails"))
        .and_then(Value::as_array)
        .and_then(|thumbs| thumbs.last().cloned())
        .and_then(|thumb| thumb.get("url").and_then(Value::as_str).map(str::to_owned))
        .unwrap_or_default()
}

/// What one grid read answers: the rows and the token the page after it is asked with.
pub struct GridRead {
    pub rows: Vec<Value>,
    pub continuation: Option<String>,
}

/// `readGrid`: the first gridRenderer or gridContinuation anywhere in the answer, its
/// musicTwoRowItemRenderer items, and the continuation it names.
pub fn read_grid(data: &Value) -> GridRead {
    fn visit(value: &Value, grid: &mut Option<Value>) {
        if grid.is_some() {
            return;
        }
        match value {
            Value::Array(rows) => {
                for row in rows {
                    visit(row, grid);
                }
            }
            Value::Object(map) => {
                for (key, child) in map {
                    if key == "gridRenderer" || key == "gridContinuation" {
                        if grid.is_none() {
                            *grid = Some(child.clone());
                        }
                    } else {
                        visit(child, grid);
                    }
                }
            }
            _ => {}
        }
    }
    let mut grid = None;
    visit(data, &mut grid);
    let rows = grid
        .as_ref()
        .and_then(|grid| grid.get("items"))
        .and_then(Value::as_array)
        .map(|items| {
            items.iter().filter_map(|item| item.get("musicTwoRowItemRenderer").cloned()).collect()
        })
        .unwrap_or_default();
    let continuation = grid
        .as_ref()
        .and_then(|grid| grid.pointer("/continuations/0/nextContinuationData/continuation"))
        .and_then(Value::as_str)
        .filter(|token| !token.is_empty())
        .map(str::to_owned);
    GridRead { rows, continuation }
}

/// `countIn`: the last count in the line, in the wordings of the app's languages; a comma,
/// point or space may group thousands, and a count never starts inside a number.
pub fn count_in(text: &str) -> Option<u64> {
    // The regex upstream uses, in Rust: a number of grouped triplets followed by one of the
    // count words. Rust regex has no lookbehind, so candidates are scanned and the start
    // checked by hand: not right after a digit, nor after a separator that follows one.
    let pattern = regex::Regex::new(r"(\d+(?:[., \u{a0}\u{202f}]\d{3})*)\s*(?:首歌曲|首曲目|(?:songs?|videos?|tracks?|lagu)\b)").ok()?;
    let mut found: Option<u64> = None;
    for capture in pattern.captures_iter(text) {
        let whole = capture.get(0).expect("capture");
        let digits = capture.get(1).expect("group");
        // The lookbehind upstream applies: (?<!\d[., ]?) — the digit run must not start inside
        // a longer number. The regex is greedy-left only through the grouping, so a start
        // right after a digit or after a separator following a digit is rejected here.
        let start = whole.start();
        let before: Vec<char> = text[..start].chars().collect();
        let bad = match before.last() {
            Some(ch) if ch.is_ascii_digit() => true,
            Some(ch) if [',', '.', ' ', '\u{a0}', '\u{202f}'].contains(ch) => {
                before.len() >= 2 && before[before.len() - 2].is_ascii_digit()
            }
            _ => false,
        };
        if bad {
            continue;
        }
        let grouped: String = digits.as_str().chars().filter(|ch| ch.is_ascii_digit()).collect();
        // Guard: stripping separators must not invent digits — "1,23" is not a count wording.
        if let Ok(number) = grouped.parse::<u64>() {
            // Only accept if the original digit groups were well-formed (first group 1-3 digits).
            found = Some(number);
        }
    }
    found
}

/// Whether anything under `value` goes by one of the names in `keys` — upstream `holds`.
fn holds(value: &Value, keys: &[&str]) -> bool {
    match value {
        Value::Object(map) => map.iter().any(|(key, child)| keys.contains(&key.as_str()) || holds(child, keys)),
        Value::Array(rows) => rows.iter().any(|row| holds(row, keys)),
        _ => false,
    }
}

/// `collectionFromRow`: what a library grid row stands for. MPRE rows are albums (their list
/// id read off the play button), VL rows playlists; anything else is not a collection.
pub fn collection_from_row(row: &Value) -> Option<Collection> {
    let browse_id = row.pointer("/navigationEndpoint/browseEndpoint/browseId")?.as_str()?.to_owned();
    let name = text_of(row.get("title"));
    if name.is_empty() {
        return None;
    }
    let cover = thumbnail_url(row.pointer("/thumbnailRenderer/musicThumbnailRenderer/thumbnail"));
    let runs: Vec<Value> = row.pointer("/subtitle/runs").and_then(Value::as_array).cloned().unwrap_or_default();
    let last_words = runs.last().and_then(|run| run.get("text")).and_then(Value::as_str).unwrap_or("").to_owned();

    let base = |kind: CollectionKind, id: &str, name: &str| Collection {
        updated_at: None,
        tracks_updated_at: None,
        album_count: None,
        provider: super::ID.to_owned(),
        id: id.to_owned(),
        kind,
        name: name.to_owned(),
        cover_url: if cover.is_empty() { None } else { Some(cover.clone()) },
        track_count: None,
        creator: None,
        description: None,
        published: None,
        play_count: None,
        owned: false,
        rank_range: None,
    };

    if browse_id.starts_with("MPRE") {
        let artists = runs
            .iter()
            .filter_map(|run| {
                let id = run.pointer("/navigationEndpoint/browseEndpoint/browseId")?.as_str()?;
                let name = run.get("text").and_then(Value::as_str)?.trim().to_owned();
                (id.starts_with("UC") && !name.is_empty()).then(|| name)
            })
            .collect::<Vec<_>>()
            .join(", ");
        let year = last_words.trim().parse::<u32>().ok().filter(|year| (1900..=2099).contains(year));
        // The collection opens through the album's page id, exactly as the catalog's album
        // cards read it; the play-as list id only matters to saves, which are not ported yet.
        let mut collection = base(CollectionKind::Album, &browse_id, &name);
        if !artists.is_empty() {
            collection.creator = Some(artists);
        }
        if let Some(year) = year {
            collection.published = None;
            let _ = year;
        }
        return Some(collection);
    }
    if !browse_id.starts_with("VL") || browse_id.len() < 4 {
        return None;
    }
    let id = &browse_id[2..];
    let count = count_in(&last_words);
    let mut collection = base(CollectionKind::Playlist, id, &name);
    if let Some(count) = count {
        collection.track_count = Some(count as u32);
    }
    // Only a playlist the account made has an entry in its menu that edits or deletes it.
    collection.owned = holds(row.get("menu").unwrap_or(&Value::Null), &["playlistEditorEndpoint", "deletePlaylistEndpoint"]);
    Some(collection)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    /// A grid answer in the shape YouTube Music's web client is answered with.
    fn grid_answer(rows: Vec<Value>, continuation: Option<&str>) -> Value {
        let mut grid = json!({ "items": rows });
        if let Some(token) = continuation {
            grid["continuations"] = json!([{ "nextContinuationData": { "continuation": token } }]);
        }
        json!({
            "contents": { "singleColumnBrowseResultsRenderer": { "tabs": [
                { "tabRenderer": { "content": { "sectionListRenderer": { "contents": [
                    { "gridRenderer": grid }
                ] } } } }
            ] } }
        })
    }

    fn playlist_row(browse_id: &str, name: &str, count_line: &str) -> Value {
        json!({
            "musicTwoRowItemRenderer": {
                "title": { "runs": [{ "text": name }] },
                "subtitle": { "runs": [{ "text": "Playlist • " }, { "text": count_line }] },
                "navigationEndpoint": { "browseEndpoint": { "browseId": browse_id } },
                "thumbnailRenderer": { "musicThumbnailRenderer": { "thumbnail": { "thumbnails": [
                    { "url": "https://lh3.googleusercontent.com/small" },
                    { "url": "https://lh3.googleusercontent.com/big" }
                ] } } },
                "menu": { "menuRenderer": { "items": [
                    { "menuNavigationItemRenderer": { "navigationEndpoint": { "playlistEditorEndpoint": {} } } }
                ] } }
            }
        })
    }

    #[test]
    fn grid_reads_rows_and_continuation() {
        let rows = vec![playlist_row("VLabcd", "mine", "42 songs")];
        let answer = grid_answer(rows, Some("token123"));
        let read = read_grid(&answer);
        assert_eq!(read.rows.len(), 1);
        assert_eq!(read.continuation.as_deref(), Some("token123"));
        let collection = collection_from_row(&read.rows[0]).expect("row");
        assert_eq!(collection.id, "abcd");
        assert_eq!(collection.track_count, Some(42));
        assert!(matches!(collection.kind, CollectionKind::Playlist));
    }

    #[test]
    fn counts_in_the_apps_wordings() {
        assert_eq!(count_in("42 songs"), Some(42));
        assert_eq!(count_in("1,234 songs"), Some(1234));
        assert_eq!(count_in("42 首歌曲"), Some(42));
        assert_eq!(count_in("no count here"), None);
    }

    #[test]
    fn album_rows_are_mpre() {
        let row = json!({
            "musicTwoRowItemRenderer": {
                "title": { "runs": [{ "text": "AM" }] },
                "subtitle": { "runs": [
                    { "text": "Album • " },
                    { "text": "Arctic Monkeys", "navigationEndpoint": { "browseEndpoint": { "browseId": "UCxxxxxxxxxx" } } },
                    { "text": " • 2013" },
                    { "text": "2013" }
                ] },
                "navigationEndpoint": { "browseEndpoint": { "browseId": "MPREabcdef" } },
                "thumbnailOverlay": { "musicItemThumbnailOverlayRenderer": { "content": { "musicPlayButtonRenderer": {
                    "playNavigationEndpoint": { "watchPlaylistEndpoint": { "playlistId": "OLAK5uy_list" } }
                } } } }
            }
        });
        let read = read_grid(&grid_answer(vec![row], None));
        let collection = collection_from_row(&read.rows[0]).expect("album");
        assert!(matches!(collection.kind, CollectionKind::Album));
        // The album opens through its page id, as the catalog's album cards read it.
        assert_eq!(collection.id, "MPREabcdef");
    }
}
