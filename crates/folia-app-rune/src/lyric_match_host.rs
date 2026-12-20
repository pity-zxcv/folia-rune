//! The lyric match window's host state and drive — upstream `useLyricMatchSearch` +
//! `LocalSongLyricMatch` assembly over the ported decision logic. AMLL DB is the one
//! source the rust app can search without an account; platform sources join the tab
//! list when their provider is registered (upstream's offer rule), and searching one is
//! the same probe with the provider's own search — recorded as the remaining slice,
//! since the dev library offers none.

use folia_core::local_song_match_selection::{
    CoverSelection, LyricsSelection, MatchSelectionInput, MetadataSelection, OnlineLyricsWrite, build_song_patch,
    local_song_match_failure_key, lyric_outcome, resolve_lyric_match_metadata_selection, MatchCandidate, MatchSwitches,
};
use serde_json::Value;

use crate::state::AppState;

/// One candidate row as the window keeps it: the SongResult JSON, its key, and the
/// score/duration facts the row shows (scored as a lyric match upstream — the results
/// come sorted by the metadata score, the two differing only for an as-read title).
pub struct MatchRow {
    pub song: Value,
    pub key: String,
    pub score: i64,
    pub duration_matched: Option<bool>,
    pub title: String,
    pub artists: String,
    pub album: String,
}

pub struct LyricMatchState {
    pub track_id: i64,
    /// The online kind — upstream OnlineSongLyricMatch: only the lyrics are matched, the
    /// cover/metadata/pure-music switches belong to the local kind and stay hidden.
    pub online: Option<folia_core::OnlineId>,
    pub song_line: String,
    pub file_name: String,
    pub duration_ms: f64,
    pub artist: String,
    pub album: String,
    /// The search box. The first text is made of the song as it is shown
    /// (buildLyricSearchQuery of title/artist/album).
    pub query: rune::TextEdit,
    pub source: String,
    pub sources: Vec<String>,
    pub rows: Vec<MatchRow>,
    pub selected_key: Option<String>,
    pub searching: bool,
    /// The overtaking counter — upstream requestIdRef.
    pub request_id: u64,
    pub saving: bool,
    // --- the local kind's three switches: None while untouched (that part stays as it is) ---
    pub cover_switch: Option<bool>,
    pub metadata_switch: Option<bool>,
    /// 'online' | 'local' | 'embedded' | None (the configured priority).
    pub lyrics_source: Option<String>,
    /// Stored facts the switches derive from.
    pub song_use_online_cover: bool,
    pub title_origin_is_import: bool,
    pub marked_pure_music: bool,
    pub has_local_lyrics: bool,
    pub has_embedded_lyrics: bool,
    /// The chosen candidate's lyric preview: None until the fetch answers.
    pub preview_lines: Option<Vec<String>>,
    pub preview_failed: bool,
    pub preview_pure_music: bool,
    /// The fetched document, held for the save — the fetch that the preview ran is the
    /// save's fetch (upstream's LyricPreviewPanel fetches independently of the save; the
    /// port shares one fetch, a reduction recorded in REPORT.md).
    pub fetched: Option<(folia_core::Lyrics, bool, String)>,
    /// What of the last save could not be applied, for the status toast.
    pub failure: Option<String>,
    pub search_failed: bool,
}

/// The match window's offered sources in upstream built-in order. AMLL needs no account; a
/// platform source is offered when its provider is registered for matching and, for an
/// account-bound provider, its cached account row says someone is signed in.
fn offered_lyric_match_sources(omni: &folia_omni::Omni) -> Vec<String> {
    const ORDER: [&str; 5] = ["netease", "amll", "qq", "kugou", "spotify"];
    ORDER.iter()
        .filter_map(|id| {
            if *id == "amll" {
                return Some((*id).to_owned());
            }
            if !omni.matching_providers().iter().any(|(provider, _)| provider == id) {
                return None;
            }
            if omni.provider_requires_account(id) && omni.provider_account(id).user.is_none() {
                return None;
            }
            Some((*id).to_owned())
        })
        .collect()
}

