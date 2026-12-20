// Bridge from a live folia-mods-runtime source registration to Omni's runtime-neutral backend trait.

use std::sync::Arc;

use folia_core::{ArtistRef, AudioQuality, ChorusRange, OnlineId, OnlineTrackInfo, ReplayGain, Track};
use folia_mods_runtime::{ModRuntime, RuntimeError, SourceRegistration, SourceRuntimeState};
use serde_json::{Value, json};

use crate::folium_adapter::{FoliumAdapterCapabilities, FoliumProviderAdapter, FoliumSourceBackend};
use crate::SongDetailLookup;
use crate::{
    Account, AudioSource, BoxFuture, Collection, CollectionDetail, CollectionKind, ExploreEntry, ExploreSection,
    OmniError, Page, ProviderLyrics, RadioFeed, Shelf,
};

/// A live JavaScript-backed Folium source. Every call is capability-checked in the owner runtime and crosses
/// the worker boundary as JSON; no executable object is exposed to Omni.
/// Loopback base of the app's mod-media bridge (folia-app-rune
/// mod_media_bridge). Upstream serves `folia-mod://` inside Chromium's
/// privileged protocol handler; this port has no Chromium, so audio URLs of
/// that scheme are rewritten to the loopback bridge the shell serves, and the
/// omni pipeline fetches them like any HTTP stream. Set once at shell startup.
static MEDIA_BRIDGE_BASE: std::sync::RwLock<Option<String>> = std::sync::RwLock::new(None);

pub fn set_media_bridge_base(base: Option<String>) {
    *MEDIA_BRIDGE_BASE.write().unwrap_or_else(|error| error.into_inner()) = base;
}

/// Decoded `data:` audio payloads the bridge serves, keyed by token. Chromium
/// plays data: URLs in <audio> natively; reqwest cannot fetch them, so the
/// rewrite moves the bytes here and hands the pipeline a bridge URL instead.
/// Entries are small (generated tones, previews) and die with the process.
static DATA_URL_PAYLOADS: std::sync::RwLock<std::collections::BTreeMap<String, (String, Vec<u8>)>> =
    std::sync::RwLock::new(std::collections::BTreeMap::new());

/// The bridge reads a registered data: payload back out (content type, bytes).
pub fn data_url_payload(token: &str) -> Option<(String, Vec<u8>)> {
    DATA_URL_PAYLOADS.read().unwrap_or_else(|error| error.into_inner()).get(token).cloned()
}

fn base64_decode(text: &str) -> Option<Vec<u8>> {
    const TABLE: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut lookup = [255u8; 256];
    for (index, byte) in TABLE.iter().enumerate() {
        lookup[*byte as usize] = index as u8;
    }
    let mut out = Vec::with_capacity(text.len() * 3 / 4);
    let mut buffer = 0u32;
    let mut bits = 0u32;
    for byte in text.bytes() {
        if byte == b'=' {
            break;
        }
        let value = lookup[byte as usize];
        if value == 255 {
            continue;
        }
        buffer = (buffer << 6) | value as u32;
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push((buffer >> bits) as u8);
        }
    }
    Some(out)
}

/// `data:<mime>;base64,<payload>` becomes `<base>/data/<token>` with the bytes
/// in the shared registry; anything unparseable passes through untouched.
fn rewrite_data_url(url: &str) -> Option<String> {
    let rest = url.strip_prefix("data:")?;
    let base = MEDIA_BRIDGE_BASE.read().unwrap_or_else(|error| error.into_inner()).clone()?;
    let (meta, payload) = rest.split_once(',')?;
    if !meta.ends_with(";base64") {
        return None;
    }
    let mime = meta.strip_suffix(";base64").unwrap_or(meta).to_owned();
    let bytes = base64_decode(payload)?;
    // Keyed by content, not a counter: the same tone URL rewrites to the same
    // bridge address, and the table never grows duplicates.
    let token = format!("{:x}", bytes.len() as u64 * 2654435761_u64 ^ bytes.first().copied().unwrap_or(0) as u64 ^ ((bytes.last().copied().unwrap_or(0) as u64) << 8) ^ payload.len() as u64);
    DATA_URL_PAYLOADS.write().unwrap_or_else(|error| error.into_inner()).insert(token.clone(), (mime, bytes));
    Some(format!("{base}/data/{token}"))
}

/// `folia-mod://<modId>/_media/<name>/<rest>?<query>` becomes
/// `<base>/m/<modId>/<name>/<rest>?<query>` — the bridge's rewrite form. Any
/// other scheme passes through untouched.
pub fn rewrite_mod_media_url(url: &str) -> String {
    if url.starts_with("data:") {
        if let Some(rewritten) = rewrite_data_url(url) {
            return rewritten;
        }
        return url.to_owned();
    }
    let Some(rest) = url.strip_prefix("folia-mod://") else { return url.to_owned() };
    let Some(base) = MEDIA_BRIDGE_BASE.read().unwrap_or_else(|error| error.into_inner()).clone() else {
        return url.to_owned();
    };
    let (path_part, query_part) = match rest.split_once('?') {
        Some((path, query)) => (path, query),
        None => (rest, ""),
    };
    let (mod_id, media_path) = match path_part.split_once('/') {
        Some((mod_id, path)) => (mod_id, path),
        None => (path_part, ""),
    };
    let media_path = media_path.strip_prefix("_media/").unwrap_or(media_path);
    let mut rewritten = format!("{base}/m/{mod_id}/{media_path}");
    if !query_part.is_empty() {
        rewritten.push('?');
        rewritten.push_str(query_part);
    }
    rewritten
}

#[derive(Clone)]
pub struct RuntimeFoliumSourceBackend {
    runtime: ModRuntime,
    source: SourceRegistration,
    availability_configured: Arc<std::sync::Mutex<Option<bool>>>,
}

impl RuntimeFoliumSourceBackend {
    pub fn new(runtime: ModRuntime, source: SourceRegistration) -> Self {
        Self { runtime, source, availability_configured: Arc::new(std::sync::Mutex::new(None)) }
    }

    fn current_source(&self) -> Option<SourceRegistration> {
        self.runtime.source_registration(&self.source.token)
    }

    fn supports(&self, capability: &str) -> bool {
        self.current_source().is_some_and(|source| {
            source.state != SourceRuntimeState::Disabled && source.supported_capabilities.contains(capability)
        })
    }

    fn supports_member(&self, capability: &str, member: &str) -> bool {
        self.current_source().is_some_and(|source| {
            self.supports(capability)
                && source
                    .capabilities
                    .get(capability)
                    .is_some_and(|members| members.iter().any(|candidate| candidate == member))
        })
    }

    async fn invoke(
        &self,
        capability: &'static str,
        member: &'static str,
        args: Vec<Value>,
    ) -> Result<Value, OmniError> {
        if capability != "$source" && !self.supports(capability) {
            return Err(OmniError::Unsupported("Folium source capability"));
        }
        let Some(source) = self.current_source() else {
            return Err(OmniError::Unsupported("Folium source capability"));
        };
        let runtime = self.runtime.clone();
        tokio::task::spawn_blocking(move || runtime.invoke_source(&source, capability, member, args))
            .await
            .map_err(|_| OmniError::Response("Folium source worker disappeared".to_owned()))?
            .map_err(omni_error)
    }

    async fn song_value(&self, song: &OnlineId) -> Value {
        if self.supports("songs@1") {
            if let Ok(value) = self.invoke("songs@1", "getSong", vec![json!(song.id)]).await {
                if value.is_object() {
                    return value;
                }
            }
        }
        json!({"id": song.id, "title": "", "artists": []})
    }
}

