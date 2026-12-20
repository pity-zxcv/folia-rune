//! Local collection custom-cover pure rules, ported verbatim from Electron
//! `library/core/collection/cover/localCollectionCover.ts`: which key a
//! collection's cover is remembered under, when it overrides the automatic
//! cover, where poster.png is looked for, and the pick-a-song-cover list.
//! Storage and runtime URLs are the host's; only keys and rules live here.

use std::collections::HashMap;

/// 判定一个本地集合身份需要的字段。
#[derive(Debug, Clone, Default, PartialEq)]
pub struct LocalCollectionCoverTarget {
    pub kind: String,
    pub id: String,
    pub entity_id: Option<String>,
    pub playlist_id: Option<String>,
    pub name: Option<String>,
    pub is_virtual: bool,
}

fn strip_prefix<'a>(value: &'a str, prefix: &str) -> &'a str {
    value.strip_prefix(prefix).unwrap_or(value)
}

/// 自定义封面的键；不能设的集合（歌手、在线 / Navidrome 的类型）为 None。
/// - 文件夹：分组 id `folder-<相对根的路径>` 去掉前缀（「全部歌曲」是固定的 `__all-songs__`）；
/// - 专辑：曲库实体 id，没有实体 id 的旧分组退回分组 id；
/// - 歌单：本地歌单 id（创建时生成，改名不变）。
pub fn local_collection_cover_key(target: &LocalCollectionCoverTarget) -> Option<String> {
    let id = target.id.as_str();
    match target.kind.as_str() {
        "folder" => Some(format!("folder:{}", strip_prefix(id, "folder-"))),
        "album" => Some(format!("album:{}", target.entity_id.as_deref().filter(|id| !id.is_empty()).unwrap_or(id))),
        "playlist" => Some(format!(
            "playlist:{}",
            target.playlist_id.as_deref().filter(|id| !id.is_empty()).unwrap_or_else(|| strip_prefix(id, "playlist-"))
        )),
        _ => None,
    }
}

/// 这个集合能不能设自定义封面。
pub fn supports_local_collection_cover(target: &LocalCollectionCoverTarget) -> bool {
    local_collection_cover_key(target).is_some()
}

/// 集合实际显示的封面：设了自定义封面就是它，否则是自动封面。
pub fn resolve_local_collection_cover<'a>(
    target: &LocalCollectionCoverTarget,
    automatic_cover_url: Option<&'a str>,
    overrides: &'a HashMap<String, String>,
) -> Option<&'a str> {
    let key = local_collection_cover_key(target);
    key.and_then(|key| overrides.get(&key).map(String::as_str)).or(automatic_cover_url)
}

/// 一组带封面的条目按各自的键换上自定义封面；没有一个要换时返回原数组
/// （memo 的下游不白算）——the port returns `(items, changed)`.
pub fn apply_cover_overrides<T: Clone>(
    items: &[T],
    key_of: impl Fn(&T) -> Option<String>,
    cover_of: impl Fn(&T) -> Option<String>,
    with_cover: impl Fn(&T, String) -> T,
    overrides: &HashMap<String, String>,
) -> (Vec<T>, bool) {
    if overrides.is_empty() {
        return (items.to_vec(), false);
    }
    let mut changed = false;
    let next: Vec<T> = items
        .iter()
        .map(|item| {
            let override_url = key_of(item).and_then(|key| overrides.get(&key).cloned());
            match override_url {
                Some(url) if Some(url.as_str()) != cover_of(item).as_deref() => {
                    changed = true;
                    with_cover(item, url)
                }
                _ => item.clone(),
            }
        })
        .collect();
    (next, changed)
}

/// 本地歌手页的专辑换上自定义封面：专辑条目的 id 就是曲库里专辑实体的 id。
pub fn artist_album_cover_key(album_id: &str) -> Option<String> {
    local_collection_cover_key(&LocalCollectionCoverTarget {
        kind: "album".to_owned(),
        id: album_id.to_owned(),
        entity_id: Some(album_id.to_owned()),
        ..Default::default()
    })
}

/// poster.png 去哪个文件夹找（曲库里的文件夹路径，含根文件夹名）；没有对应
/// 文件夹时为 None。文件夹就是它自己（「全部歌曲」没有）；专辑只有在它的歌
/// 全都在同一个文件夹里时才算有；歌单没有。
pub fn resolve_local_collection_poster_folder(target: &LocalCollectionCoverTarget, song_folder_names: &[Option<&str>]) -> Option<String> {
    if target.kind == "folder" {
        if target.is_virtual {
            return None;
        }
        let folder = strip_prefix(target.id.as_str(), "folder-");
        if !folder.is_empty() {
            return Some(folder.to_owned());
        }
        return target.name.clone().filter(|name| !name.is_empty());
    }
    if target.kind != "album" || song_folder_names.is_empty() {
        return None;
    }
    let folder = song_folder_names[0]?;
    if song_folder_names.iter().all(|name| *name == Some(folder)) {
        Some(folder.to_owned())
    } else {
        None
    }
}

/// 用歌曲封面时，一首歌拿哪张图：与自动封面同一条偏好（选了在线封面的先在线，否则先本地）。
pub fn resolve_local_song_cover_candidates(
    use_online_cover: bool,
    local_cover: Option<String>,
    online_cover: Option<String>,
) -> Vec<String> {
    let ordered: Vec<Option<String>> = if use_online_cover { vec![online_cover, local_cover] } else { vec![local_cover, online_cover] };
    ordered.into_iter().flatten().collect()
}

/// 「用一首歌的封面」列表里的一项。
#[derive(Debug, Clone, PartialEq)]
pub struct LocalSongCoverPick {
    pub song_id: String,
    pub title: String,
    pub cover_url: String,
    pub song_count: u32,
}

/// 候选歌 → 可选的封面，按歌的顺序；没有封面的歌不列，首选同一张图的歌合成一项。
/// Input per song: (id, title, covers by preference, thumbnail).
pub fn build_cover_picks(songs: &[(String, String, Vec<String>, Option<String>)]) -> Vec<LocalSongCoverPick> {
    let mut picks: Vec<(String, LocalSongCoverPick)> = Vec::new();
    for (id, title, covers, thumbnail) in songs {
        let Some(identity) = covers.first() else { continue };
        if let Some((_, pick)) = picks.iter_mut().find(|(key, _)| key == identity) {
            pick.song_count += 1;
            continue;
        }
        picks.push((
            identity.clone(),
            LocalSongCoverPick {
                song_id: id.clone(),
                title: title.clone(),
                cover_url: thumbnail.clone().unwrap_or_else(|| identity.clone()),
                song_count: 1,
            },
        ));
    }
    picks.into_iter().map(|(_, pick)| pick).collect()
}
