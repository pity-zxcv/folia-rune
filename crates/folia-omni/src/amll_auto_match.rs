// The production amllDb half of `autoMatchBestLyric.ts`'s `tryAmllDb`: given a playing track,
// find its AMLL TTML DB lyrics — the own-platform id probe first (a netease/qq track's own id is
// its best candidate), then AMLL DB's own search exactly as upstream orders it.
//
// Upstream semantics carried over: the search walks `buildAmllDbSearchQueries` in order and stops
// at the first non-empty answer, a failed search stops the whole search (never a fallback
// request), candidates are match-score sorted and capped at 20 before
// `selectAmllDbSearchCandidate` picks one, the search probe is duration-fit-gated while platform
// probes are not, word-by-word ends the step while line-by-line is kept as the fallback, and a
// platform candidate that has any lyrics at all suppresses the search. Documented divergence:
// upstream also probes cross-platform metadata candidates found through provider searches (a ytm
// track's netease counterpart), which needs the provider-search integration; the search fallback
// covers those tracks here. Chorus-range decoration needs the platform chorus providers and is
// likewise left to that integration — upstream itself continues without a chorus when ranges
// cannot be had.

use folia_core::Track;
use folia_lyrics::{
    MatchTarget, build_amll_db_search_queries, build_lyric_search_query, calculate_match_score,
    normalize_lyric_match_duration_ms, select_amll_db_search_candidate, to_amll_db_song_results,
    AMLL_DB_SEARCH_END_SLACK_MS, AMLL_DB_SEARCH_MIN_END_RATIO,
};
use serde_json::Value;

use crate::ProviderLyrics;
use crate::amll_db::AmllDb;
use folia_lyrics::amll_db_transport::AmllApiSearchParams;

const AMLL_DB_SEARCH_PAGE_SIZE: u32 = 50;
const AMLL_DB_MAX_RESULTS: usize = 20;

fn target_of(track: &Track) -> MatchTarget {
    MatchTarget {
        title: track.title.clone(),
        artist: track.artist.clone().unwrap_or_default(),
        duration_ms: normalize_lyric_match_duration_ms(track.duration * 1000.0),
        album: track.album.clone().filter(|album| !album.trim().is_empty()),
    }
}

/// `fitsSongDuration` over the parsed line ends (seconds here, milliseconds upstream).
fn fits_duration(lyrics: &folia_core::Lyrics, duration_ms: f64) -> bool {
    if duration_ms <= 0.0 {
        return true;
    }
    let end_ms = lyrics.lines.iter().map(|line| line.end).fold(0.0_f64, f64::max) * 1000.0;
    end_ms <= duration_ms + AMLL_DB_SEARCH_END_SLACK_MS && end_ms >= duration_ms * AMLL_DB_SEARCH_MIN_END_RATIO
}

fn own_platform(track: &Track) -> Option<(&'static str, String)> {
    let online = track.online.as_ref()?;
    let platform = match online.provider.as_str() {
        "netease" => "ncm",
        "qq" => "qq",
        _ => return None,
    };
    let id = online.id.trim();
    (!id.is_empty()).then(|| (platform, id.to_owned()))
}

fn search_params_of(query: &Value) -> AmllApiSearchParams {
    if let Some(q) = query.get("q").and_then(Value::as_str) {
        return AmllApiSearchParams::Q(q.to_owned());
    }
    AmllApiSearchParams::Names {
        music_name: query.get("musicName").and_then(Value::as_str).unwrap_or_default().to_owned(),
        artist_name: query.get("artistName").and_then(Value::as_str).map(str::to_owned),
    }
}

fn candidate_ids(song: &Value) -> Option<(String, Vec<String>)> {
    let platform = song.get("amllDbPlatform").and_then(Value::as_str)?.to_owned();
    let mut ids = Vec::new();
    if platform == "qq" {
        // Upstream order: the mid first, the numeric id second — either may be how AMLL filed it.
        if let Some(mid) = song.get("qqMid").and_then(Value::as_str) {
            ids.push(mid.to_owned());
        }
    }
    if let Some(id) = song.get("id") {
        let text = if id.is_string() { id.as_str().unwrap().to_owned() } else { id.to_string() };
        ids.push(text);
    }
    ids.retain(|id| !id.trim().is_empty());
    ids.dedup();
    if ids.is_empty() { None } else { Some((platform, ids)) }
}

/// A provider search hit as upstream's SongResult JSON shape — the form `selectBestCandidate`
/// and the match-score details read (`id`, `name`, `artists[].name`, `album.name`, `durationMs`).
pub fn track_to_song_value(track: &Track) -> Value {
    let artists: Vec<Value> = track
        .online_info
        .as_ref()
        .map(|info| info.artists.clone())
        .unwrap_or_default()
        .into_iter()
        .map(|artist| serde_json::json!({"id": artist.id, "name": artist.name}))
        .collect();
    let artists = if artists.is_empty() {
        vec![serde_json::json!({"id": 0, "name": track.artist.clone().unwrap_or_default()})]
    } else {
        artists
    };
    serde_json::json!({
        "id": track.online.as_ref().map(|online| online.id.clone()).unwrap_or_default(),
        "name": track.title,
        "artists": artists,
        "album": {"id": 0, "name": track.album.clone().unwrap_or_default()},
        "durationMs": track.duration * 1000.0,
    })
}