impl AppState {
    /// Opens the window for the current local track — upstream's playback `matchLyrics`
    /// command. Only a local song in the library shows the window (lyric_match_kind).
    pub fn open_lyric_match(&mut self) {
        let Some(track) = self.playback.current().cloned() else { return };
        let online_kind = track.online.clone();
        let title_origin_is_import;
        let mut use_online_cover = false;
        let mut marked_pure_music = false;
        let mut stored_lyrics_source = None;
        if online_kind.is_some() {
            // The online kind carries no library metadata: the switches are not its surface.
            title_origin_is_import = false;
        } else if let Some(db) = self.library_db.clone()
            && let Ok(library) = folia_library::Library::open(&db)
            && let Ok(Some(meta)) = library.song_metadata(track.id)
        {
            title_origin_is_import = meta.title_origin == "import";
            use_online_cover = meta.use_online_cover.unwrap_or(false);
            marked_pure_music = meta.marked_pure_music;
            stored_lyrics_source = meta.lyrics_source.clone();
        } else {
            title_origin_is_import = true;
        }
        let artist = track.artist.clone().unwrap_or_default();
        let album = track.album.clone().unwrap_or_default();
        let query_text = folia_lyrics::build_lyric_search_query(Some(&track.title), Some(&artist), Some(&album));
        let song_line = track.title.clone();
        let file_name = std::path::Path::new(&track.path)
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_default();
        let sources = self.online.as_ref().map(|host| offered_lyric_match_sources(host.omni())).unwrap_or_else(|| vec!["amll".to_owned()]);
        let initial_source = sources.first().cloned().unwrap_or_else(|| "amll".to_owned());
        let mut state = LyricMatchState {
            track_id: track.id,
            online: online_kind,
            song_line,
            artist: artist.clone(),
            album: album.clone(),
            file_name,
            duration_ms: track.duration * 1000.0,
            query: rune::TextEdit::new(query_text),
            source: initial_source,
            sources,
            rows: Vec::new(),
            selected_key: None,
            searching: false,
            request_id: 0,
            saving: false,
            cover_switch: None,
            metadata_switch: None,
            lyrics_source: stored_lyrics_source.or(Some("online".to_owned())),
            song_use_online_cover: use_online_cover,
            title_origin_is_import,
            marked_pure_music,
            has_local_lyrics: false,
            has_embedded_lyrics: track.has_embedded_lyrics,
            preview_lines: None,
            preview_failed: false,
            preview_pure_music: false,
            fetched: None,
            failure: None,
            search_failed: false,
        };
        self.lyric_match = Some(state);
        self.kick_lyric_match_search(true);
    }

    pub fn close_lyric_match(&mut self) {
        self.lyric_match = None;
    }

    /// The window's own first search, a hand submit, or a source turn — all land here.
    /// `anew` clears what the search before found even when there is nothing to search.
    pub fn kick_lyric_match_search(&mut self, anew: bool) {
        let Some(state) = self.lyric_match.as_mut() else { return };
        state.request_id += 1;
        let request = state.request_id;
        let text = state.query.text.trim().to_owned();
        if text.is_empty() {
            if anew {
                state.searching = false;
                state.rows = Vec::new();
                state.selected_key = None;
            }
            return;
        }
        state.searching = true;
        state.search_failed = false;
        state.rows = Vec::new();
        state.selected_key = None;
        state.preview_lines = None;
        state.fetched = None;
        let source = state.source.clone();
        let queries = folia_lyrics::build_amll_db_search_queries(&text);
        let target = crate::lyric_match_host::state_target(state);
        if let Some(host) = self.online.as_mut() {
            host.start_match_search(request, source, text, queries, target);
        } else {
            state.searching = false;
        }
    }

