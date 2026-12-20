// crates/folia-omni/src/providers/ytm/web_explore.rs
// The explore page of the account of the web sign-in — upstream `webExplore.cjs` in Rust.
// YouTube Music's own pages as its web client is given them: the home feed comes first,
// a part a request; after its last part the explore page and the charts page, a page each.
// Documented divergences from upstream: the omni contract walks the whole sequence and
// answers all sections at once (upstream pages lazily); a mix carries no `mix` mark and the
// liked-music list no `isLiked` (the omni Collection has neither field); a wide cover is
// answered as the plain cover (omni carries no wideCoverUrl).

use serde_json::Value;

use crate::{Collection, CollectionKind, ExploreEntry, ExploreSection, Shelf, Track};

pub const HOME: &str = "FEmusic_home";
/// The pages after the home feed, in this order, asked for by their name as upstream.
pub const LATER_PAGES: [&str; 2] = ["FEmusic_explore", "FEmusic_charts"];

fn text_of(node: &Value) -> String {
    node.get("runs")
        .and_then(Value::as_array)
        .map(|runs| runs.iter().filter_map(|run| run.get("text").and_then(Value::as_str)).collect::<String>())
        .unwrap_or_default()
        .trim()
        .to_string()
}

fn page_type_of(endpoint: &Value) -> &str {
    endpoint
        .pointer("/browseEndpoint/browseEndpointContextSupportedConfigs/browseEndpointContextMusicConfig/pageType")
        .and_then(Value::as_str)
        .unwrap_or("")
}

fn is_artist_id(id: &str) -> bool {
    id.len() >= 12 && id.len() <= 64 && id.starts_with("UC") && id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
}

fn is_list_id(id: &str) -> bool {
    id.len() >= 2 && id.len() <= 128 && id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
}

// The artists a line names with a link to an artist's page; a name the line gives without
// a link cannot be told from the words around it, exactly as upstream.
fn artists_of(line: Option<&Value>) -> Vec<folia_core::ArtistRef> {
    line.and_then(|line| line.get("runs"))
        .and_then(Value::as_array)
        .map(|runs| {
            runs.iter()
                .filter(|run| {
                    let id = run.pointer("/navigationEndpoint/browseEndpoint/browseId").and_then(Value::as_str).unwrap_or("");
                    is_artist_id(id) && run.get("text").and_then(Value::as_str).map(str::trim).is_some_and(|t| !t.is_empty())
                })
                .map(|run| {
                    let endpoint = run.get("navigationEndpoint").cloned().unwrap_or(Value::Null);
                    let id = if page_type_of(&endpoint) == "MUSIC_PAGE_TYPE_ARTIST" {
                        endpoint.pointer("/browseEndpoint/browseId").and_then(Value::as_str).unwrap_or("").to_string()
                    } else {
                        String::new()
                    };
                    folia_core::ArtistRef {
                        name: run.get("text").and_then(Value::as_str).unwrap_or("").trim().to_string(),
                        id,
                    }
                })
                .collect()
        })
        .unwrap_or_default()
}

fn thumbnail_url(thumbnails: Option<&Value>) -> Option<String> {
    let list = thumbnails?.as_array()?;
    // The catalog's thumbnailUrl: the widest picture of the set.
    list.iter()
        .filter_map(|picture| {
            let url = picture.get("url").and_then(Value::as_str)?;
            let width = picture.get("width").and_then(Value::as_u64).unwrap_or(0);
            Some((width, url))
        })
        .max_by_key(|(width, _)| *width)
        .map(|(_, url)| url.to_string())
}

// An otherwise empty collection in this provider's name.
fn blank_collection() -> Collection {
    Collection {
        provider: "ytm".to_string(),
        id: String::new(),
        kind: CollectionKind::Playlist,
        name: String::new(),
        cover_url: None,
        track_count: None,
        album_count: None,
        creator: None,
        description: None,
        published: None,
        play_count: None,
        owned: false,
        rank_range: None,
        updated_at: None,
        tracks_updated_at: None,
    }
}