impl FoliumSourceBackend for RuntimeFoliumSourceBackend {
    fn availability_configured(&self) -> bool {
        self.availability_configured.lock().unwrap_or_else(|error| error.into_inner()).unwrap_or(true)
    }

    fn refresh_availability<'a>(&'a self) -> BoxFuture<'a, ()> {
        Box::pin(async move {
            if !self.source.definition.pointer("/declarationMeta/checksAvailability").and_then(Value::as_bool).unwrap_or(false) {
                return;
            }
            let configured = self
                .invoke("$source", "getAvailability", vec![])
                .await
                .ok()
                .and_then(|value| value.as_object().cloned())
                .and_then(|object| object.get("configured").and_then(Value::as_bool))
                .unwrap_or(true);
            *self.availability_configured.lock().unwrap_or_else(|error| error.into_inner()) = Some(configured);
        })
    }

    fn search_songs<'a>(
        &'a self,
        query: &'a str,
        limit: u32,
        offset: u32,
    ) -> BoxFuture<'a, Result<Page<Track>, OmniError>> {
        Box::pin(async move {
            let value = self
                .invoke("search@1", "searchSongs", vec![json!(query), json!(limit), json!(offset), Value::Null])
                .await?;
            Ok(page_of_tracks(&value, offset, &self.source.host_id))
        })
    }

    fn search_albums<'a>(
        &'a self,
        query: &'a str,
        limit: u32,
        offset: u32,
    ) -> BoxFuture<'a, Result<Page<Collection>, OmniError>> {
        Box::pin(async move {
            let value = self
                .invoke("search@1", "searchAlbums", vec![json!(query), json!(limit), json!(offset), Value::Null])
                .await?;
            Ok(page_of_collections(&value, offset, &self.source.host_id))
        })
    }

    fn search_playlists<'a>(
        &'a self,
        query: &'a str,
        limit: u32,
        offset: u32,
    ) -> BoxFuture<'a, Result<Page<Collection>, OmniError>> {
        Box::pin(async move {
            let value = self
                .invoke("search@1", "searchPlaylists", vec![json!(query), json!(limit), json!(offset), Value::Null])
                .await?;
            Ok(page_of_collections(&value, offset, &self.source.host_id))
        })
    }

    fn song_detail<'a>(&'a self, id: &'a str) -> BoxFuture<'a, Result<Option<Track>, OmniError>> {
        Box::pin(async move {
            let value = self.invoke("songs@1", "getSong", vec![json!(id)]).await?;
            if value.is_null() {
                return Ok(None);
            }
            Ok(track_of(&value, &self.source.host_id))
        })
    }

    fn song_details<'a>(&'a self, ids: &'a [String]) -> BoxFuture<'a, Vec<SongDetailLookup>> {
        Box::pin(async move {
            if self.supports_member("songs@1", "getSongs") {
                let value = self.invoke("songs@1", "getSongs", vec![json!(ids)]).await;
                return match value {
                    Ok(value) => {
                        let items = value.as_array();
                        ids.iter().enumerate().map(|(index, _)| {
                            items
                                .and_then(|items| items.get(index))
                                .filter(|item| !item.is_null())
                                .and_then(|item| track_of(item, &self.source.host_id))
                                .map(SongDetailLookup::Found)
                                .unwrap_or(SongDetailLookup::Missing)
                        }).collect()
                    }
                    Err(error) => {
                        let mut lookups = Vec::with_capacity(ids.len());
                        for index in 0..ids.len() {
                            lookups.push(SongDetailLookup::Failed(if index == 0 { error_for_batch(&error, true) } else { error_for_batch(&error, false) }));
                        }
                        lookups
                    }
                };
            }
            let mut lookups = Vec::with_capacity(ids.len());
            for id in ids {
                lookups.push(match self.song_detail(id).await {
                    Ok(Some(track)) => SongDetailLookup::Found(track),
                    Ok(None) => SongDetailLookup::Missing,
                    Err(error) => SongDetailLookup::Failed(error),
                });
            }
            lookups
        })
    }

    fn song_availability<'a>(&'a self, track: &'a Track) -> BoxFuture<'a, Value> {
        Box::pin(async move {
            let input = source_track_value(track);
            let value = self.invoke("songs@1", "getAvailability", vec![input]).await;
            availability_value(value.ok())
        })
    }

    fn song_page_url<'a>(&'a self, track: &'a Track) -> BoxFuture<'a, Option<String>> {
        Box::pin(async move {
            if !self.supports_member("songs@1", "getPageUrl") {
                return None;
            }
            self.invoke("songs@1", "getPageUrl", vec![source_track_value(track)])
                .await
                .ok()
                .and_then(|value| value.as_str().filter(|url| !url.trim().is_empty()).map(str::to_owned))
        })
    }

    fn album_detail<'a>(&'a self, id: &'a str) -> BoxFuture<'a, Result<Option<Collection>, OmniError>> {
        Box::pin(async move {
            let value = self.invoke("catalog@1", "getAlbumDetail", vec![json!(id)]).await?;
            Ok((!value.is_null()).then(|| collection_of(&value, &self.source.host_id)).flatten())
        })
    }

    fn artist_detail<'a>(&'a self, id: &'a str) -> BoxFuture<'a, Result<Option<Collection>, OmniError>> {
        Box::pin(async move {
            let value = self.invoke("catalog@1", "getArtistDetail", vec![json!(id)]).await?;
            Ok((!value.is_null()).then(|| collection_of(&value, &self.source.host_id)).flatten())
        })
    }

    fn album_tracks<'a>(&'a self, id: &'a str, limit: u32, offset: u32) -> BoxFuture<'a, Result<Page<Track>, OmniError>> {
        Box::pin(async move {
            let value = self.invoke("catalog@1", "getAlbumTracks", vec![json!(id), json!(limit), json!(offset)]).await?;
            Ok(page_of_tracks(&value, offset, &self.source.host_id))
        })
    }

    fn artist_tracks<'a>(&'a self, id: &'a str, limit: u32, offset: u32) -> BoxFuture<'a, Result<Page<Track>, OmniError>> {
        Box::pin(async move {
            let value = self.invoke("catalog@1", "getArtistSongs", vec![json!(id), json!(limit), json!(offset)]).await?;
            Ok(page_of_tracks(&value, offset, &self.source.host_id))
        })
    }

    fn artist_albums<'a>(&'a self, id: &'a str, limit: u32, offset: u32) -> BoxFuture<'a, Result<Page<Collection>, OmniError>> {
        Box::pin(async move {
            let value = self.invoke("catalog@1", "getArtistAlbums", vec![json!(id), json!(limit), json!(offset)]).await?;
            Ok(page_of_collections(&value, offset, &self.source.host_id))
        })
    }

    fn playlist_tracks<'a>(&'a self, id: &'a str, limit: u32, offset: u32) -> BoxFuture<'a, Result<Page<Track>, OmniError>> {
        Box::pin(async move {
            let value = self.invoke("catalog@1", "getPlaylistTracks", vec![json!(id), json!(limit), json!(offset)]).await?;
            Ok(page_of_tracks(&value, offset, &self.source.host_id))
        })
    }

    fn cloud_tracks<'a>(&'a self, limit: u32, offset: u32) -> BoxFuture<'a, Result<Page<Track>, OmniError>> {
        Box::pin(async move {
            let value = self.invoke("catalog@1", "getCloudTracks", vec![json!(limit), json!(offset)]).await?;
            Ok(page_of_tracks(&value, offset, &self.source.host_id))
        })
    }

    fn listening_rank_tracks<'a>(&'a self, range: &'a str, limit: u32, offset: u32) -> BoxFuture<'a, Result<Page<Track>, OmniError>> {
        Box::pin(async move {
            let value = self.invoke("catalog@1", "getListeningRankTracks", vec![json!(range), json!(limit), json!(offset)]).await?;
            Ok(page_of_tracks(&value, offset, &self.source.host_id))
        })
    }

    fn subscription_status<'a>(&'a self, kind: &'a str, id: &'a str) -> BoxFuture<'a, Result<bool, OmniError>> {
        Box::pin(async move {
            let value = self.invoke("catalog@1", "getSubscriptionStatus", vec![json!(kind), json!(id)]).await?;
            Ok(value.as_bool().unwrap_or(false))
        })
    }

    fn resolve_catalog_refs<'a>(&'a self, song: Value) -> BoxFuture<'a, Result<Value, OmniError>> {
        Box::pin(async move { self.invoke("catalog@1", "resolveSongCatalogRefs", vec![song]).await })
    }

    fn collection_detail<'a>(
        &'a self,
        collection: &'a Collection,
    ) -> BoxFuture<'a, Result<CollectionDetail, OmniError>> {
        Box::pin(async move {
            let (detail_member, tracks_member) = match collection.kind {
                CollectionKind::Playlist => ("getPlaylistDetail", "getPlaylistTracks"),
                CollectionKind::Album => ("getAlbumDetail", "getAlbumTracks"),
                _ => return Err(OmniError::Unsupported("Folium collection kind")),
            };
            let detail = self.invoke("catalog@1", detail_member, vec![json!(collection.id)]).await?;
            let tracks_value =
                self.invoke("catalog@1", tracks_member, vec![json!(collection.id), json!(500), json!(0)]).await?;
            let tracks = tracks_value
                .get("items")
                .and_then(Value::as_array)
                .map(|items| items.iter().filter_map(|item| track_of(item, &self.source.host_id)).collect())
                .unwrap_or_default();
            let artists = detail
                .get("artists")
                .and_then(Value::as_array)
                .map(|artists| {
                    artists
                        .iter()
                        .filter_map(|artist| {
                            let name = artist.get("name").and_then(Value::as_str)?;
                            Some(folia_core::ArtistRef {
                                id: artist.get("id").and_then(id_string).unwrap_or_default(),
                                name: name.to_owned(),
                            })
                        })
                        .collect()
                })
                .unwrap_or_default();
            Ok(CollectionDetail {
                artists,
                tracks,
                subscribed: detail.get("subscribed").and_then(Value::as_bool),
                owner: detail.get("creator").and_then(|creator| creator.get("id")).and_then(id_string),
                published: detail.get("publishedAt").and_then(Value::as_i64),
            })
        })
    }

    fn radio_feed<'a>(&'a self, limit: u32) -> BoxFuture<'a, Result<RadioFeed, OmniError>> {
        Box::pin(async move {
            let mut partial = false;
            let mut tracks_of = |result: Result<Value, OmniError>| {
                if result.is_err() {
                    partial = true;
                }
                result
                    .ok()
                    .and_then(|value| value.as_array().cloned())
                    .unwrap_or_default()
                    .iter()
                    .filter_map(|item| track_of(item, &self.source.host_id))
                    .collect()
            };
            let personal_fm = tracks_of(self.invoke("recommendations@1", "getPersonalFm", vec![]).await);
            let daily_songs = tracks_of(self.invoke("recommendations@1", "getDailySongs", vec![]).await);
            let recommended_value =
                self.invoke("recommendations@1", "getRecommendedCollections", vec![json!(limit)]).await;
            if recommended_value.is_err() {
                partial = true;
            }
            let recommended = recommended_value
                .ok()
                .and_then(|value| value.as_array().cloned())
                .unwrap_or_default()
                .iter()
                .filter_map(|item| collection_of(item, &self.source.host_id))
                .collect();
            Ok(RadioFeed { personal_fm, daily_songs, recommended, partial })
        })
    }

    fn explore<'a>(&'a self) -> BoxFuture<'a, Result<Vec<ExploreSection>, OmniError>> {
        Box::pin(async move {
            let value = self.invoke("explore@1", "getFeed", vec![]).await?;
            Ok(value
                .get("sections")
                .and_then(Value::as_array)
                .map(|sections| {
                    sections.iter().filter_map(|section| explore_section_of(section, &self.source.host_id)).collect()
                })
                .unwrap_or_default())
        })
    }

    fn explore_section_items<'a>(&'a self, cursor: &'a str) -> BoxFuture<'a, Result<crate::ExploreItemsPage, OmniError>> {
        Box::pin(async move {
            // Absent member: upstream's facade answers `{ items: [] }` without a call.
            if !self.supports_member("explore@1", "getSectionItems") {
                return Ok(crate::ExploreItemsPage::default());
            }
            let value = self.invoke("explore@1", "getSectionItems", vec![json!(cursor)]).await?;
            Ok(crate::ExploreItemsPage {
                entries: value
                    .get("items")
                    .and_then(Value::as_array)
                    .map(|items| items.iter().filter_map(|item| explore_entry_of(item, &self.source.host_id)).collect())
                    .unwrap_or_default(),
                more_cursor: value.get("moreCursor").and_then(Value::as_str).map(str::to_owned),
            })
        })
    }

    fn recommendation_history_entries<'a>(&'a self) -> BoxFuture<'a, Result<Vec<crate::HistoryEntry>, OmniError>> {
        Box::pin(async move {
            if !self.supports_member("recommendations@1", "getHistoryEntries") {
                return Ok(Vec::new());
            }
            let value = self.invoke("recommendations@1", "getHistoryEntries", vec![]).await?;
            Ok(value
                .as_array()
                .map(|entries| entries.iter().filter_map(history_entry_of).collect())
                .unwrap_or_default())
        })
    }

    fn recommendation_history_dates<'a>(&'a self) -> BoxFuture<'a, Result<Vec<String>, OmniError>> {
        Box::pin(async move {
            if !self.supports_member("recommendations@1", "getHistoryDates") {
                return Ok(Vec::new());
            }
            let value = self.invoke("recommendations@1", "getHistoryDates", vec![]).await?;
            Ok(value.as_array().map(|dates| dates.iter().filter_map(|date| date.as_str().map(str::to_owned)).collect()).unwrap_or_default())
        })
    }

    fn recommendation_history_songs<'a>(&'a self, entry: &'a Value) -> BoxFuture<'a, Result<Vec<Track>, OmniError>> {
        Box::pin(async move {
            if !self.supports_member("recommendations@1", "getHistorySongs") {
                return Ok(Vec::new());
            }
            let value = self.invoke("recommendations@1", "getHistorySongs", vec![entry.clone()]).await?;
            Ok(value.as_array().map(|songs| songs.iter().filter_map(|song| track_of(song, &self.source.host_id)).collect()).unwrap_or_default())
        })
    }

    fn daily_style_groups<'a>(&'a self) -> BoxFuture<'a, Result<Vec<crate::DailyStyleGroup>, OmniError>> {
        Box::pin(async move {
            if !self.supports_member("recommendations@1", "getDailyStyleGroups") {
                return Ok(Vec::new());
            }
            let value = self.invoke("recommendations@1", "getDailyStyleGroups", vec![]).await?;
            Ok(value
                .as_array()
                .map(|groups| groups.iter().filter_map(daily_style_group_of).collect())
                .unwrap_or_default())
        })
    }

    fn daily_style_songs<'a>(&'a self) -> BoxFuture<'a, Result<crate::DailyStyleSongs, OmniError>> {
        Box::pin(async move {
            if !self.supports_member("recommendations@1", "getDailyStyleSongs") {
                return Ok(crate::DailyStyleSongs::default());
            }
            let value = self.invoke("recommendations@1", "getDailyStyleSongs", vec![]).await?;
            Ok(crate::DailyStyleSongs {
                songs: value
                    .get("songs")
                    .and_then(Value::as_array)
                    .map(|songs| songs.iter().filter_map(|song| track_of(song, &self.source.host_id)).collect())
                    .unwrap_or_default(),
                selection: value.get("selection").filter(|selection| !selection.is_null()).and_then(daily_style_selection_of),
            })
        })
    }

    fn set_daily_style<'a>(&'a self, selection: &'a crate::DailyStyleSelection) -> BoxFuture<'a, Result<(), OmniError>> {
        Box::pin(async move {
            if !self.supports_member("recommendations@1", "setDailyStyle") {
                return Err(OmniError::Unsupported("daily-styles"));
            }
            self.invoke(
                "recommendations@1",
                "setDailyStyle",
                vec![json!({ "groupId": selection.group_id, "tagIds": selection.tag_ids })],
            )
            .await?;
            Ok(())
        })
    }

    fn recommendation_preferences<'a>(&'a self) -> BoxFuture<'a, Result<crate::RecommendationPreferences, OmniError>> {
        Box::pin(async move {
            // Upstream gates on BOTH members (`hasRecommendationPreferences`) and throws
            // unsupported otherwise.
            if !self.supports_member("recommendations@1", "getRecommendationPreferences")
                || !self.supports_member("recommendations@1", "saveRecommendationPreferences")
            {
                return Err(OmniError::Unsupported("recommendation-preferences"));
            }
            let value = self.invoke("recommendations@1", "getRecommendationPreferences", vec![]).await?;
            Ok(crate::normalize_recommendation_preferences(&value))
        })
    }

    fn save_recommendation_preferences<'a>(&'a self, changes: &'a Value) -> BoxFuture<'a, Result<bool, OmniError>> {
        Box::pin(async move {
            if !self.supports_member("recommendations@1", "getRecommendationPreferences")
                || !self.supports_member("recommendations@1", "saveRecommendationPreferences")
            {
                return Err(OmniError::Unsupported("recommendation-preferences"));
            }
            let value = self.invoke("recommendations@1", "saveRecommendationPreferences", vec![changes.clone()]).await?;
            // Upstream: `confirmed: result?.confirmed === true`.
            Ok(value.get("confirmed").and_then(Value::as_bool) == Some(true))
        })
    }

    fn audio_source<'a>(
        &'a self,
        song: &'a OnlineId,
        quality: AudioQuality,
    ) -> BoxFuture<'a, Result<AudioSource, OmniError>> {
        Box::pin(async move {
            let source_song = self.song_value(song).await;
            let value =
                self.invoke("playback.audio@1", "getAudioSource", vec![source_song, json!(quality.id())]).await?;
            audio_source_of(&value, quality)
                .map(|mut source| {
                    source.url = rewrite_mod_media_url(&source.url);
                    source
                })
                .ok_or_else(|| OmniError::Response("Folium source returned malformed audio".to_owned()))
        })
    }

    fn lyrics<'a>(&'a self, song: &'a OnlineId) -> BoxFuture<'a, Result<Option<ProviderLyrics>, OmniError>> {
        Box::pin(async move {
            let source_song = self.song_value(song).await;
            let value = self.invoke("lyrics@1", "getLyrics", vec![source_song]).await?;
            if value.is_null() {
                return Ok(None);
            }
            if value.get("isPureMusic").and_then(Value::as_bool) == Some(true) {
                return Ok(Some(ProviderLyrics { lyrics: folia_core::Lyrics::default(), source: Some(self.source.host_id.clone()), is_pure_music: true }));
            }
            Ok(lyrics_of(&value).map(|lyrics| ProviderLyrics { lyrics, source: Some(self.source.host_id.clone()), is_pure_music: false }))
        })
    }

    fn chorus_ranges<'a>(&'a self, song: &'a OnlineId) -> BoxFuture<'a, Result<Vec<ChorusRange>, OmniError>> {
        Box::pin(async move {
            if !self.supports_member("lyrics@1", "getChorusRanges") {
                return Ok(Vec::new());
            }
            let value = self.invoke("lyrics@1", "getChorusRanges", vec![json!(song.id)]).await?;
            Ok(chorus_ranges_of(&value))
        })
    }

    fn account(&self) -> BoxFuture<'_, Result<Option<Account>, OmniError>> {
        Box::pin(async move { Ok(account_of(&self.invoke("auth@1", "getLoginStatus", vec![]).await?)) })
    }

    fn logout(&self) -> BoxFuture<'_, Result<(), OmniError>> {
        Box::pin(async move {
            self.invoke("auth@1", "logout", vec![]).await?;
            Ok(())
        })
    }

    fn user_playlists<'a>(&'a self, user: &'a str) -> BoxFuture<'a, Result<Vec<Collection>, OmniError>> {
        Box::pin(async move {
            let value = self.invoke("library@1", "getUserPlaylists", vec![json!(user), json!(500), json!(0)]).await?;
            Ok(collections_array(&value, &self.source.host_id))
        })
    }

    fn user_playlists_page<'a>(&'a self, user: &'a str, limit: u32, offset: u32) -> BoxFuture<'a, Result<Page<Collection>, OmniError>> {
        Box::pin(async move {
            let value = self.invoke("library@1", "getUserPlaylists", vec![json!(user), json!(limit), json!(offset)]).await?;
            Ok(collections_page(&value, offset, &self.source.host_id))
        })
    }

    fn cloud_collection<'a>(&'a self, _account: &'a Account) -> BoxFuture<'a, Result<Option<Collection>, OmniError>> {
        Box::pin(async move {
            let user = self.invoke("auth@1", "getLoginStatus", vec![]).await?;
            let value = self.invoke("library@1", "getCloudCollection", vec![user]).await?;
            if value.is_null() {
                return Ok(None);
            }
            Ok(collection_of(&value, &self.source.host_id))
        })
    }

    fn listening_rank_collections<'a>(&'a self, _account: &'a Account) -> BoxFuture<'a, Result<Vec<Collection>, OmniError>> {
        Box::pin(async move {
            let user = self.invoke("auth@1", "getLoginStatus", vec![]).await?;
            let value = self.invoke("library@1", "getListeningRankCollections", vec![user]).await?;
            Ok(value.as_array().map(|rows| rows.iter().filter_map(|row| collection_of(row, &self.source.host_id)).collect()).unwrap_or_default())
        })
    }

    fn favorite_albums(&self) -> BoxFuture<'_, Result<Vec<Collection>, OmniError>> {
        Box::pin(async move {
            let Some(account) = account_of(&self.invoke("auth@1", "getLoginStatus", vec![]).await?) else {
                return Ok(Vec::new());
            };
            let value =
                self.invoke("library@1", "getUserAlbums", vec![json!(account.id), json!(500), json!(0)]).await?;
            Ok(collections_array(&value, &self.source.host_id))
        })
    }

    fn liked_song_ids(&self) -> BoxFuture<'_, Result<Option<Vec<String>>, OmniError>> {
        Box::pin(async move {
            let Some(account) = account_of(&self.invoke("auth@1", "getLoginStatus", vec![]).await?) else {
                return Ok(None);
            };
            let value = self.invoke("library@1", "getLikedSongIds", vec![json!(account.id)]).await?;
            Ok(value
                .get("ids")
                .and_then(Value::as_array)
                .map(|ids| ids.iter().filter_map(Value::as_str).map(str::to_owned).collect()))
        })
    }

    fn set_subscribed<'a>(
        &'a self,
        collection: &'a Collection,
        subscribed: bool,
    ) -> BoxFuture<'a, Result<(), OmniError>> {
        Box::pin(async move {
            if collection.kind == CollectionKind::Album {
                self.invoke("mutations@1", "subscribeAlbum", vec![json!(collection.id), json!(subscribed)]).await?;
            } else {
                self.invoke("mutations@1", "subscribePlaylist", vec![collection_value(collection), json!(subscribed)])
                    .await?;
            }
            Ok(())
        })
    }

    fn like_song<'a>(&'a self, song: &'a OnlineId, liked: bool) -> BoxFuture<'a, Result<(), OmniError>> {
        Box::pin(async move {
            let source_song = self.song_value(song).await;
            self.invoke("mutations@1", "likeSong", vec![source_song, json!(liked)]).await?;
            Ok(())
        })
    }

    fn update_playlist_tracks<'a>(
        &'a self,
        playlist: &'a Collection,
        songs: &'a [OnlineId],
        add: bool,
    ) -> BoxFuture<'a, Result<(), OmniError>> {
        Box::pin(async move {
            let mut tracks = Vec::new();
            for song in songs {
                tracks.push(self.song_value(song).await);
            }
            self.invoke(
                "mutations@1",
                "updatePlaylistTracks",
                vec![json!(if add { "add" } else { "del" }), collection_value(playlist), json!(tracks)],
            )
            .await?;
            Ok(())
        })
    }

    fn create_playlist<'a>(&'a self, name: &'a str) -> BoxFuture<'a, Result<Collection, OmniError>> {
        Box::pin(async move {
            let value = self.invoke("mutations@1", "createPlaylist", vec![json!(name)]).await?;
            collection_of(&value, &self.source.host_id)
                .ok_or_else(|| OmniError::Response("Folium source returned a malformed playlist".to_owned()))
        })
    }

    fn sized_cover(&self, url: &str, px: u32) -> Option<String> {
        if !self.supports("covers@1") {
            return None;
        }
        let source = self.current_source()?;
        self.runtime
            .invoke_source(&source, "covers@1", "sized", vec![json!({"__foliumUrl": url}), json!(px)])
            .ok()
            .and_then(|value| value.as_str().map(str::to_owned))
    }
}

