//! Upstream `src/services/themeCache.ts` + `themeSanitizer.ts` + the playback-song keying and sync
//! fingerprints the cache keys are built from (`utils/appPlaybackGuards.ts`,
//! `services/sync/syncFingerprint.ts`). Pure: the cache itself is an injected key-value store
//! (upstream IndexedDB `db.ts`), and side effects upstream performs inline — migration copies and
//! registry registration — come back as explicit [`Effect`]s for the caller to apply. Songs are
//! duck-typed JSON exactly as upstream's `SongResult` is; provider-specific metadata overrides
//! (`getOnlineMusicProvider(...).songMetadata`) are a shell-side concern — the fallback
//! `createProviderSongMetadata` shape is what this module reads.

use serde_json::{Value, json};

/* ---------- themeSanitizer.ts ---------- */

fn is_record(value: &Value) -> bool {
    value.is_object()
}

/// `#rgb` or `#rrggbb`, trimmed; anything else is not a theme color.
fn normalize_hex_color_candidate(value: &Value) -> Option<String> {
    let trimmed = value.as_str()?.trim();
    let re = regex::Regex::new(r"^#(?:[0-9a-fA-F]{3}|[0-9a-fA-F]{6})$").unwrap();
    if !re.is_match(trimmed) {
        return None;
    }
    let hex = trimmed[1..].to_lowercase();
    if hex.len() == 3 {
        return Some(format!("#{}", hex.chars().map(|c| format!("{c}{c}")).collect::<String>()));
    }
    Some(format!("#{hex}"))
}

pub fn is_theme_hex_color(value: &Value) -> bool {
    normalize_hex_color_candidate(value).is_some()
}

pub fn normalize_theme_hex_color(value: &Value, fallback: &str, hard_fallback: &str) -> String {
    normalize_hex_color_candidate(value)
        .or_else(|| normalize_hex_color_candidate(&json!(fallback)))
        .unwrap_or_else(|| hard_fallback.to_owned())
}

fn normalize_font_style<'a>(value: &Value, fallback: &'a str) -> String {
    match value.as_str() {
        Some("serif") => "serif".to_owned(),
        Some("mono") => "mono".to_owned(),
        Some("sans") => "sans".to_owned(),
        _ => fallback.to_owned(),
    }
}

fn normalize_animation_intensity(value: &Value, fallback: &str) -> String {
    match value.as_str() {
        Some("calm") => "calm".to_owned(),
        Some("chaotic") => "chaotic".to_owned(),
        Some("normal") => "normal".to_owned(),
        _ => fallback.to_owned(),
    }
}

fn normalize_word_colors(value: &Value, fallback_color: &str) -> Vec<Value> {
    let Some(entries) = value.as_array() else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for entry in entries {
        if !is_record(entry) {
            continue;
        }
        let word = entry.get("word").and_then(Value::as_str).unwrap_or("").trim();
        if word.is_empty() {
            continue;
        }
        let color = normalize_theme_hex_color(entry.get("color").unwrap_or(&Value::Null), fallback_color, "#ffffff");
        out.push(json!({ "word": word, "color": color }));
    }
    out
}

fn normalize_lyrics_icons(value: &Value) -> Vec<String> {
    let Some(icons) = value.as_array() else {
        return Vec::new();
    };
    icons
        .iter()
        .filter_map(Value::as_str)
        .map(str::trim)
        .filter(|icon| !icon.is_empty())
        .take(12)
        .map(str::to_owned)
        .collect()
}

pub fn fallback_ai_dual_theme() -> Value {
    json!({
        "light": {
            "name": "AI Light",
            "backgroundColor": "#ffffff",
            "primaryColor": "#111827",
            "accentColor": "#2563eb",
            "secondaryColor": "#475569",
            "fontStyle": "sans",
            "animationIntensity": "normal",
            "wordColors": [],
            "lyricsIcons": [],
            "provider": "AI",
        },
        "dark": {
            "name": "AI Dark",
            "backgroundColor": "#0f172a",
            "primaryColor": "#f8fafc",
            "accentColor": "#7dd3fc",
            "secondaryColor": "#cbd5e1",
            "fontStyle": "sans",
            "animationIntensity": "normal",
            "wordColors": [],
            "lyricsIcons": [],
            "provider": "AI",
        },
    })
}

