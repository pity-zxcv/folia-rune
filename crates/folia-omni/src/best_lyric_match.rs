//! Production driver of upstream `autoMatchBestLyric`: the multi-source best-lyric machine over
//! live omni effects. Sources are walked in `buildLyricSourceOrder` order; each platform source is
//! searched, its best-scoring candidate's lyrics fetched (word-by-word ends the pick, lines are
//! kept as the fallback, a pure-music verdict ends the match), and the `amll` step probes the
//! netease candidate and falls back to AMLL's own search exactly as upstream's `tryAmllDb`. The
//! cover-timing last resort closes the pick. Host-injected pieces upstream takes from UI or
//! provider contracts the rune side does not have yet are documented at their sites: the metadata
//! dialog candidate, search-alias and alternate-artist rounds, and artist-alias rescoring.

use crate::amll_db::AmllDb;
use crate::{Omni, Track};
use folia_lyrics::{
    MatchAliases, MatchScorePurpose, MatchTarget, build_lyric_search_query, build_lyric_source_order,
    calculate_match_score_details, select_best_candidate,
};
use serde_json::Value;

/// Lyric sources omni can serve in production plus the credential-free amll step.
const PLATFORM_LYRIC_SOURCES: [&str; 4] = ["netease", "qq", "kugou", "spotify"];
/// Upstream `linesOnly` sources can be the fallback, never the word-by-word match.
const LINES_ONLY_SOURCES: [&str; 1] = ["spotify"];

pub struct BestLyricMatch {
    pub lyrics: folia_core::Lyrics,
    /// The winning lyric source id — upstream's `match.source` (`netease`, `qq`, `amll`, ...).
    pub source: String,
    pub is_pure_music: bool,
    pub cover_timing_only: bool,
}

fn target_of(track: &Track) -> MatchTarget {
    MatchTarget {
        title: track.title.clone(),
        artist: track.artist.clone().unwrap_or_default(),
        duration_ms: folia_lyrics::normalize_lyric_match_duration_ms(track.duration * 1000.0),
        album: track.album.clone().filter(|album| !album.trim().is_empty()),
    }
}

/// The machine over one title/artist round — upstream `matchUnderArtist` minus the alias rounds
/// (they need the provider's lyric-search-alias contract, documented in the sweep).
async fn match_under_artist(
    omni: &Omni,
    db: &AmllDb,
    track: &Track,
    target: &MatchTarget,
    order: &[String],
    retry_without_album: bool,
    song_has_lyrics: bool,
) -> Option<BestLyricMatch> {
    let mut line_fallback: Option<BestLyricMatch> = None;
    let mut cover_timing: Vec<(String, Track)> = Vec::new();

    for source in order {
        let lines_only = LINES_ONLY_SOURCES.contains(&source.as_str());
        // Lines-only lyrics can be the fallback, never the match: such a source is not asked
        // once another source has given lines.
        if lines_only && line_fallback.is_some() {
            continue;
        }
        if source == "amll" {
            // The amll step: own-platform and netease-candidate probes, then AMLL's own search —
            // the existing single-source driver is exactly upstream's tryAmllDb flow.
            if let Some(found) = crate::amll_auto_match::auto_match_amll_lyrics_with(db, Some(omni), track).await {
                if found.is_pure_music {
                    return Some(BestLyricMatch { lyrics: found.lyrics, source: "amll".to_string(), is_pure_music: true, cover_timing_only: false });
                }
                if found.lyrics.word_timed {
                    return Some(BestLyricMatch { lyrics: found.lyrics, source: "amll".to_string(), is_pure_music: false, cover_timing_only: false });
                }
                if line_fallback.is_none() {
                    line_fallback = Some(BestLyricMatch { lyrics: found.lyrics, source: "amll".to_string(), is_pure_music: false, cover_timing_only: false });
                }
            }
            continue;
        }
        if !PLATFORM_LYRIC_SOURCES.contains(&source.as_str()) {
            continue;
        }
        // One source failing is passed over: the pick goes on with the others.
        let picked = search_and_pick(omni, source, track, target, retry_without_album).await;
        let Some((song_track, cover)) = picked else { continue };
        if let Some(cover_track) = cover
            && !cover_timing.iter().any(|(s, _)| s == source)
        {
            cover_timing.push((source.clone(), cover_track));
        }
        let Some(song_track) = song_track else { continue };
        let processed = match omni.provider_lyrics(&song_track).await {
            Ok(found) => found,
            Err(error) => {
                tracing::warn!(%source, %error, "best-lyric candidate lyric fetch failed");
                continue;
            }
        };
        let Some(processed) = processed else { continue };
        if !lines_only && processed.is_pure_music {
            return Some(BestLyricMatch { lyrics: processed.lyrics, source: source.clone(), is_pure_music: true, cover_timing_only: false });
        }
        if processed.lyrics.lines.is_empty() {
            continue;
        }
        if !lines_only && processed.lyrics.word_timed {
            return Some(BestLyricMatch { lyrics: processed.lyrics, source: source.clone(), is_pure_music: false, cover_timing_only: false });
        }
        if line_fallback.is_none() {
            line_fallback = Some(BestLyricMatch { lyrics: processed.lyrics, source: source.clone(), is_pure_music: false, cover_timing_only: false });
        }
    }

    if line_fallback.is_some() {
        return line_fallback;
    }

    // The last resort, for a cover with no lyrics of its own: an original's lyrics taken on the
    // cover's timing alone.
    if !song_has_lyrics {
        for (source, song_track) in cover_timing {
            match omni.provider_lyrics(&song_track).await {
                Ok(Some(processed)) if !processed.is_pure_music && !processed.lyrics.lines.is_empty() => {
                    return Some(BestLyricMatch { lyrics: processed.lyrics, source, is_pure_music: false, cover_timing_only: true });
                }
                _ => continue,
            }
        }
    }
    None
}