fn chorus_ranges_of(value: &Value) -> Vec<ChorusRange> {
    value
        .as_array()
        .map(|items| {
            items
                .iter()
                .filter_map(|item| {
                    let start = item.get("startTime").and_then(Value::as_f64)?;
                    let end = item.get("endTime").and_then(Value::as_f64)?;
                    (start.is_finite() && end.is_finite() && start >= 0.0 && start < end).then_some(ChorusRange { start, end })
                })
                .collect()
        })
        .unwrap_or_default()
}

/// Builds Omni's fail-close adapter for a live registration. Capabilities come from the registered object as
/// validated by the runtime, not merely from manifest text.
/// Port of upstream `deriveFoliumSourceDeclaration`: only host-supported capabilities declare, access
/// defaults to anonymous, and metadata/cross-source matching require search so there is something to match through.
pub fn derive_source_declaration(source: &SourceRegistration) -> Value {
    let meta = source.definition.get("declarationMeta").cloned().unwrap_or_else(|| json!({}));
    let capability_meta = |capability: &str| meta.get("capabilities").and_then(|capabilities| capabilities.get(capability));
    let access = |capability: &str| {
        capability_meta(capability)
            .and_then(|item| item.get("access"))
            .and_then(Value::as_str)
            .filter(|access| *access == "account")
            .unwrap_or("anonymous")
    };
    let search = source.supported_capabilities.contains("search@1");
    let mut declaration = serde_json::Map::new();
    if search {
        declaration.insert("search".to_owned(), json!({"access": access("search@1")}));
    }
    if source.supported_capabilities.contains("songs@1") {
        declaration.insert(
            "songs".to_owned(),
            json!({
                "access": access("songs@1"),
                "metadataMatch": search && capability_meta("songs@1").and_then(|item| item.get("metadataMatch")).and_then(Value::as_bool) == Some(true),
            }),
        );
    }
    if source.supported_capabilities.contains("lyrics@1") {
        let cross_source = search
            && capability_meta("lyrics@1").and_then(|item| item.get("crossSource")).is_some_and(|value| !value.is_null());
        let lines_only = capability_meta("lyrics@1")
            .and_then(|item| item.get("crossSource"))
            .and_then(|item| item.get("linesOnly"))
            .and_then(Value::as_bool)
            == Some(true);
        declaration.insert(
            "lyrics".to_owned(),
            json!({"access": access("lyrics@1"), "crossSource": if cross_source { json!({"linesOnly": lines_only}) } else { Value::Null }}),
        );
    }
    declaration.insert(
        "checksAvailability".to_owned(),
        json!(meta.get("checksAvailability").and_then(Value::as_bool) == Some(true)),
    );
    Value::Object(declaration)
}