// What an entry stands for, told by where it leads — upstream `entryLeadingTo`.
fn entry_leading_to(endpoint: &Value, name: &str, cover_url: Option<String>, artists: Vec<folia_core::ArtistRef>, album_line: Option<&Value>) -> Option<ExploreEntry> {
    if let Some(video_id) = endpoint.pointer("/watchEndpoint/videoId").and_then(Value::as_str) {
        if !super::is_video_id(video_id) {
            return None;
        }
        let album_id = album_line
            .and_then(|line| line.get("runs"))
            .and_then(Value::as_array)
            .and_then(|runs| {
                runs.iter()
                    .find(|run| page_type_of(run.get("navigationEndpoint").unwrap_or(&Value::Null)) == "MUSIC_PAGE_TYPE_ALBUM")
                    .and_then(|run| run.pointer("/navigationEndpoint/browseEndpoint/browseId"))
                    .and_then(Value::as_str)
            })
            .unwrap_or("")
            .to_string();
        let album_name = (!album_id.is_empty()).then(|| text_of(album_line.unwrap_or(&Value::Null))).filter(|text| !text.is_empty());
        let online = folia_core::OnlineId { provider: "ytm".to_string(), id: video_id.to_string() };
        return Some(ExploreEntry::Song(Track {
            id: online.track_id(),
            title: name.to_string(),
            artist: (!artists.is_empty()).then(|| artists.iter().map(|artist| artist.name.as_str()).collect::<Vec<_>>().join(" / ")),
            album: album_name,
            cover_url,
            online: Some(online),
            online_info: Some(folia_core::OnlineTrackInfo { artists, album_id, ..Default::default() }),
            ..Track::default()
        }));
    }
    if let Some(played) = endpoint.pointer("/watchPlaylistEndpoint/playlistId").and_then(Value::as_str) {
        if !is_list_id(played) {
            return None;
        }
        return Some(ExploreEntry::Collection(Collection {
            provider: "ytm".to_string(),
            id: played.to_string(),
            kind: CollectionKind::Playlist,
            name: name.to_string(),
            cover_url,
            ..blank_collection()
        }));
    }
    let id = endpoint.pointer("/browseEndpoint/browseId").and_then(Value::as_str)?;
    match page_type_of(endpoint) {
        "MUSIC_PAGE_TYPE_ALBUM" if id.starts_with("MPRE") && is_list_id(id) => Some(ExploreEntry::Collection(Collection {
            provider: "ytm".to_string(),
            id: id.to_string(),
            kind: CollectionKind::Album,
            name: name.to_string(),
            cover_url,
            ..blank_collection()
        })),
        // A playlist's page is named VL and the list's id; LM is the liked-music list.
        "MUSIC_PAGE_TYPE_PLAYLIST" if id.starts_with("VL") && is_list_id(&id[2..]) => Some(ExploreEntry::Collection(Collection {
            provider: "ytm".to_string(),
            id: id[2..].to_string(),
            kind: CollectionKind::Playlist,
            name: name.to_string(),
            cover_url,
            ..blank_collection()
        })),
        "MUSIC_PAGE_TYPE_ARTIST" if is_artist_id(id) => Some(ExploreEntry::Collection(Collection {
            provider: "ytm".to_string(),
            id: id.to_string(),
            kind: CollectionKind::Artist,
            name: name.to_string(),
            cover_url,
            ..blank_collection()
        })),
        _ => None,
    }
}

// One entry of a shelf as an item of the explore page — upstream `exploreItemFromEntry`.
pub fn explore_item_from_entry(entry: &Value) -> Option<ExploreEntry> {
    let card = entry.get("musicTwoRowItemRenderer");
    let row = entry.get("musicResponsiveListItemRenderer");
    let columns: Vec<&Value> = row
        .and_then(|row| row.get("flexColumns"))
        .and_then(Value::as_array)
        .map(|columns| {
            columns
                .iter()
                .filter_map(|column| column.pointer("/musicResponsiveListItemFlexColumnRenderer/text"))
                .collect()
        })
        .unwrap_or_default();
    let title = card
        .and_then(|card| card.get("title"))
        .or_else(|| columns.first().copied())?;
    let name = text_of(title);
    // The row of a song leads nowhere itself: its title does.
    let holder = card.or(row)?;
    let endpoint = holder
        .get("navigationEndpoint")
        .or_else(|| title.pointer("/runs/0/navigationEndpoint"))?;
    if name.is_empty() {
        return None;
    }
    let thumbnails = card
        .and_then(|card| card.pointer("/thumbnailRenderer/musicThumbnailRenderer/thumbnail/thumbnails"))
        .or_else(|| row.and_then(|row| row.pointer("/thumbnail/musicThumbnailRenderer/thumbnail/thumbnails")));
    let cover_url = thumbnail_url(thumbnails);
    let subtitle = card.and_then(|card| card.get("subtitle")).or_else(|| columns.get(1).copied());
    entry_leading_to(endpoint, &name, cover_url, artists_of(subtitle), columns.get(2).copied())
}

pub struct ShelfRead {
    pub title: String,
    pub items: Vec<ExploreEntry>,
}

pub struct ShelvesRead {
    pub shelves: Vec<ShelfRead>,
    pub continuation: Option<String>,
}