    /// Frame-pump half: lands search answers and lyric fetches whose request is still live.
    /// Returns true when state moved (a frame is wanted anyway by the pump's callers).
    pub fn poll_lyric_match(&mut self) -> bool {
        let mut forget_misses = false;
        let mut landed_search = None;
        let mut landed_fetch = None;
        if let Some(host) = self.online.as_mut() {
            landed_search = host.poll_match_search();
            landed_fetch = host.poll_match_fetch();
        }
        let landed = landed_search.is_some() || landed_fetch.is_some();
        if let Some((request, answer)) = landed_search {
            let live = self.lyric_match.as_ref().is_some_and(|state| state.request_id == request);
            if live && let Some(state) = self.lyric_match.as_mut() {
                state.searching = false;
                match answer {
                    Some(songs) => {
                        let target = state_target(state);
                        let rows: Vec<MatchRow> = songs
                            .iter()
                            .map(|song| {
                                let details = folia_lyrics::calculate_match_score_details(
                                    &target,
                                    song,
                                    folia_lyrics::MatchScorePurpose::Lyrics,
                                    None,
                                );
                                let platform = song.get("amllDbPlatform").and_then(Value::as_str);
                                let source = state.source.clone();
                                let id = match song.get("id") {
                                    Some(Value::String(id)) => id.clone(),
                                    Some(other) => other.to_string(),
                                    None => String::new(),
                                };
                                MatchRow {
                                    key: folia_ui_rune::lyric_match_window::lyric_match_result_key(&source, platform, &id),
                                    score: details.score,
                                    duration_matched: details.duration_matched,
                                    title: song.get("name").and_then(Value::as_str).unwrap_or("").to_owned(),
                                    artists: song
                                        .get("artists")
                                        .and_then(Value::as_array)
                                        .map(|artists| {
                                            artists
                                                .iter()
                                                .filter_map(|artist| artist.get("name").and_then(Value::as_str))
                                                .collect::<Vec<_>>()
                                                .join(", ")
                                        })
                                        .unwrap_or_default(),
                                    album: song
                                        .get("album")
                                        .and_then(|album| album.get("name"))
                                        .and_then(Value::as_str)
                                        .unwrap_or("")
                                        .to_owned(),
                                    song: song.clone(),
                                }
                            })
                            .collect();
                        // upstream onFound: something was found — the stopped automatic
                        // search goes again (its misses are forgotten).
                        if !rows.is_empty() {
                            forget_misses = true;
                        }
                        state.rows = rows;
                    }
                    None => state.search_failed = true,
                }
            }
        }
        if let Some((request, fetched, platform, _probe_id)) = landed_fetch {
            let live = self.lyric_match.as_ref().is_some_and(|state| state.request_id == request);
            if live && let Some(state) = self.lyric_match.as_mut() {
                match fetched {
                    Some(provider) => {
                        let lines: Vec<String> = provider.lyrics.lines.iter().map(|line| line.text.clone()).filter(|text| !text.trim().is_empty()).collect();
                        state.preview_lines = Some(lines);
                        state.preview_pure_music = provider.is_pure_music;
                        state.preview_failed = false;
                        state.fetched = Some((provider.lyrics, provider.is_pure_music, platform));
                        forget_misses = true;
                    }
                    None => {
                        state.preview_lines = Some(Vec::new());
                        state.preview_failed = true;
                    }
                }
            }
        }
        if forget_misses {
            self.lyric_match_forget_misses();
        }
        landed
    }

    /// upstream forgetLocalSongLyricSearchMisses for the window's one song.
    pub fn lyric_match_forget_misses(&mut self) {
        let Some(state) = self.lyric_match.as_ref() else { return };
        let track_id = state.track_id;
        if let Some(db) = self.library_db.clone()
            && let Ok(mut library) = folia_library::Library::open(&db)
        {
            let _ = library.write_lyric_search_misses(track_id, None);
        }
    }

    /// Selecting a row fetches its lyric for the preview — upstream LyricPreviewPanel's
    /// lazy fetch on selection.
    pub fn lyric_match_select(&mut self, key: &str) {
        let mut fetch = None;
        {
            let Some(state) = self.lyric_match.as_mut() else { return };
            state.selected_key = Some(key.to_owned());
            // A chosen result turns the lyrics switch to the match.
            state.lyrics_source = Some("online".to_owned());
            state.preview_lines = None;
            state.preview_failed = false;
            state.fetched = None;
            if let Some(row) = state.rows.iter().find(|row| row.key == key) {
                let source = state.source.clone();
                let ids = if source == "amll" {
                    candidate_platform_ids(&row.song).map(|(_, ids)| ids)
                } else {
                    row.song.get("id").map(|id| vec![if id.is_string() { id.as_str().unwrap().to_owned() } else { id.to_string() }])
                };
                if let Some(ids) = ids.filter(|ids| !ids.is_empty()) {
                    let platform = if source == "amll" {
                        row.song.get("amllDbPlatform").and_then(Value::as_str).unwrap_or("ncm").to_owned()
                    } else {
                        source.clone()
                    };
                    fetch = Some((state.request_id, source, platform, ids));
                }
            }
        }
        if let Some((request, source, platform, ids)) = fetch
            && let Some(host) = self.online.as_mut()
        {
            host.start_match_fetch(request, source, platform, ids);
        }
    }