/// `sanitizeTheme` verbatim: starts from the fallback (unknown fallback keys survive), overrides
/// each known field with the sanitized source value, word colors falling back to the sanitized
/// accent color.
pub fn sanitize_theme(value: &Value, fallback_theme: &Value) -> Value {
    let empty = json!({});
    let source = if is_record(value) { value } else { &empty };
    let get = |key: &str| source.get(key).cloned().unwrap_or(Value::Null);
    let fallback = |key: &str| fallback_theme.get(key).cloned().unwrap_or(Value::Null);
    let fallback_str = |key: &str| fallback_theme.get(key).and_then(Value::as_str).unwrap_or("").to_owned();

    let accent_color = normalize_theme_hex_color(&get("accentColor"), &fallback_str("accentColor"), "#ffffff");

    let mut out = fallback_theme.clone();
    let map = out.as_object_mut().expect("fallback themes are objects");
    let name = get("name");
    let name_value = name
        .as_str()
        .map(str::trim)
        .filter(|n| !n.is_empty())
        .map(str::to_owned)
        .unwrap_or_else(|| fallback_str("name"));
    map.insert("name".to_owned(), json!(name_value));
    let description = get("description");
    if description.is_string() {
        map.insert("description".to_owned(), json!(description.as_str().unwrap().trim()));
    } else if fallback("description").is_null() {
        map.remove("description");
    }
    for key in ["backgroundColor", "primaryColor", "secondaryColor"] {
        let value = normalize_theme_hex_color(&get(key), &fallback_str(key), "#ffffff");
        map.insert(key.to_owned(), json!(value));
    }
    map.insert("accentColor".to_owned(), json!(accent_color.clone()));
    map.insert("fontStyle".to_owned(), json!(normalize_font_style(&get("fontStyle"), &fallback_str("fontStyle"))));
    map.insert(
        "animationIntensity".to_owned(),
        json!(normalize_animation_intensity(&get("animationIntensity"), &fallback_str("animationIntensity"))),
    );
    if source.get("wordColors").is_some() {
        map.insert("wordColors".to_owned(), json!(normalize_word_colors(&get("wordColors"), &accent_color)));
    }
    if source.get("lyricsIcons").is_some() {
        map.insert("lyricsIcons".to_owned(), json!(normalize_lyrics_icons(&get("lyricsIcons"))));
    }
    let provider = get("provider");
    if let Some(provider) = provider.as_str().map(str::trim).filter(|p| !p.is_empty()) {
        map.insert("provider".to_owned(), json!(provider));
    }
    out
}

pub fn sanitize_dual_theme(value: &Value) -> Value {
    let fallback = fallback_ai_dual_theme();
    sanitize_dual_theme_with(value, &fallback)
}

pub fn sanitize_dual_theme_with(value: &Value, fallback_theme: &Value) -> Value {
    let empty = json!({});
    let source = if is_record(value) { value } else { &empty };
    json!({
        "light": sanitize_theme(source.get("light").unwrap_or(&Value::Null), fallback_theme.get("light").unwrap()),
        "dark": sanitize_theme(source.get("dark").unwrap_or(&Value::Null), fallback_theme.get("dark").unwrap()),
    })
}

/* ---------- appPlaybackGuards.ts: the source ref and the playback key ---------- */

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SourceRef {
    Online { provider_id: String, media_id: String, cloud: bool },
    Local { media_id: String },
    Navidrome { media_id: String },
    Stage { media_id: String },
}

impl SourceRef {
    pub fn kind(&self) -> &'static str {
        match self {
            Self::Online { .. } => "online",
            Self::Local { .. } => "local",
            Self::Navidrome { .. } => "navidrome",
            Self::Stage { .. } => "stage",
        }
    }

    pub fn media_id(&self) -> &str {
        match self {
            Self::Online { media_id, .. } | Self::Local { media_id } | Self::Navidrome { media_id } | Self::Stage { media_id } => media_id,
        }
    }
}