// The shelves of one answer in page order — upstream `readWebShelves`. A first answer keeps
// its shelves under the page's one tab, a further part under `continuationContents`.
pub fn read_web_shelves(data: &Value) -> ShelvesRead {
    let list = data
        .pointer("/contents/singleColumnBrowseResultsRenderer/tabs/0/tabRenderer/content/sectionListRenderer")
        .or_else(|| data.pointer("/continuationContents/sectionListContinuation"));
    let mut shelves = Vec::new();
    if let Some(contents) = list.and_then(|list| list.get("contents")).and_then(Value::as_array) {
        for shelf in contents {
            let Some(carousel) = shelf.get("musicCarouselShelfRenderer") else { continue };
            let items: Vec<ExploreEntry> = carousel
                .get("contents")
                .and_then(Value::as_array)
                .map(|entries| entries.iter().filter_map(explore_item_from_entry).collect())
                .unwrap_or_default();
            if items.is_empty() {
                continue;
            }
            shelves.push(ShelfRead {
                title: text_of(carousel.pointer("/header/musicCarouselShelfBasicHeaderRenderer/title").unwrap_or(&Value::Null)),
                items,
            });
        }
    }
    let continuation = list
        .and_then(|list| list.pointer("/continuations/0/nextContinuationData/continuation"))
        .and_then(Value::as_str)
        .filter(|token| !token.is_empty())
        .map(str::to_string);
    ShelvesRead { shelves, continuation }
}

// A shelf by its heading and its entries, in whatever order they come — upstream `shelfKey`.
fn shelf_key(title: &str, items: &[ExploreEntry]) -> String {
    let mut marks: Vec<String> = items
        .iter()
        .map(|entry| match entry {
            ExploreEntry::Song(song) => format!("song:{}", song.id),
            ExploreEntry::Collection(collection) => format!("{:?}:{}", collection.kind, collection.id),
        })
        .collect();
    marks.sort();
    format!("{title}\u{0}{}", marks.join("\u{0}"))
}

/// One page of the sequence read into sections — upstream `webExplore.page` folded over the
/// omni contract's all-at-once answer: the home feed's parts followed by continuation, then
/// the explore page and the charts page by name. A shelf met before is not answered again.
pub struct WebExplore {
    answered: std::collections::HashSet<String>,
    pub sections: Vec<ShelfRead>,
}

impl WebExplore {
    pub fn new() -> Self {
        Self { answered: std::collections::HashSet::new(), sections: Vec::new() }
    }

    /// Fold one raw answer in; answers the continuation the page sequence follows next,
    /// or `None` at the last page. `continuation` is the token this answer was asked with
    /// (None for the feed's start); a later-page name is followed by the next name, exactly
    /// as upstream.
    pub fn fold(&mut self, data: &Value, asked_with: Option<&str>) -> Option<String> {
        let read = read_web_shelves(data);
        for shelf in read.shelves {
            let key = shelf_key(&shelf.title, &shelf.items);
            if self.answered.insert(key) {
                self.sections.push(shelf);
            }
        }
        let later = asked_with.and_then(|token| LATER_PAGES.iter().position(|name| *name == token));
        match later {
            Some(index) => LATER_PAGES.get(index + 1).map(|name| name.to_string()),
            None => match (asked_with, read.continuation) {
                // The feed names its own further part; after its last part, the first later page.
                (None, Some(token)) => Some(token),
                (None, None) => Some(LATER_PAGES[0].to_string()),
                (Some(_), Some(token)) => Some(token),
                (Some(_), None) => Some(LATER_PAGES[0].to_string()),
            },
        }
    }
}