    /// Persist one match patch, surfacing the failure instead of swallowing it:
    /// upstream's applyLocalSongMatchSelection throws into the window's error surface,
    /// a silent close would tell the user the choice landed when it did not.
    fn persist_match_patch(&self, track_id: i64, patch: &folia_core::local_song_match_selection::MatchSelectionPatch) -> Option<String> {
        match self.library_db.clone() {
            None => Some("library db unavailable".to_owned()),
            Some(db) => match folia_library::Library::open(&db) {
                Err(error) => Some(format!("library open: {error}")),
                Ok(mut library) => match library.apply_match_selection_patch(track_id, patch) {
                    Err(error) => Some(format!("patch apply: {error}")),
                    Ok(()) => None,
                },
            },
        }
    }

    /// Upstream saveOnlineLyricMatch: the fetched lyric document is cached under the song's
    /// online identity and the override state records the match — the song id, the source,
    /// the pure-music verdict. A result with no lyrics and no pure-music verdict stores
    /// nothing, exactly upstream's false. The playing song's lyrics re-resolve on success.
    fn online_lyric_match_save(&mut self) {
        let prepared = {
            let Some(state) = self.lyric_match.as_mut() else { return };
            if state.saving {
                return;
            }
            let Some(key) = state.selected_key.clone() else { return };
            let Some(row) = state.rows.iter().find(|row| row.key == key) else { return };
            let has_lyrics = state.fetched.as_ref().is_some_and(|(lyrics, _, _)| !lyrics.lines.is_empty());
            let pure = state.preview_pure_music;
            if !has_lyrics && !pure {
                state.failure = Some("noLyricsAvailable".to_owned());
                return;
            }
            let song_id = row.song.get("id").map(|id| if id.is_string() { id.as_str().unwrap().to_owned() } else { id.to_string() }).unwrap_or_default();
            state.saving = true;
            (
                state.online.clone(),
                state.source.clone(),
                song_id,
                state.fetched.as_ref().map(|(lyrics, _, platform)| (lyrics.clone(), platform.clone())),
                pure,
            )
        };
        let (online, source, song_id, fetched, pure) = prepared;
        let Some(online) = online else { return };
        let track = folia_core::Track { online: Some(online), ..folia_core::Track::default() };
        let Some(cache_dir) = self.cache_dir.clone() else { return };
        if let Some((lyrics, _platform)) = &fetched {
            crate::lyric_cache_host::write_cached_lyrics(&cache_dir, &track, lyrics);
        }
        // The override document lands with or without a lyric payload — a pure-music verdict
        // is a concluded match too, upstream stores it the same way.
        let platform = fetched.as_ref().map(|(_, platform)| platform.clone());
        let mut document = crate::online_lyrics_state_host::matched_state(&source, &song_id, (source == "amll").then(|| platform.as_deref()).flatten());
        if let Some(object) = document.as_object_mut() {
            object.insert("matchedIsPureMusic".to_owned(), serde_json::Value::from(pure));
        }
        crate::online_lyrics_state_host::save_online_lyrics_state(&cache_dir, &track, &document);
        if let Some(state) = self.lyric_match.as_mut() {
            state.saving = false;
        }
        self.playback.reload_lyrics();
        self.close_lyric_match();
    }