pub fn folium_runtime_adapter(runtime: ModRuntime, source: SourceRegistration) -> FoliumProviderAdapter {
    let search_members = source.capabilities.get("search@1");
    let capabilities = FoliumAdapterCapabilities {
        search: source.supported_capabilities.contains("search@1"),
        playback_audio: source.supported_capabilities.contains("playback.audio@1"),
        lyrics: source.supported_capabilities.contains("lyrics@1"),
        album_search: search_members.is_some_and(|members| members.iter().any(|member| member == "searchAlbums")),
        playlist_search: search_members.is_some_and(|members| members.iter().any(|member| member == "searchPlaylists")),
        catalog: source.supported_capabilities.contains("catalog@1"),
        catalog_albums: source.capabilities.get("catalog@1").is_some_and(|members| members.iter().any(|member| member == "getAlbumTracks")),
        catalog_artists: source.capabilities.get("catalog@1").is_some_and(|members| members.iter().any(|member| member == "getArtistDetail")),
        songs: source.supported_capabilities.contains("songs@1"),
        recommendations: source.supported_capabilities.contains("recommendations@1"),
        explore: source.supported_capabilities.contains("explore@1"),
        covers: source.supported_capabilities.contains("covers@1"),
        auth: source.supported_capabilities.contains("auth@1"),
        library: source.supported_capabilities.contains("library@1"),
        mutations: source.supported_capabilities.contains("mutations@1"),
    };
    FoliumProviderAdapter::new(
        source.host_id.clone(),
        source.display_name.clone(),
        source.short_name.clone(),
        capabilities,
        Arc::new(RuntimeFoliumSourceBackend::new(runtime, source)),
    )
}

