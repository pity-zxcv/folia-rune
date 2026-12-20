//! Folia home groups, ported from Electron `library/core/home/foliaHomeModel.ts`:
//! the aggregated-playlist list of the home Folia tab (favorites first), with
//! the automatic cover pick of `getLocalCoverUrl` from `localHomeModel.ts`.
//! i18n strings are injected as plain labels.

/// A local song as the cover pick reads it.
#[derive(Debug, Clone, Default)]
pub struct CoverPickSong {
    pub id: String,
    pub added_at: i64,
    pub use_online_cover: bool,
    pub local_cover_asset_id: Option<String>,
    pub online_cover_url: Option<String>,
}

/// `getLocalCoverUrl` verbatim: the newest song that has any cover decides;
/// online-first when the song is marked so, local first otherwise. The
/// embedded-cover check uses the unresolved asset probe, the final local url
/// is resolved at size 512.
pub fn local_cover_url(
    songs: &[CoverPickSong],
    cover_asset_url: &dyn Fn(Option<&str>, Option<u32>) -> Option<String>,
) -> Option<String> {
    let mut sorted: Vec<&CoverPickSong> = songs.iter().collect();
    sorted.sort_by_key(|song| -song.added_at);
    let preferred = sorted.iter().find(|song| {
        let has_embedded = cover_asset_url(song.local_cover_asset_id.as_deref(), None).is_some();
        if song.use_online_cover {
            song.online_cover_url.is_some() || has_embedded
        } else {
            has_embedded || song.online_cover_url.is_some()
        }
    })?;
    let local_url = cover_asset_url(preferred.local_cover_asset_id.as_deref(), Some(512));
    if preferred.use_online_cover {
        preferred.online_cover_url.clone().or(local_url)
    } else {
        local_url.or_else(|| preferred.online_cover_url.clone())
    }
}

/// A Folia playlist summary as the home model reads it.
#[derive(Debug, Clone, Default)]
pub struct FoliaPlaylistHomeSummary {
    pub id: String,
    pub name: String,
    pub is_favorite: bool,
    /// 歌单最前面一段里的本地歌（自动封面用，有上限）。
    pub cover_local_song_ids: Option<Vec<String>>,
    pub entry_count: i64,
    pub cover_url: Option<String>,
}

/// One home group of the Folia tab (a playlist card).
#[derive(Debug, Clone, PartialEq)]
pub struct FoliaHomeGroup {
    pub name: String,
    /// 自动封面从 coverLocalSongIds 里挑；没有时用歌单前面第一首带封面的条目的那张。
    pub cover_url: Option<String>,
    pub id: String,
    pub playlist_id: String,
    /// 曲库里已经找不到的本地歌不算。
    pub track_count: i64,
    pub description: String,
    pub is_virtual: bool,
    /// 摘要记着的那段里、曲库中还在的本地歌（封面用）。
    pub head_song_ids: Vec<String>,
}

/// `buildFoliaHomeGroups` verbatim: 「我喜欢的音乐」在最前，其余按歌单自己的先后。
/// `favorite_label` renders `localMusic.favoritePlaylist`, `playlist_label` renders
/// `home.foliaPlaylist` (i18n in the host).
pub fn build_folia_home_groups(
    playlists: &[FoliaPlaylistHomeSummary],
    local_songs: &[CoverPickSong],
    favorite_label: &str,
    playlist_label: &str,
    cover_asset_url: &dyn Fn(Option<&str>, Option<u32>) -> Option<String>,
) -> Vec<FoliaHomeGroup> {
    let mut ordered: Vec<&FoliaPlaylistHomeSummary> = playlists.iter().filter(|playlist| playlist.is_favorite).collect();
    ordered.extend(playlists.iter().filter(|playlist| !playlist.is_favorite));
    ordered
        .into_iter()
        .map(|playlist| {
            let head_ids = playlist.cover_local_song_ids.clone().unwrap_or_default();
            let playlist_songs: Vec<&CoverPickSong> = head_ids
                .iter()
                .filter_map(|song_id| local_songs.iter().find(|song| song.id == *song_id))
                .collect();
            let owned: Vec<CoverPickSong> = playlist_songs.iter().map(|song| (*song).clone()).collect();
            let cover = local_cover_url(&owned, cover_asset_url).or_else(|| playlist.cover_url.clone());
            FoliaHomeGroup {
                name: if playlist.is_favorite { favorite_label.to_owned() } else { playlist.name.clone() },
                cover_url: cover,
                id: format!("playlist-{}", playlist.id),
                playlist_id: playlist.id.clone(),
                track_count: playlist.entry_count - (head_ids.len() - playlist_songs.len()) as i64,
                description: if playlist.is_favorite { favorite_label.to_owned() } else { playlist_label.to_owned() },
                is_virtual: playlist.is_favorite,
                head_song_ids: playlist_songs.iter().map(|song| song.id.clone()).collect(),
            }
        })
        .collect()
}

/// Folia 页右上角的动作。
#[derive(Debug, Clone, PartialEq)]
pub struct FoliaHomeAction {
    pub id: &'static str,
    pub label_key: &'static str,
    pub title_key: Option<&'static str>,
    pub pending: bool,
    pub disabled: bool,
}

/// `resolveFoliaHomeActions` verbatim: 新建、调整顺序（除「我喜欢的音乐」外
/// 至少两张才有意义）、导入（进行中转圈并禁用）、打开速记簿。
pub fn resolve_folia_home_actions(reorderable_count: usize, importing_playlist: bool) -> Vec<FoliaHomeAction> {
    vec![
        FoliaHomeAction { id: "folia-new-playlist", label_key: "localMusic.createPlaylist", title_key: None, pending: false, disabled: false },
        FoliaHomeAction {
            id: "folia-reorder-playlists",
            label_key: "home.foliaReorderPlaylists",
            title_key: None,
            pending: false,
            disabled: reorderable_count < 2,
        },
        FoliaHomeAction {
            id: "folia-import-playlist",
            label_key: if importing_playlist { "localMusic.importingPlaylist" } else { "localMusic.importPlaylist" },
            title_key: Some("localMusic.importPlaylist"),
            pending: importing_playlist,
            disabled: importing_playlist,
        },
        FoliaHomeAction { id: "folia-open-scratchpad", label_key: "scratchpad.open", title_key: None, pending: false, disabled: false },
    ]
}