    /// The save button. Builds the upstream patch through the ported decision logic and
    /// persists it; the fetched lyric document goes to the per-song cache under the local
    /// identity. The confirm-replace ask for manual entities is a documented gap: the
    /// library has no manual-assignment surface yet, so no entity can be protected.
    pub fn lyric_match_save(&mut self) {
        if self.lyric_match.as_ref().is_some_and(|state| state.online.is_some()) {
            self.online_lyric_match_save();
            return;
        }
        let prepared = {
            let Some(state) = self.lyric_match.as_mut() else { return };
            if state.saving {
                return;
            }
            let Some(key) = state.selected_key.clone() else { return };
            let Some(row) = state.rows.iter().find(|row| row.key == key) else { return };
            let cover_url = row
                .song
                .get("album")
                .and_then(|album| album.get("coverUrl"))
                .and_then(Value::as_str)
                .map(str::to_owned);
            let switches = MatchSwitches { use_online_metadata: state.metadata_switch, use_online_cover: state.cover_switch };
            let source = state.source.clone();
            let candidate = MatchCandidate { source: &source, cover_url: cover_url.as_deref() };
            let selection = resolve_lyric_match_metadata_selection(&source, &candidate, switches);
            let lyrics_online = state.lyrics_source.as_deref() == Some("online");
            let outcome = lyric_outcome(
                lyrics_online,
                state.fetched.is_some() || state.preview_failed,
                state.preview_pure_music,
                state.fetched.as_ref().is_some_and(|(lyrics, _, _)| !lyrics.lines.is_empty()),
                state.fetched.is_some(),
            );
            let online_lyrics = state.fetched.as_ref().map(|(_lyrics, pure, platform)| OnlineLyricsWrite {
                is_pure_music: *pure,
                song_id: row.song.get("id").map(|id| if id.is_string() { id.as_str().unwrap().to_owned() } else { id.to_string() }).unwrap_or_default(),
                source: state.source.clone(),
                provider_platform: (state.source == "amll").then(|| platform.clone()),
            });
            let input = MatchSelectionInput {
                metadata: selection.metadata,
                cover: selection.cover,
                lyrics: if lyrics_online { LyricsSelection::Online } else { LyricsSelection::Automatic },
                candidate_cover_url: cover_url.as_deref(),
                online_lyrics: online_lyrics.as_ref(),
                set_no_auto_match: None,
                set_pure_music_mark: if outcome.picked_pure_music { Some(true) } else { None },
            };
            let patch = build_song_patch(&input);
            state.saving = true;
            (
                patch,
                state.track_id,
                state.fetched.as_ref().map(|(lyrics, _, _)| lyrics.clone()),
                selection.cover == CoverSelection::Online && cover_url.is_some(),
                cover_url,
                lyrics_online,
                online_lyrics.is_some(),
                outcome.picked_pure_music,
                outcome.lyrics_failed,
                selection.cover,
            )
        };
        let (patch, track_id, cache_payload, cover_attempted, cover_url, lyrics_online, has_online_lyrics, pure_marked, lyrics_failed, cover_selection) = prepared;
        let persist_error = self.persist_match_patch(track_id, &patch);
        if let Some(error) = &persist_error {
            tracing::warn!(%error, "lyric match save could not persist");
        }
        if let (Some(cache_dir), Some(lyrics)) = (self.cache_dir.clone(), cache_payload) {
            write_local_matched_lyrics(&cache_dir, track_id, &lyrics);
        }
        let flags = folia_core::local_song_match_selection::apply_outcome_flags(
            cover_selection,
            cover_url.as_deref(),
            if lyrics_online { LyricsSelection::Online } else { LyricsSelection::Automatic },
            has_online_lyrics,
            pure_marked,
            lyrics_failed,
        );
        let failure = if persist_error.is_some() {
            persist_error.as_deref()
        } else {
            local_song_match_failure_key(flags.partial_lyrics_failure, cover_attempted, false)
        };
        if let Some(state) = self.lyric_match.as_mut() {
            state.saving = false;
            state.failure = failure.map(str::to_owned);
        }
        // A save whose persistence failed keeps the window open — closing would
        // tell the user the choice landed when it did not.
        if persist_error.is_some() {
            return;
        }
        // The choice landed: the playing song's lyrics re-resolve (upstream's onMatch
        // refresh), then the window closes with its work handed over.
        self.playback.reload_lyrics();
        self.close_lyric_match();
    }