/// The read sections as the omni explore answer's sections.
pub fn into_sections(read: WebExplore) -> Vec<ExploreSection> {
    read.sections
        .into_iter()
        .enumerate()
        .map(|(index, shelf)| ExploreSection {
            key: format!("ytm-web-{index}"),
            shelf: Shelf::Block(shelf.title),
            entries: shelf.items,
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn card_song(video_id: &str, name: &str) -> Value {
        json!({
            "musicTwoRowItemRenderer": {
                "title": { "runs": [{ "text": name }] },
                "navigationEndpoint": { "watchEndpoint": { "videoId": video_id } },
                "thumbnailRenderer": { "musicThumbnailRenderer": { "thumbnail": { "thumbnails": [
                    { "url": "small.jpg", "width": 60, "height": 60 },
                    { "url": "big.jpg", "width": 544, "height": 544 }
                ] } } }
            }
        })
    }

    fn shelves_answer(carousel_contents: Vec<Value>, continuation: Option<&str>, under_tab: bool) -> Value {
        let mut shelf = json!({
            "musicCarouselShelfRenderer": {
                "header": { "musicCarouselShelfBasicHeaderRenderer": { "title": { "runs": [{ "text": "Listen again" }] } } },
                "contents": carousel_contents
            }
        });
        let mut list = json!({ "contents": [shelf.clone()] });
        if let Some(token) = continuation {
            list["continuations"] = json!([{ "nextContinuationData": { "continuation": token } }]);
        }
        shelf["x"] = json!(null);
        if under_tab {
            json!({ "contents": { "singleColumnBrowseResultsRenderer": { "tabs": [
                { "tabRenderer": { "content": { "sectionListRenderer": list } } }
            ] } } })
        } else {
            json!({ "continuationContents": { "sectionListContinuation": list } })
        }
    }

    #[test]
    fn reads_a_card_song_with_its_cover_and_endpoint() {
        let answer = shelves_answer(vec![card_song("dQw4w9WgXcQ", "Never Gonna Give You Up")], None, true);
        let read = read_web_shelves(&answer);
        assert_eq!(read.shelves.len(), 1);
        assert_eq!(read.shelves[0].title, "Listen again");
        let ExploreEntry::Song(song) = &read.shelves[0].items[0] else { panic!("a song") };
        assert_eq!(song.online.as_ref().map(|online| online.id.as_str()), Some("dQw4w9WgXcQ"));
        assert_eq!(song.title, "Never Gonna Give You Up");
        assert_eq!(song.cover_url.as_deref(), Some("big.jpg"));
    }

    #[test]
    fn reads_album_playlist_and_artist_pages_by_their_type() {
        let entries = vec![
            json!({ "musicTwoRowItemRenderer": {
                "title": { "runs": [{ "text": "Album" }] },
                "navigationEndpoint": { "browseEndpoint": { "browseId": "MPREabcdefgh", "browseEndpointContextSupportedConfigs": { "browseEndpointContextMusicConfig": { "pageType": "MUSIC_PAGE_TYPE_ALBUM" } } } }
            } }),
            json!({ "musicTwoRowItemRenderer": {
                "title": { "runs": [{ "text": "Playlist" }] },
                "navigationEndpoint": { "browseEndpoint": { "browseId": "VLPLlist-id", "browseEndpointContextSupportedConfigs": { "browseEndpointContextMusicConfig": { "pageType": "MUSIC_PAGE_TYPE_PLAYLIST" } } } }
            } }),
            json!({ "musicTwoRowItemRenderer": {
                "title": { "runs": [{ "text": "Artist" }] },
                "navigationEndpoint": { "browseEndpoint": { "browseId": "UCabcdefghij", "browseEndpointContextSupportedConfigs": { "browseEndpointContextMusicConfig": { "pageType": "MUSIC_PAGE_TYPE_ARTIST" } } } }
            } }),
        ];
        let answer = shelves_answer(entries, None, true);
        let read = read_web_shelves(&answer);
        assert_eq!(read.shelves[0].items.len(), 3);
        let kinds: Vec<CollectionKind> = read.shelves[0].items.iter().map(|entry| match entry {
            ExploreEntry::Collection(collection) => collection.kind.clone(),
            _ => panic!("collections"),
        }).collect();
        assert_eq!(kinds, vec![CollectionKind::Album, CollectionKind::Playlist, CollectionKind::Artist]);
        let ExploreEntry::Collection(playlist) = &read.shelves[0].items[1] else { panic!() };
        assert_eq!(playlist.id, "PLlist-id");
    }

    #[test]
    fn the_sequence_walks_feed_parts_then_the_named_pages() {
        let first = shelves_answer(vec![card_song("aaaaaaaaaaa", "One")], Some("token-a"), true);
        let part = shelves_answer(vec![card_song("bbbbbbbbbbb", "Two")], None, false);
        let explore = shelves_answer(vec![card_song("ccccccccccc", "Three")], None, true);
        let mut walk = WebExplore::new();
        let next = walk.fold(&first, None);
        assert_eq!(next.as_deref(), Some("token-a"));
        let next = walk.fold(&part, Some("token-a"));
        assert_eq!(next.as_deref(), Some("FEmusic_explore"));
        let next = walk.fold(&explore, Some("FEmusic_explore"));
        assert_eq!(next.as_deref(), Some("FEmusic_charts"));
        assert_eq!(walk.sections.len(), 3);
    }

    #[test]
    fn a_shelf_met_before_is_not_answered_again() {
        let first = shelves_answer(vec![card_song("aaaaaaaaaaa", "One")], Some("token-a"), true);
        let same = shelves_answer(vec![card_song("aaaaaaaaaaa", "One")], None, false);
        let mut walk = WebExplore::new();
        walk.fold(&first, None);
        walk.fold(&same, Some("token-a"));
        assert_eq!(walk.sections.len(), 1);
    }
}