fn source_ref_from_json(value: &Value) -> Option<SourceRef> {
    let object = value.as_object()?;
    let kind = object.get("kind")?.as_str()?;
    let media_id = object.get("mediaId")?.as_str()?.to_owned();
    Some(match kind {
        "online" => SourceRef::Online {
            provider_id: object.get("providerId")?.as_str()?.to_owned(),
            media_id,
            cloud: object.get("variant").and_then(Value::as_str) == Some("cloud"),
        },
        "local" => SourceRef::Local { media_id },
        "navidrome" => SourceRef::Navidrome { media_id },
        "stage" => SourceRef::Stage { media_id },
        _ => return None,
    })
}

fn id_string(id: &Value) -> String {
    match id {
        Value::Number(number) => number.to_string(),
        Value::String(text) => text.clone(),
        _ => String::new(),
    }
}

/// `resolveNavidromePlaybackCarrier`: a song is a navidrome carrier when its navidromeData is
/// navidrome, or it is navidrome itself with navidromeData attached.
fn navidrome_carrier_data(song: &Value) -> Option<&Value> {
    let data = song.get("navidromeData")?;
    if data.get("isNavidrome") == Some(&json!(true)) {
        return Some(data);
    }
    if song.get("isNavidrome") == Some(&json!(true)) {
        return Some(data);
    }
    None
}

fn is_navidrome_playback_song(song: &Value) -> bool {
    song.get("isNavidrome") == Some(&json!(true))
}

fn is_local_playback_song(song: &Value) -> bool {
    !is_navidrome_playback_song(song)
        && (song.get("isLocal") == Some(&json!(true))
            || song.pointer("/localRef/songId").and_then(Value::as_str).is_some())
}

fn is_stage_playback_song(song: &Value) -> bool {
    song.pointer("/sourceRef/kind") == Some(&json!("stage")) || song.get("isStage") == Some(&json!(true))
}

/// `getPlaybackSourceRef` verbatim, including the legacy cloud-song upgrade flags.
pub fn playback_source_ref(song: &Value) -> SourceRef {
    if let Some(explicit) = song.get("sourceRef").and_then(source_ref_from_json) {
        return explicit;
    }
    if is_stage_playback_song(song) {
        return SourceRef::Stage { media_id: id_string(song.get("id").unwrap_or(&Value::Null)) };
    }
    if is_local_playback_song(song) {
        return SourceRef::Local {
            media_id: song.pointer("/localRef/songId").and_then(Value::as_str).unwrap_or("").to_owned(),
        };
    }
    if is_navidrome_playback_song(song) {
        let media_id = navidrome_carrier_data(song)
            .and_then(|data| data.get("id"))
            .map(id_string)
            .filter(|id| !id.is_empty())
            .unwrap_or_else(|| id_string(song.get("id").unwrap_or(&Value::Null)));
        return SourceRef::Navidrome { media_id };
    }
    let cloud = song.get("sourceType").and_then(Value::as_str) == Some("cloud")
        || song.get("t") == Some(&json!(1))
        || song.get("t") == Some(&json!(2));
    SourceRef::Online {
        provider_id: song.get("providerId").and_then(Value::as_str).unwrap_or("netease").to_owned(),
        media_id: id_string(song.get("id").unwrap_or(&Value::Null)),
        cloud,
    }
}

/// `getPlaybackSongKey`: the collision-safe, source-aware cache key.
pub fn playback_song_key(song: &Value) -> String {
    let source_ref = playback_source_ref(song);
    match &source_ref {
        SourceRef::Online { provider_id, media_id, .. } => format!("online:{provider_id}:{media_id}"),
        _ => format!("{}:{}", source_ref.kind(), source_ref.media_id()),
    }
}

/* ---------- syncFingerprint.ts ---------- */