    /// "No match": the file's own everything, and no automatic matching again.
    pub fn lyric_match_no_match(&mut self) {
        let Some(state) = self.lyric_match.as_mut() else { return };
        let input = MatchSelectionInput {
            metadata: MetadataSelection::Imported,
            cover: CoverSelection::Embedded,
            lyrics: LyricsSelection::Automatic,
            candidate_cover_url: None,
            online_lyrics: None,
            set_no_auto_match: Some(true),
            set_pure_music_mark: None,
        };
        let patch = build_song_patch(&input);
        let track_id = state.track_id;
        if let Some(error) = self.persist_match_patch(track_id, &patch) {
            tracing::warn!(%error, "lyric match no-match could not persist");
        }
        if let Some(db) = self.library_db.clone()
            && let Ok(mut library) = folia_library::Library::open(&db)
        {
            let _ = library.restore_imported_metadata(track_id);
        }
        self.playback.reload_lyrics();
        self.close_lyric_match();
    }

    /// The footer mark/unmark button — same write as the palette command, but the window
    /// stays open and reflects the new mark.
    pub fn lyric_match_toggle_pure_music(&mut self) {
        let (marked, track_id) = {
            let Some(state) = self.lyric_match.as_ref() else { return };
            (!state.marked_pure_music, state.track_id)
        };
        let input = MatchSelectionInput {
            metadata: MetadataSelection::Keep,
            cover: CoverSelection::Keep,
            lyrics: LyricsSelection::Keep,
            candidate_cover_url: None,
            online_lyrics: None,
            set_no_auto_match: None,
            set_pure_music_mark: Some(marked),
        };
        let patch = build_song_patch(&input);
        if let Some(error) = self.persist_match_patch(track_id, &patch) {
            tracing::warn!(%error, "lyric match pure-music mark could not persist");
        } else if let Some(state) = self.lyric_match.as_mut() {
            state.marked_pure_music = marked;
        }
        self.playback.reload_lyrics();
    }
}

pub fn state_target(state: &LyricMatchState) -> folia_lyrics::MatchTarget {
    folia_lyrics::MatchTarget {
        title: state.song_line.clone(),
        artist: state.artist.clone(),
        duration_ms: state.duration_ms,
        album: if state.album.is_empty() { None } else { Some(state.album.clone()) },
    }
}

fn candidate_platform_ids(song: &Value) -> Option<(String, Vec<String>)> {
    let platform = song.get("amllDbPlatform").and_then(Value::as_str)?.to_owned();
    let mut ids = Vec::new();
    if platform == "qq"
        && let Some(mid) = song.get("qqMid").and_then(Value::as_str)
    {
        ids.push(mid.to_owned());
    }
    if let Some(id) = song.get("id") {
        let text = if id.is_string() { id.as_str().unwrap().to_owned() } else { id.to_string() };
        ids.push(text);
    }
    ids.retain(|id| !id.trim().is_empty());
    ids.dedup();
    if ids.is_empty() { None } else { Some((platform, ids)) }
}

/// The local half of the per-song lyric cache: upstream stores `matchedLyrics` on the song
/// record; the port keeps the document out of the index database, one file per song under
/// `<cache>/lyrics/local_<id>.json` — same shape as the online cache.
pub fn write_local_matched_lyrics(cache_dir: &std::path::Path, track_id: i64, lyrics: &folia_core::Lyrics) {
    if lyrics.lines.is_empty() {
        return;
    }
    let path = cache_dir.join("lyrics").join(format!("local_{track_id}.json"));
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    if let Ok(bytes) = serde_json::to_vec(lyrics) {
        let _ = std::fs::write(path, bytes);
    }
}

pub fn read_local_matched_lyrics(cache_dir: &std::path::Path, track_id: i64) -> Option<folia_core::Lyrics> {
    let path = cache_dir.join("lyrics").join(format!("local_{track_id}.json"));
    let bytes = std::fs::read(path).ok()?;
    let lyrics: folia_core::Lyrics = serde_json::from_slice(&bytes).ok()?;
    if lyrics.lines.is_empty() { None } else { Some(lyrics) }
}