/// One platform source's candidate pick — upstream `getBestCandidate`: the search, the scored
/// pick, the answered-search retry without the album. Returns (best, cover-timing candidate).
async fn search_and_pick(
    omni: &Omni,
    source: &str,
    track: &Track,
    target: &MatchTarget,
    retry_without_album: bool,
) -> Option<(Option<Track>, Option<Track>)> {
    let query = build_lyric_search_query(Some(&track.title), track.artist.as_deref(), track.album.as_deref());
    if query.trim().is_empty() {
        return None;
    }
    let page = omni.search(source, &query, folia_lyrics::AUTO_MATCH_SEARCH_LIMIT as u32, 0).await.ok()?;
    let songs: Vec<Value> = page.items.iter().map(crate::amll_auto_match::track_to_song_value).collect();
    let map_back = |items: &[Track], picked: Option<Value>| -> Option<Track> {
        let picked = picked?;
        let id = picked.get("id").map(|id| if id.is_string() { id.as_str().unwrap().to_owned() } else { id.to_string() })?;
        items.iter().find(|item| {
            let value = crate::amll_auto_match::track_to_song_value(item);
            value.get("id").map(|vid| if vid.is_string() { vid.as_str().unwrap().to_owned() } else { vid.to_string() }) == Some(id.clone())
        }).cloned()
    };
    let (best, cover) = pick_with_aliases(omni, source, &songs, target).await;
    let best_track = map_back(&page.items, best);
    let cover_track = map_back(&page.items, cover);
    if best_track.is_some() || !retry_without_album {
        return Some((best_track, cover_track));
    }
    // The retry without the album: only a search that answered is made again.
    let albumless = build_lyric_search_query(Some(&track.title), track.artist.as_deref(), None);
    if albumless == query {
        return Some((best_track, cover_track));
    }
    let page2 = omni.search(source, &albumless, folia_lyrics::AUTO_MATCH_SEARCH_LIMIT as u32, 0).await.ok()?;
    let songs2: Vec<Value> = page2.items.iter().map(crate::amll_auto_match::track_to_song_value).collect();
    let (best2, _cover2) = pick_with_aliases(omni, source, &songs2, target).await;
    Some((map_back(&page2.items, best2), cover_track))
}

/// Upstream `pickAmong`: the scored pick, and when nothing is taken, the near candidates —
/// title and length match while the artist does not — rescored with the other names the source
/// lists for their artists. A cover's timing reads no alias. Sources without the alias member
/// answer empty and the pick scores names as written, exactly as upstream.
async fn pick_with_aliases(
    omni: &Omni,
    source: &str,
    songs: &[Value],
    target: &MatchTarget,
) -> (Option<Value>, Option<Value>) {
    let (best, cover) = select_best_candidate(source, songs, target, None);
    if best.is_some() || target.artist.trim().is_empty() {
        return (best, cover);
    }
    let near: Vec<&Value> = songs
        .iter()
        .take(folia_lyrics::AUTO_MATCH_SEARCH_LIMIT)
        .filter(|song| {
            let details = calculate_match_score_details(target, song, MatchScorePurpose::Lyrics, None);
            details.duration_matched == Some(true) && details.title_matched && !details.artist_matched
        })
        .collect();
    if near.is_empty() {
        return (best, cover);
    }
    let mut ids: Vec<String> = Vec::new();
    for song in &near {
        for artist in song.get("artists").and_then(Value::as_array).cloned().unwrap_or_default() {
            let id = artist
                .get("id")
                .map(|id| if id.is_string() { id.as_str().unwrap().to_owned() } else { id.to_string() })
                .unwrap_or_default();
            if !id.is_empty() && id != "0" && !ids.contains(&id) {
                ids.push(id);
            }
        }
    }
    if ids.is_empty() {
        return (best, cover);
    }
    let answered = omni.artist_aliases(source, &ids).await;
    if answered.is_empty() {
        return (best, cover);
    }
    let aliases = MatchAliases { artists: answered };
    let (best_aliased, _) = select_best_candidate(source, songs, target, Some(&aliases));
    (best_aliased, cover)
}