fn normalize_text(value: &Value) -> String {
    let Some(text) = value.as_str() else {
        return String::new();
    };
    text.trim().to_lowercase().split_whitespace().collect::<Vec<_>>().join(" ")
}

/// The fallback `createProviderSongMetadata` artist line, then the navidrome artist.
fn normalize_artists(song: &Value) -> String {
    let provider_artists = song
        .get("artists")
        .and_then(Value::as_array)
        .map(|artists| {
            artists
                .iter()
                .filter_map(|artist| artist.get("name").and_then(Value::as_str))
                .filter(|name| !name.is_empty())
                .collect::<Vec<_>>()
                .join(", ")
        })
        .unwrap_or_default();
    let navidrome_artist = song
        .get("navidromeData")
        .and_then(|data| {
            data.get("artist")
                .and_then(Value::as_str)
                .or_else(|| data.get("artistName").and_then(Value::as_str))
        })
        .unwrap_or("");
    normalize_text(&json!(if provider_artists.is_empty() { navidrome_artist } else { provider_artists.as_str() }))
}

fn song_source_kind(song: &Value) -> String {
    match playback_source_ref(song) {
        SourceRef::Online { provider_id, .. } => provider_id,
        other => other.kind().to_owned(),
    }
}

fn song_title(song: &Value) -> String {
    let title = song
        .get("name")
        .filter(|name| name.as_str().is_some_and(|n| !n.is_empty()))
        .cloned()
        .or_else(|| song.get("navidromeData").and_then(|data| data.get("title")).cloned())
        .unwrap_or(Value::Null);
    normalize_text(&title)
}

fn song_duration_ms(song: &Value) -> f64 {
    let candidate = song
        .get("durationMs")
        .and_then(Value::as_f64)
        .filter(|duration| *duration > 0.0)
        .or_else(|| song.get("navidromeData").and_then(|data| data.get("durationMs")).and_then(Value::as_f64));
    let Some(candidate) = candidate.filter(|duration| duration.is_finite()) else {
        return 0.0;
    };
    if candidate < 1000.0 { candidate * 1000.0 } else { candidate }
}

fn metadata_fingerprint(song: &Value, source_kind: &str) -> Option<String> {
    let title = song_title(song);
    let artists = normalize_artists(song);
    if title.is_empty() && artists.is_empty() {
        return None;
    }
    let rounded_duration_sec = (song_duration_ms(song) / 1000.0 / 5.0).round() * 5.0;
    Some(format!(
        "{}|{}|{}|{}",
        source_kind,
        if title.is_empty() { "unknown-title" } else { &title },
        if artists.is_empty() { "unknown-artist" } else { &artists },
        rounded_duration_sec as i64
    ))
}

pub fn create_netease_song_id_fingerprint(song_id: &Value) -> Option<String> {
    match song_id {
        Value::Number(number) if number.as_f64().is_some_and(f64::is_finite) => {
            Some(format!("netease:id:{}", id_string(song_id)))
        }
        Value::String(text) if !text.trim().is_empty() => Some(format!("netease:id:{}", text.trim())),
        _ => None,
    }
}

pub fn create_song_sync_fingerprint(song: &Value) -> Option<String> {
    if song.is_null() {
        return None;
    }
    let source_kind = song_source_kind(song);
    if let SourceRef::Online { provider_id, media_id, .. } = playback_source_ref(song) {
        return Some(format!("{provider_id}:id:{media_id}"));
    }
    metadata_fingerprint(song, &source_kind)
}

/// Fingerprint candidates in upstream order, deduplicated like the JS Set.
pub fn create_song_sync_fingerprint_candidates(song: &Value) -> Vec<String> {
    if song.is_null() {
        return Vec::new();
    }
    let source_kind = song_source_kind(song);
    let mut candidates = vec![create_song_sync_fingerprint(song), metadata_fingerprint(song, &source_kind)];
    if let SourceRef::Online { provider_id, .. } = playback_source_ref(song) {
        if provider_id == "netease" {
            candidates.push(create_netease_song_id_fingerprint(song.get("id").unwrap_or(&Value::Null)));
        }
    }
    let mut seen = std::collections::HashSet::new();
    candidates
        .into_iter()
        .flatten()
        .filter(|candidate| seen.insert(candidate.clone()))
        .collect()
}