fn account_of(value: &Value) -> Option<Account> {
    let id = value.get("id").and_then(id_string)?;
    if id.is_empty() {
        return None;
    }
    Some(Account {
        nickname: value.get("nickname").and_then(Value::as_str).unwrap_or(&id).to_owned(),
        avatar_url: value.get("avatarUrl").and_then(Value::as_str).map(str::to_owned),
        vip: value.get("vipType").and_then(Value::as_i64).unwrap_or(0) > 0,
        id,
    })
}

fn collections_page(value: &Value, offset: u32, host_id: &str) -> Page<Collection> {
    let items = collections_array(value, host_id);
    let total = value.get("total").and_then(Value::as_u64);
    let has_more = value.get("hasMore").and_then(Value::as_bool).unwrap_or(false);
    let next_offset = value
        .get("nextOffset")
        .and_then(Value::as_u64)
        .map(|next| next as u32)
        .unwrap_or(offset + items.len() as u32);
    Page { items, total, has_more, next_offset }
}

fn collections_array(value: &Value, host_id: &str) -> Vec<Collection> {
    value
        .get("items")
        .and_then(Value::as_array)
        .map(|items| items.iter().filter_map(|item| collection_of(item, host_id)).collect())
        .unwrap_or_default()
}

fn collection_value(collection: &Collection) -> Value {
    // The upstream contract hands the collection back to its source whole: type strings
    // are the source's own (`cloud`/`listening_rank`/`artist_songs` included), and the
    // version fields round-trip so a source may key its own caches on them.
    json!({
        "id": collection.id,
        "type": match collection.kind {
            CollectionKind::Album => "album",
            CollectionKind::Artist => "artist_songs",
            CollectionKind::Cloud => "cloud",
            CollectionKind::ListeningRank => "listening_rank",
            CollectionKind::DailySongs => "daily_recommendations",
            CollectionKind::PersonalFm => "radio",
            CollectionKind::Playlist => "playlist",
        },
        "name": collection.name,
        "coverUrl": collection.cover_url,
        "trackCount": collection.track_count,
        "updatedAt": collection.updated_at,
        "tracksUpdatedAt": collection.tracks_updated_at,
        "listeningRank": collection.rank_range,
    })
}