/// `tryAmllDbCandidate`'s chorus decoration: when the TTML marks no chorus itself, the ranges of
/// the platform the lyric is filed under decorate it — upstream asks only NetEase (`getChorusRanges`),
/// a QQ lyric's chorus coming with QQ's own fetch, which the auto-match path has no access to.
/// Time-overlap marking is `applyChorusRangesByTime`'s; the per-range random visual effect is a
/// render-tier concern upstream rolls with Math.random and is not part of the lyric document.
/// A chorus-fetch failure is only logged upstream — the lyric goes on undecorated.
async fn decorate_chorus_ranges(omni: Option<&crate::Omni>, platform: &str, song_id: &str, lyrics: &mut crate::ProviderLyrics) {
    if lyrics.lyrics.lines.iter().any(|line| line.is_chorus) {
        return;
    }
    if platform != "ncm" {
        return;
    }
    let Some(omni) = omni else { return };
    let song = folia_core::OnlineId { provider: "netease".to_owned(), id: song_id.to_owned() };
    match omni.chorus_ranges(&song).await {
        Ok(ranges) if !ranges.is_empty() => folia_lyrics::mark_chorus_ranges(&mut lyrics.lyrics, &ranges),
        Ok(_) => {}
        Err(error) => tracing::warn!(%error, "amll chorus ranges unavailable"),
    }
}

/// The upstream amll step for one playing track: `Some` when AMLL DB had renderable lyrics,
/// word-by-word preferred over the line-by-line fallback.
pub async fn auto_match_amll_lyrics(db: &AmllDb, track: &Track) -> Option<ProviderLyrics> {
    auto_match_amll_lyrics_with(db, None, track).await
}

/// The full driver with the provider-search integration: `omni` searches netease for the
/// cross-platform candidate — upstream `tryAmllDb`'s netease probe, so a ytm (or any
/// non-netease) track whose netease counterpart AMLL filed gets the id probe before the
/// search fallback. Without `omni` the driver degrades to the amllDb-only flow.
pub async fn auto_match_amll_lyrics_with(db: &AmllDb, omni: Option<&crate::Omni>, track: &Track) -> Option<ProviderLyrics> {
    let target = target_of(track);
    let mut line_fallback: Option<ProviderLyrics> = None;
    let mut platform_candidate_has_lyrics = false;

    if let Some((platform, id)) = own_platform(track) {
        if let Some(mut lyrics) = db.fetch_lyrics(platform, &[id.clone()]).await {
            decorate_chorus_ranges(omni, platform, &id, &mut lyrics).await;
            platform_candidate_has_lyrics = true;
            if lyrics.lyrics.word_timed {
                return Some(lyrics);
            }
            line_fallback = line_fallback.or(Some(lyrics));
        }
    }

    // Upstream's netease-candidate probe: search the platform, take selectBestCandidate's pick,
    // probe AMLL under its id. Skipped when the track already is the netease candidate (the own
    // probe above covered it) and passed over silently when the search fails — upstream logs and
    // continues to the AMLL search all the same.
    if omni.is_some() && own_platform(track).is_none_or(|(platform, _)| platform != "ncm") {
        let query = build_lyric_search_query(Some(&track.title), track.artist.as_deref(), track.album.as_deref());
        if let Some(omni) = omni
            && !query.trim().is_empty()
        {
            match omni.search("netease", &query, folia_lyrics::AUTO_MATCH_SEARCH_LIMIT as u32, 0).await {
                Ok(page) => {
                    let songs: Vec<Value> = page.items.iter().map(track_to_song_value).collect();
                    if let Some(best) = folia_lyrics::select_best_candidate("netease", &songs, &target, None).0 {
                        let id = best.get("id").map(|id| if id.is_string() { id.as_str().unwrap().to_owned() } else { id.to_string() }).unwrap_or_default();
                        if !id.is_empty()
                            && let Some(mut lyrics) = db.fetch_lyrics("ncm", &[id.clone()]).await
                        {
                            decorate_chorus_ranges(Some(omni), "ncm", &id, &mut lyrics).await;
                            platform_candidate_has_lyrics = true;
                            if lyrics.lyrics.word_timed {
                                return Some(lyrics);
                            }
                            line_fallback = line_fallback.or(Some(lyrics));
                        }
                    }
                }
                Err(error) => tracing::warn!(%error, "amll netease candidate search failed"),
            }
        }
    }

    // Upstream: a platform candidate with any lyrics suppresses the search — what AMLL has under
    // the song's own platform id is authoritative for that cut.
    if platform_candidate_has_lyrics {
        return line_fallback;
    }

    if target.title.trim().is_empty() || target.artist.trim().is_empty() {
        return line_fallback;
    }
    let query = build_lyric_search_query(Some(&track.title), track.artist.as_deref(), track.album.as_deref());
    for params in build_amll_db_search_queries(&query) {
        let Some(items) = db.search(&search_params_of(&params), AMLL_DB_SEARCH_PAGE_SIZE).await else {
            // A failed search (rate limit, server error, network) stops the search entirely —
            // upstream throws rather than firing fallback requests.
            return line_fallback;
        };
        let candidates = to_amll_db_song_results(&items);
        if candidates.is_empty() {
            continue;
        }
        let mut sorted = candidates;
        sorted.sort_by(|a, b| calculate_match_score(&target, b).cmp(&calculate_match_score(&target, a)));
        sorted.truncate(AMLL_DB_MAX_RESULTS);
        let Some(picked) = select_amll_db_search_candidate(&sorted, &target) else {
            return line_fallback;
        };
        let Some((platform, ids)) = candidate_ids(&picked) else { return line_fallback };
        if let Some(mut lyrics) = db.fetch_lyrics(&platform, &ids).await {
            let probe_id = ids.first().cloned().unwrap_or_default();
            decorate_chorus_ranges(omni, &platform, &probe_id, &mut lyrics).await;
            if !fits_duration(&lyrics.lyrics, target.duration_ms) {
                return line_fallback;
            }
            if lyrics.lyrics.word_timed {
                return Some(lyrics);
            }
            line_fallback = line_fallback.or(Some(lyrics));
        }
        return line_fallback;
    }
    line_fallback
}