/* ---------- themeCache.ts: the read path over an injected key-value store ---------- */

#[derive(Debug, Clone, PartialEq)]
pub enum CachedThemeState {
    Dual(Value),
    Legacy(Value),
    None,
}

/// Side effects upstream performs inline; the caller applies them to its store/registry.
#[derive(Debug, Clone, PartialEq)]
pub enum Effect {
    PutCache { key: String, value: Value },
    RegisterThemeSync { source: &'static str },
}

fn lookup(key: &str, get: &impl Fn(&str) -> Option<Value>) -> Option<Value> {
    get(key)
}

/// `getCachedThemeState`: a dual theme wins; the legacy single theme is the fallback.
pub fn cached_theme_state(song_key: &str, get: &impl Fn(&str) -> Option<Value>) -> CachedThemeState {
    if let Some(dual) = lookup(&format!("dual_theme_{song_key}"), get) {
        return CachedThemeState::Dual(sanitize_dual_theme(&dual));
    }
    if let Some(legacy) = lookup(&format!("theme_{song_key}"), get) {
        let fallback = fallback_ai_dual_theme();
        return CachedThemeState::Legacy(sanitize_theme(&legacy, fallback.get("dark").unwrap()));
    }
    CachedThemeState::None
}

/// `getCachedThemeStateForSong`: sync-registry fingerprints first, then the source-aware key,
/// then the legacy bare id — whose hit is migrated forward to the source-aware key.
pub fn cached_theme_state_for_song(
    song: &Value,
    registry: &std::collections::HashMap<String, String>,
    get: &impl Fn(&str) -> Option<Value>,
) -> (CachedThemeState, Vec<Effect>) {
    if song.is_null() {
        return (CachedThemeState::None, Vec::new());
    }
    let mut effects = Vec::new();

    for fingerprint in create_song_sync_fingerprint_candidates(song) {
        if let Some(cache_key) = registry.get(&fingerprint) {
            if let Some(synced) = lookup(cache_key, get) {
                return (CachedThemeState::Dual(sanitize_dual_theme(&synced)), effects);
            }
        }
    }

    let source_aware_key = playback_song_key(song);
    let local_state = cached_theme_state(&source_aware_key, get);
    if !matches!(local_state, CachedThemeState::None) {
        if matches!(local_state, CachedThemeState::Dual(_)) {
            effects.push(Effect::RegisterThemeSync { source: "manual" });
        }
        return (local_state, effects);
    }

    let legacy_key = id_string(song.get("id").unwrap_or(&Value::Null));
    let legacy_state = cached_theme_state(&legacy_key, get);
    match &legacy_state {
        CachedThemeState::Dual(theme) => {
            effects.push(Effect::PutCache { key: format!("dual_theme_{source_aware_key}"), value: theme.clone() });
            effects.push(Effect::RegisterThemeSync { source: "manual" });
        }
        CachedThemeState::Legacy(theme) => {
            effects.push(Effect::PutCache { key: format!("theme_{source_aware_key}"), value: theme.clone() });
        }
        CachedThemeState::None => {}
    }
    (legacy_state, effects)
}

/// `getLastDualTheme` (`last_dual_theme`) / `getLastLegacyTheme` (`last_theme`).
pub fn last_dual_theme(get: &impl Fn(&str) -> Option<Value>) -> Option<Value> {
    lookup("last_dual_theme", get).map(|dual| sanitize_dual_theme(&dual))
}

pub fn last_legacy_theme(get: &impl Fn(&str) -> Option<Value>) -> Option<Value> {
    lookup("last_theme", get).map(|legacy| {
        let fallback = fallback_ai_dual_theme();
        sanitize_theme(&legacy, fallback.get("dark").unwrap())
    })
}