fn omni_error(error: RuntimeError) -> OmniError {
    let text = error.to_string();
    if text.contains("auth-required") {
        OmniError::SignedOut
    } else if text.contains("not-playable") || text.contains("no audio") {
        OmniError::Unavailable
    } else if text.contains("subscription") || text.contains("vip-required") {
        OmniError::SubscriptionRequired
    } else if matches!(error, RuntimeError::UnsupportedCapability { .. }) {
        OmniError::Unsupported("Folium source capability")
    } else {
        OmniError::Response(text)
    }
}

fn page_of_tracks(value: &Value, offset: u32, host_id: &str) -> Page<Track> {
    let items: Vec<Track> = value
        .get("items")
        .and_then(Value::as_array)
        .map(|items| items.iter().filter_map(|item| track_of(item, host_id)).collect())
        .unwrap_or_default();
    let next_offset = value
        .get("nextOffset")
        .and_then(Value::as_u64)
        .map(|next| next as u32)
        .unwrap_or(offset.saturating_add(items.len() as u32));
    Page {
        items,
        total: value.get("total").and_then(Value::as_u64),
        has_more: value.get("hasMore").and_then(Value::as_bool).unwrap_or(false),
        next_offset,
    }
}

fn track_of(value: &Value, host_id: &str) -> Option<Track> {
    let object = value.as_object()?;
    let id = object.get("id").and_then(id_string)?;
    if id.is_empty() {
        return None;
    }
    let title = object.get("title").and_then(Value::as_str)?.to_owned();
    if title.is_empty() {
        return None;
    }
    let artists = object
        .get("artists")
        .and_then(Value::as_array)
        .map(|artists| {
            artists
                .iter()
                .filter_map(|artist| {
                    if let Some(name) = artist.as_str() {
                        return Some(ArtistRef { id: String::new(), name: name.to_owned() });
                    }
                    let name = artist.get("name").and_then(Value::as_str)?.to_owned();
                    if name.is_empty() {
                        return None;
                    }
                    Some(ArtistRef { id: artist.get("id").and_then(id_string).unwrap_or_default(), name })
                })
                .collect::<Vec<_>>()
        })
        .unwrap_or_default();
    let album = object.get("album");
    let album_name = album.and_then(|album| album.get("name")).and_then(Value::as_str).map(str::to_owned);
    let cover_url = object
        .get("coverUrl")
        .and_then(Value::as_str)
        .or_else(|| album.and_then(|album| album.get("coverUrl")).and_then(Value::as_str))
        .map(str::to_owned);
    let duration = object
        .get("durationMs")
        .and_then(Value::as_f64)
        .map(|ms| ms / 1000.0)
        .or_else(|| object.get("duration").and_then(Value::as_f64))
        .unwrap_or_default();
    let mut track = Track {
        id: OnlineId { provider: host_id.to_owned(), id: id.clone() }.track_id(),
        title,
        artist: (!artists.is_empty())
            .then(|| artists.iter().map(|artist| artist.name.as_str()).collect::<Vec<_>>().join(", ")),
        album: album_name,
        duration,
        online: Some(OnlineId { provider: host_id.to_owned(), id }),
        online_info: Some(OnlineTrackInfo {
            album_id: album.and_then(|album| album.get("id")).and_then(id_string).unwrap_or_default(),
            artists,
            ..OnlineTrackInfo::default()
        }),
        cover_url,
        ..Track::default()
    };
    if let Some(gain) = replay_gain_of(object.get("replayGain")) {
        track.replay_gain = Some(gain);
    }
    Some(track)
}

fn page_of_collections(value: &Value, offset: u32, host_id: &str) -> Page<Collection> {
    let items: Vec<Collection> = value
        .get("items")
        .and_then(Value::as_array)
        .map(|items| items.iter().filter_map(|item| collection_of(item, host_id)).collect())
        .unwrap_or_default();
    Page {
        next_offset: value
            .get("nextOffset")
            .and_then(Value::as_u64)
            .map(|next| next as u32)
            .unwrap_or(offset.saturating_add(items.len() as u32)),
        total: value.get("total").and_then(Value::as_u64),
        has_more: value.get("hasMore").and_then(Value::as_bool).unwrap_or(false),
        items,
    }
}

fn source_track_value(track: &Track) -> Value {
    let artists = track.online_info.as_ref().map(|info| {
        info.artists.iter().map(|artist| json!({"id": artist.id, "name": artist.name})).collect::<Vec<_>>()
    }).filter(|artists| !artists.is_empty()).unwrap_or_else(|| {
        track.artist.as_deref().unwrap_or_default().split(", ").filter(|name| !name.is_empty()).map(|name| json!({"id":"", "name":name})).collect()
    });
    json!({
        "id": track.online.as_ref().map(|song| song.id.as_str()).unwrap_or_default(),
        "title": track.title,
        "artists": artists,
        "album": {
            "id": track.online_info.as_ref().map(|info| info.album_id.as_str()).unwrap_or_default(),
            "name": track.album.clone().unwrap_or_default(),
            "coverUrl": track.cover_url,
            "ref": false,
        },
        "durationMs": (track.duration.is_finite() && track.duration > 0.0).then_some(track.duration * 1000.0),
        "coverUrl": track.cover_url,
    })
}