/// Upstream `autoMatchBestLyric` over live effects. `song_has_lyrics` is upstream's option of the
/// same name: a song with lyrics of its own never takes a cover-timing-only match.
/// Upstream's instrumental-title marker: an alias that drops it may be the backing track's
/// name, and the match score keeps such markers apart — the alias round is not made then.
fn instrumental_marked(title: &str) -> bool {
    let lower = title.to_lowercase();
    lower.contains("instrumental")
        || lower.contains("off vocal")
        || lower.contains("karaoke")
        || lower.contains("伴奏")
        || lower.contains("カラオケ")
        || lower.contains("インスト")
        || lower.split(|ch: char| !ch.is_alphanumeric()).any(|word| word == "inst")
}

/// Upstream `matchUnderNames`: the given title and artist, then the provider's search alias,
/// then the alternate artist name. Only the first round searches without the album. A cover-timing
/// last-resort match never ends the pick early — another name is still asked.
async fn match_under_names(
    omni: &Omni,
    db: &AmllDb,
    track: &Track,
    order: &[String],
    retry_without_album: bool,
    song_has_lyrics: bool,
) -> Option<BestLyricMatch> {
    let target = target_of(track);
    let first = match_under_artist(omni, db, track, &target, order, retry_without_album, song_has_lyrics).await;
    let mut best = first;
    if let Some(found) = &best
        && (found.is_pure_music || found.lyrics.word_timed)
        && !found.cover_timing_only
    {
        return best;
    }

    // The search alias: another name the song's own provider lists it under. Asked only when
    // the given names found no word-level lyric.
    if let Some(alias) = omni.lyric_search_alias(track)
        && alias.title != track.title
        && !(instrumental_marked(&track.title) && !instrumental_marked(&alias.title))
    {
        let mut aliased = track.clone();
        aliased.title = alias.title.clone();
        aliased.artist = if alias.artist.is_empty() { None } else { Some(alias.artist.clone()) };
        if let Some(album) = alias.album.clone().filter(|album| !album.trim().is_empty()) {
            aliased.album = Some(album);
        }
        let alias_target = target_of(&aliased);
        let result = match_under_artist(omni, db, &aliased, &alias_target, order, false, song_has_lyrics).await;
        match result {
            Some(found) if found.cover_timing_only => {
                if best.is_none() {
                    best = Some(found);
                }
            }
            Some(found) => {
                let better = best.as_ref().is_none_or(|current| {
                    current.cover_timing_only || (!found.is_pure_music && found.lyrics.word_timed)
                });
                if better {
                    return Some(found);
                }
            }
            None => {}
        }
    }
    if best.as_ref().is_some_and(|found| !found.cover_timing_only) {
        return best;
    }

    // The alternate artist round — upstream's ytm-only `getAlternateArtistName`: the artist as
    // the provider's other-language page writes it. Only the artist changes here: the title is
    // scored as it is, and a katakana title does not match its Latin spelling; a title under
    // another name is the alias round's, above.
    let Some(alternate) = omni.alternate_artist_name(track).await else {
        return best;
    };
    if alternate == target.artist || alternate.trim().is_empty() {
        return best;
    }
    let mut renamed = track.clone();
    renamed.artist = Some(alternate.clone());
    let alternate_target = MatchTarget { artist: alternate, ..target };
    let alternate_match = match_under_artist(omni, db, &renamed, &alternate_target, order, false, song_has_lyrics).await;
    match alternate_match {
        Some(found) if !found.cover_timing_only => Some(found),
        other => best.or(other),
    }
}

pub async fn auto_match_best_lyric(
    omni: &Omni,
    db: &AmllDb,
    track: &Track,
    preferred_source: Option<&str>,
    retry_without_album: bool,
    song_has_lyrics: bool,
) -> Option<BestLyricMatch> {
    let registered: Vec<&str> = PLATFORM_LYRIC_SOURCES.iter().copied().chain(["amll"]).collect();
    let order = build_lyric_source_order(preferred_source, &registered);
    match_under_names(omni, db, track, &order, retry_without_album, song_has_lyrics).await
}