fn availability_value(value: Option<Value>) -> Value {
    let Some(value) = value else { return json!({"state":"unknown"}) };
    let state = match value.get("state").and_then(Value::as_str) {
        Some("playable") => "playable",
        Some("unavailable") => "unavailable",
        _ => "unknown",
    };
    let mut result = json!({"state": state});
    if matches!(value.get("reason").and_then(Value::as_str), Some("taken-down" | "restricted")) {
        result["reason"] = value.get("reason").cloned().unwrap_or(Value::Null);
    }
    if let Some(label) = value.get("label").and_then(Value::as_str).filter(|label| !label.is_empty()) {
        result["label"] = json!(label);
    }
    result
}

fn collection_of(value: &Value, host_id: &str) -> Option<Collection> {
    let object = value.as_object()?;
    let id = object.get("id").and_then(id_string)?;
    let name = object.get("name").and_then(Value::as_str)?.to_owned();
    if id.is_empty() || name.is_empty() {
        return None;
    }
    let kind = match object.get("type").and_then(Value::as_str).unwrap_or("playlist") {
        "album" => CollectionKind::Album,
        "artist" | "artist_songs" => CollectionKind::Artist,
        "cloud" => CollectionKind::Cloud,
        "listening_rank" => CollectionKind::ListeningRank,
        _ => CollectionKind::Playlist,
    };
    let artists = object.get("artists").and_then(Value::as_array).map(|artists| {
        artists.iter().filter_map(|artist| artist.get("name").and_then(Value::as_str)).collect::<Vec<_>>().join(", ")
    });
    let creator = object
        .get("creator")
        .and_then(|creator| creator.get("nickname").or_else(|| creator.get("name")))
        .and_then(Value::as_str)
        .map(str::to_owned)
        .or(artists);
    Some(Collection {
        updated_at: object.get("updatedAt").and_then(Value::as_i64),
        tracks_updated_at: object.get("tracksUpdatedAt").and_then(Value::as_i64),
        provider: host_id.to_owned(),
        rank_range: object.get("listeningRank").and_then(Value::as_str).map(str::to_owned),
        id,
        kind,
        name,
        cover_url: object.get("coverUrl").and_then(Value::as_str).map(str::to_owned),
        track_count: object.get("trackCount").and_then(Value::as_u64).map(|count| count as u32),
        album_count: object.get("albumCount").and_then(Value::as_u64).map(|count| count as u32),
        creator,
        description: object.get("description").and_then(Value::as_str).map(str::to_owned),
        published: object.get("publishedAt").and_then(Value::as_i64),
        play_count: object.get("playCount").and_then(Value::as_u64),
        owned: object.get("isOwned").and_then(Value::as_bool).unwrap_or(false),
    })
}

fn explore_entry_of(item: &Value, host_id: &str) -> Option<ExploreEntry> {
    if item.get("kind").and_then(Value::as_str) == Some("song") {
        item.get("song").and_then(|song| track_of(song, host_id)).map(ExploreEntry::Song)
    } else {
        item.get("collection")
            .and_then(|collection| collection_of(collection, host_id))
            .map(ExploreEntry::Collection)
    }
}

fn history_entry_of(value: &Value) -> Option<crate::HistoryEntry> {
    let object = value.as_object()?;
    let id = object.get("id").and_then(id_string)?;
    let label = object.get("label").and_then(Value::as_str)?.to_owned();
    let data = object.get("data").filter(|data| data.is_object()).cloned();
    Some(crate::HistoryEntry { id, label, data })
}

fn daily_style_group_of(value: &Value) -> Option<crate::DailyStyleGroup> {
    let object = value.as_object()?;
    let id = object.get("id").and_then(id_string)?;
    let name = object.get("name").and_then(Value::as_str)?.to_owned();
    let tags = object
        .get("tags")
        .and_then(Value::as_array)
        .map(|tags| {
            tags.iter()
                .filter_map(|tag| {
                    let tag_object = tag.as_object()?;
                    Some(crate::DailyStyleTag {
                        id: tag_object.get("id").and_then(id_string)?,
                        name: tag_object.get("name").and_then(Value::as_str)?.to_owned(),
                    })
                })
                .collect()
        })
        .unwrap_or_default();
    Some(crate::DailyStyleGroup { id, name, tags })
}

fn daily_style_selection_of(value: &Value) -> Option<crate::DailyStyleSelection> {
    let object = value.as_object()?;
    let group_id = object.get("groupId").and_then(id_string)?;
    let tag_ids = object
        .get("tagIds")
        .and_then(Value::as_array)
        .map(|ids| ids.iter().filter_map(id_string).collect())
        .unwrap_or_default();
    Some(crate::DailyStyleSelection { group_id, tag_ids })
}

fn explore_section_of(value: &Value, host_id: &str) -> Option<ExploreSection> {
    let key = value.get("id").and_then(Value::as_str)?.to_owned();
    let title = value.get("title").and_then(Value::as_str).unwrap_or("").to_owned();
    let shelf = match key.as_str() {
        "daily-songs" => Shelf::DailySongs,
        "daily-playlists" => Shelf::DailyPlaylists,
        "charts" => Shelf::Charts,
        _ => Shelf::Block(title),
    };
    let entries = value
        .get("items")
        .and_then(Value::as_array)
        .map(|items| {
            items
                .iter()
                .filter_map(|item| explore_entry_of(item, host_id))
                .collect()
        })
        .unwrap_or_default();
    Some(ExploreSection { key, shelf, entries })
}

fn error_for_batch(error: &OmniError, first: bool) -> OmniError {
    if first {
        return match error {
            OmniError::UnknownProvider(id) => OmniError::UnknownProvider(id.clone()),
            OmniError::Platform(code) => OmniError::Platform(*code),
            OmniError::Response(message) => OmniError::Response(message.clone()),
            OmniError::Unavailable => OmniError::Unavailable,
            OmniError::SubscriptionRequired => OmniError::SubscriptionRequired,
            OmniError::CustomSourceUnavailable => OmniError::CustomSourceUnavailable,
            OmniError::SignedOut => OmniError::SignedOut,
            OmniError::Unsupported(_) => OmniError::Unsupported("source song lookup"),
            _ => OmniError::Response(error.to_string()),
        };
    }
    OmniError::Response(error.to_string())
}

fn id_string(value: &Value) -> Option<String> {
    value.as_str().map(str::to_owned).or_else(|| value.as_i64().map(|id| id.to_string()))
}

fn audio_source_of(value: &Value, requested: AudioQuality) -> Option<AudioSource> {
    let object = value.as_object()?;
    let url = object.get("url").and_then(Value::as_str)?.to_owned();
    if url.is_empty() || !valid_audio_url(&url) {
        return None;
    }
    let level = object.get("quality").and_then(Value::as_str).and_then(quality_of).unwrap_or(requested);
    let extension = extension_of(
        &url,
        object.get("extension").or_else(|| object.get("format")).and_then(Value::as_str),
    )
    // Upstream hands the opaque folia-mod URL straight to Chromium, which sniffs the
    // served bytes; the mod contract has no extension field. The cache still needs a
    // filename suffix, so extensionless mod media gets a deliberately unknown one —
    // Symphonia then probes by content instead of trusting a wrong container hint.
    .or_else(|| url.starts_with("folia-mod://").then(|| "bin".to_owned()))?;
    Some(AudioSource {
        extension,
        url,
        preview: object.get("preview").and_then(Value::as_bool).unwrap_or(false),
        clip_start_ms: object
            .get("clipStartMs")
            .and_then(Value::as_f64)
            .filter(|value| value.is_finite() && *value > 0.0)
            .filter(|_| object.get("preview").and_then(Value::as_bool).unwrap_or(false)),
        level,
        replay_gain: replay_gain_of(object.get("replayGain")),
    })
}

fn valid_audio_url(url: &str) -> bool {
    url.starts_with("https://") || url.starts_with("http://") || url.starts_with("data:audio/") || url.starts_with("folia-mod://")
}

fn extension_of(url: &str, explicit: Option<&str>) -> Option<String> {
    if let Some(extension) = explicit {
        let clean = extension.trim_start_matches('.').to_ascii_lowercase();
        if clean.chars().all(|ch| ch.is_ascii_alphanumeric()) && !clean.is_empty() {
            return Some(clean);
        }
    }
    if let Some(mime) = url.strip_prefix("data:audio/").and_then(|rest| rest.split([';', ',']).next()) {
        let extension = match mime {
            "mpeg" | "mp3" => "mp3",
            "wav" | "wave" | "x-wav" => "wav",
            "ogg" => "ogg",
            "flac" => "flac",
            "mp4" | "m4a" => "m4a",
            other => other,
        };
        if !extension.is_empty() {
            return Some(extension.to_owned());
        }
    }
    let without_query = url.split(['?', '#']).next()?;
    without_query.rsplit_once('.').and_then(|(_, extension)| {
        let extension = extension.to_ascii_lowercase();
        (!extension.is_empty() && extension.len() <= 8 && extension.chars().all(|ch| ch.is_ascii_alphanumeric()))
            .then_some(extension)
    })
}

fn quality_of(id: &str) -> Option<AudioQuality> {
    match id {
        "standard" => Some(AudioQuality::Standard),
        "high" => Some(AudioQuality::High),
        "ultra" => Some(AudioQuality::Ultra),
        "lossless" => Some(AudioQuality::Lossless),
        "hires" => Some(AudioQuality::Hires),
        _ => None,
    }
}

fn replay_gain_of(value: Option<&Value>) -> Option<ReplayGain> {
    let object = value?.as_object()?;
    let gain = ReplayGain {
        track_db: object.get("trackGain").or_else(|| object.get("trackDb")).and_then(Value::as_f64).map(|db| db as f32),
        album_db: object.get("albumGain").or_else(|| object.get("albumDb")).and_then(Value::as_f64).map(|db| db as f32),
        track_peak: object.get("trackPeak").and_then(Value::as_f64).map(|peak| peak as f32),
        album_peak: object.get("albumPeak").and_then(Value::as_f64).map(|peak| peak as f32),
    };
    (gain.track_db.is_some() || gain.album_db.is_some()).then_some(gain)
}

fn lyrics_of(value: &Value) -> Option<folia_core::Lyrics> {
    let object = value.as_object()?;
    // Prefer genuinely word-timed lyrics when a source offers both representations.
    let chosen = object.get("wordByWord").filter(|part| !part.is_null()).or_else(|| object.get("main"))?;
    let part = chosen.as_object()?;
    let text = part.get("text").and_then(Value::as_str)?;
    let translation = part.get("translationText").and_then(Value::as_str).unwrap_or("");
    let format = match part.get("format").and_then(Value::as_str).unwrap_or("lrc") {
        "lrc" => folia_lyrics::Format::Lrc,
        "enhanced-lrc" | "enhancedLrc" | "elrc" => folia_lyrics::Format::EnhancedLrc,
        "vtt" => folia_lyrics::Format::Vtt,
        "ttml" => folia_lyrics::Format::Ttml,
        "yrc" => folia_lyrics::Format::Yrc,
        "qrc" => folia_lyrics::Format::Qrc,
        "krc" => folia_lyrics::Format::Krc,
        _ => folia_lyrics::Format::detect(text),
    };
    Some(folia_lyrics::parse(format, text, translation, ""))
}

#[cfg(test)]
mod tests {
    use super::{audio_source_of, chorus_ranges_of, derive_source_declaration};
    use folia_mods_runtime::{SourceRegistration, SourceRuntimeState};
    use serde_json::json;
    use std::collections::{BTreeMap, BTreeSet};

    #[test]
    fn chorus_ranges_keep_only_upstream_valid_rows() {
        let ranges = chorus_ranges_of(&json!([
            {"startTime": 1.0, "endTime": 2.5},
            {"startTime": -1.0, "endTime": 2.0},
            {"startTime": 3.0, "endTime": 3.0},
            {"startTime": 4.0},
            {"startTime": "5", "endTime": 6},
        ]));
        assert_eq!(ranges, vec![folia_core::ChorusRange { start: 1.0, end: 2.5 }]);
    }

    #[test]
    fn audio_source_clip_start_only_applies_to_positive_preview_metadata() {
        let source = audio_source_of(
            &json!({"url":"https://example.test/song.mp3","preview":true,"clipStartMs":123.0}),
            folia_core::AudioQuality::Standard,
        )
        .unwrap();
        assert_eq!(source.clip_start_ms, Some(123.0));

        for payload in [
            json!({"url":"https://example.test/song.mp3","preview":false,"clipStartMs":123.0}),
            json!({"url":"https://example.test/song.mp3","preview":true,"clipStartMs":0.0}),
            json!({"url":"https://example.test/song.mp3","preview":true}),
        ] {
            assert_eq!(audio_source_of(&payload, folia_core::AudioQuality::Standard).unwrap().clip_start_ms, None);
        }
    }

    #[test]
    fn audio_source_accepts_opaque_folia_mod_media_urls() {
        let source = audio_source_of(
            &json!({"url":"folia-mod://ytm/_media/audio/dQw4w9WgXcQ/high?once=session-key","quality":"high"}),
            folia_core::AudioQuality::High,
        )
        .unwrap();
        assert_eq!(source.extension, "bin");
        assert_eq!(source.level, folia_core::AudioQuality::High);

        let explicit = audio_source_of(
            &json!({"url":"folia-mod://ytm/_media/audio/song/high?once=session-key","extension":"webm"}),
            folia_core::AudioQuality::High,
        )
        .unwrap();
        assert_eq!(explicit.extension, "webm");
    }

    #[test]
    fn source_declaration_follows_supported_capabilities_and_search_gating() {
        let source = SourceRegistration {
            token: "token".to_owned(),
            generation: 1,
            mod_id: "mod".to_owned(),
            local_id: "main".to_owned(),
            host_id: "source".to_owned(),
            display_name: "Source".to_owned(),
            short_name: "Source".to_owned(),
            capabilities: BTreeMap::new(),
            supported_capabilities: ["search@1", "songs@1", "lyrics@1"].into_iter().map(str::to_owned).collect::<BTreeSet<_>>(),
            state: SourceRuntimeState::Enabled,
            definition: json!({
                "declarationMeta": {
                    "checksAvailability": true,
                    "capabilities": {
                        "search@1": {"access": "account"},
                        "songs@1": {"metadataMatch": true},
                        "lyrics@1": {"crossSource": {"linesOnly": true}}
                    }
                }
            }),
        };
        assert_eq!(
            derive_source_declaration(&source),
            json!({
                "search": {"access": "account"},
                "songs": {"access": "anonymous", "metadataMatch": true},
                "lyrics": {"access": "anonymous", "crossSource": {"linesOnly": true}},
                "checksAvailability": true,
            })
        );

        let mut without_search = source.clone();
        without_search.supported_capabilities.remove("search@1");
        assert_eq!(
            derive_source_declaration(&without_search),
            json!({
                "songs": {"access": "anonymous", "metadataMatch": false},
                "lyrics": {"access": "anonymous", "crossSource": null},
                "checksAvailability": true,
            })
        );
    }
}
