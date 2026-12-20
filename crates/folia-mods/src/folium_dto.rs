use serde_json::{Map, Value, json};
use std::collections::HashMap;

fn obj(value: &Value) -> Option<&Map<String, Value>> {
    value.as_object()
}

fn array(value: Option<&Value>) -> &[Value] {
    value.and_then(Value::as_array).map(Vec::as_slice).unwrap_or(&[])
}

fn finite(value: Option<&Value>) -> Option<f64> {
    value.and_then(Value::as_f64).filter(|value| value.is_finite())
}

fn truthy(value: Option<&Value>) -> bool {
    match value {
        None | Some(Value::Null) => false,
        Some(Value::Bool(value)) => *value,
        Some(Value::String(value)) => !value.is_empty(),
        Some(Value::Number(value)) => value.as_f64().is_some_and(|value| value != 0.0),
        Some(_) => true,
    }
}

fn insert_present(out: &mut Map<String, Value>, source: &Map<String, Value>, key: &str) {
    if let Some(value) = source.get(key) {
        out.insert(key.to_owned(), value.clone());
    }
}

fn insert_truthy_string(out: &mut Map<String, Value>, source: &Map<String, Value>, key: &str) {
    if let Some(value) = source.get(key).and_then(Value::as_str).filter(|value| !value.is_empty()) {
        out.insert(key.to_owned(), json!(value));
    }
}

fn project_rubies(rubies: &[Value]) -> Vec<Value> {
    rubies
        .iter()
        .filter_map(|ruby| {
            let ruby = obj(ruby)?;
            let mut out = Map::new();
            out.insert("text".to_owned(), ruby.get("text").cloned().unwrap_or(Value::Null));
            out.insert("startTime".to_owned(), ruby.get("startTime").cloned().unwrap_or(Value::Null));
            out.insert("endTime".to_owned(), ruby.get("endTime").cloned().unwrap_or(Value::Null));
            Some(Value::Object(out))
        })
        .collect()
}

fn project_syllables(syllables: &[Value]) -> Vec<Value> {
    syllables
        .iter()
        .filter_map(|syllable| {
            let syllable = obj(syllable)?;
            let mut out = Map::new();
            for key in ["text", "startTime", "endTime"] {
                out.insert(key.to_owned(), syllable.get(key).cloned().unwrap_or(Value::Null));
            }
            insert_present(&mut out, syllable, "endsWithSpace");
            let ruby = array(syllable.get("ruby"));
            if !ruby.is_empty() {
                out.insert("ruby".to_owned(), json!(project_rubies(ruby)));
            }
            insert_present(&mut out, syllable, "obscene");
            insert_present(&mut out, syllable, "emptyBeat");
            Some(Value::Object(out))
        })
        .collect()
}

fn project_words(words: Option<&Value>) -> Vec<Value> {
    array(words)
        .iter()
        .filter_map(|word| {
            let word = obj(word)?;
            let mut out = Map::new();
            for key in ["text", "startTime", "endTime"] {
                out.insert(key.to_owned(), word.get(key).cloned().unwrap_or(Value::Null));
            }
            let syllables = array(word.get("syllables"));
            if !syllables.is_empty() {
                out.insert("syllables".to_owned(), json!(project_syllables(syllables)));
            }
            Some(Value::Object(out))
        })
        .collect()
}

fn project_alternate_texts(texts: &[Value]) -> Vec<Value> {
    texts
        .iter()
        .filter_map(|alternate| {
            let alternate = obj(alternate)?;
            let mut out = Map::new();
            out.insert("role".to_owned(), alternate.get("role").cloned().unwrap_or(Value::Null));
            insert_present(&mut out, alternate, "language");
            out.insert("text".to_owned(), alternate.get("text").cloned().unwrap_or(Value::Null));
            let syllables = array(alternate.get("syllables"));
            if !syllables.is_empty() {
                out.insert("syllables".to_owned(), json!(project_syllables(syllables)));
            }
            Some(Value::Object(out))
        })
        .collect()
}

fn project_background_vocal(vocal: &Value) -> Value {
    let vocal = obj(vocal).cloned().unwrap_or_default();
    let mut out = Map::new();
    for key in ["text", "startTime", "endTime"] {
        out.insert(key.to_owned(), vocal.get(key).cloned().unwrap_or(Value::Null));
    }
    out.insert("words".to_owned(), json!(project_words(vocal.get("words"))));
    insert_present(&mut out, &vocal, "agentId");
    insert_truthy_string(&mut out, &vocal, "translation");
    insert_truthy_string(&mut out, &vocal, "romanization");
    let alternate_texts = array(vocal.get("alternateTexts"));
    if !alternate_texts.is_empty() {
        out.insert("alternateTexts".to_owned(), json!(project_alternate_texts(alternate_texts)));
    }
    Value::Object(out)
}

fn line_background_vocals(line: &Map<String, Value>) -> Vec<Value> {
    if let Some(vocals) = line.get("backgroundVocals").and_then(Value::as_array).filter(|vocals| !vocals.is_empty()) {
        return vocals.clone();
    }
    line.get("backgroundVocal").filter(|vocal| truthy(Some(vocal))).cloned().into_iter().collect()
}

fn transition_timing(raw_duration: f64, transition: &str, reveal: &str) -> (f64, f64, f64) {
    if transition == "none" {
        return (0.0, 0.0, 0.0);
    }
    if transition == "fast" {
        return (
            (raw_duration * 0.45).clamp(0.045, 0.06),
            (raw_duration * 0.22).clamp(0.03, 0.04),
            if reveal == "instant" { 0.0 } else { 0.03 },
        );
    }
    let base = raw_duration.max(0.12);
    ((base * 0.34).clamp(0.22, 0.42), (base * 0.18).clamp(0.18, 0.32), if reveal == "instant" { 0.0 } else { 0.06 })
}

/// `buildLineRenderHints` for one host line.
pub fn build_line_render_hints_json(line: &Value) -> Value {
    fn js_max(left: f64, right: f64) -> f64 {
        if left.is_nan() || right.is_nan() { f64::NAN } else { left.max(right) }
    }
    // Missing numeric fields are undefined upstream, not zero: their arithmetic is NaN, every
    // duration-class comparison is false (therefore "normal"), and JSON.stringify writes NaN as null.
    let start = finite(line.get("startTime")).unwrap_or(f64::NAN);
    let end = finite(line.get("endTime")).unwrap_or(f64::NAN);
    let raw_duration = js_max(end - start, 0.0);
    let timing_class = if raw_duration < 0.10 { "micro" } else if raw_duration < 0.18 { "short" } else { "normal" };
    let transition = match timing_class {
        "micro" => "none",
        "short" => "fast",
        _ => "normal",
    };
    let reveal = match timing_class {
        "micro" => "instant",
        "short" => "fast",
        _ => "normal",
    };
    let render_end = if transition == "none" {
        js_max(end, start + 0.067)
    } else {
        let (enter, exit, hold) = transition_timing(raw_duration, transition, reveal);
        let last_word_end = array(line.get("words"))
            .last()
            .and_then(|word| finite(word.get("endTime")))
            .unwrap_or(end);
        let pass_start = js_max(last_word_end, start) + hold;
        let exit_start = if transition == "fast" {
            js_max(js_max(start + enter + 0.01, pass_start), end - exit)
        } else {
            js_max(pass_start, end - exit)
        };
        js_max(end, exit_start + exit)
    };
    json!({
        "rawDuration": raw_duration,
        "timingClass": timing_class,
        "renderEndTime": render_end,
        "lineTransitionMode": transition,
        "wordRevealMode": reveal,
    })
}

/// Project one host line to the frozen Folium DTO shape (freezing/identity caching are host boundaries).
pub fn to_folium_line(line: &Value) -> Value {
    let line = obj(line).cloned().unwrap_or_default();
    let mut out = Map::new();
    let words = project_words(line.get("words"));
    out.insert("words".to_owned(), json!(words));
    for key in ["startTime", "endTime"] {
        insert_present(&mut out, &line, key);
    }
    let full_text = line.get("fullText").cloned().unwrap_or_else(|| {
        Value::String(array(line.get("words")).iter().filter_map(|word| word.get("text")).filter_map(Value::as_str).collect::<String>())
    });
    out.insert("fullText".to_owned(), full_text);
    out.insert("renderHints".to_owned(), line.get("renderHints").cloned().unwrap_or_else(|| build_line_render_hints_json(&Value::Object(line.clone()))));
    insert_truthy_string(&mut out, &line, "translation");
    insert_truthy_string(&mut out, &line, "romanization");
    let alternate_texts = array(line.get("alternateTexts"));
    if !alternate_texts.is_empty() {
        out.insert("alternateTexts".to_owned(), json!(project_alternate_texts(alternate_texts)));
    }
    for key in ["id", "agentId", "songPart", "blockIndex", "isChorus", "chorusEffect"] {
        insert_present(&mut out, &line, key);
    }
    let vocals = line_background_vocals(&line);
    if !vocals.is_empty() {
        out.insert("backgroundVocals".to_owned(), json!(vocals.iter().map(project_background_vocal).collect::<Vec<_>>()));
    }
    let segments = array(line.get("wordSegments"));
    if !segments.is_empty() {
        out.insert("wordSegments".to_owned(), json!(segments));
    }
    Value::Object(out)
}

pub fn to_folium_lines(lines: Option<&Value>) -> Value {
    let Some(lines) = lines.and_then(Value::as_array).filter(|lines| !lines.is_empty()) else { return json!([]) };
    json!(lines.iter().map(to_folium_line).collect::<Vec<_>>())
}


fn theme_text<'a>(source: &'a Map<String, Value>, key: &str, default: &'a str) -> &'a str {
    source.get(key).and_then(Value::as_str).unwrap_or(default)
}

/// `toFoliumTheme`, including upstream defaults.
pub fn to_folium_theme(theme: Option<&Value>, is_daylight: bool) -> Value {
    let empty = Map::new();
    let source = theme.and_then(Value::as_object).unwrap_or(&empty);
    let mut out = Map::new();
    out.insert("name".to_owned(), json!(theme_text(source, "name", "default")));
    out.insert("backgroundColor".to_owned(), json!(theme_text(source, "backgroundColor", "#09090b")));
    out.insert("primaryColor".to_owned(), json!(theme_text(source, "primaryColor", "#fafafa")));
    out.insert("accentColor".to_owned(), json!(theme_text(source, "accentColor", "#fafafa")));
    out.insert("secondaryColor".to_owned(), json!(theme_text(source, "secondaryColor", "#a1a1aa")));
    out.insert("fontStyle".to_owned(), json!(theme_text(source, "fontStyle", "sans")));
    insert_truthy_string(&mut out, source, "fontFamily");
    if let Some(stack) = source.get("fontFamilyStack").and_then(Value::as_array).filter(|stack| !stack.is_empty()) {
        out.insert("fontFamilyStack".to_owned(), json!(stack));
    }
    insert_present(&mut out, source, "fontWeight");
    out.insert("animationIntensity".to_owned(), json!(theme_text(source, "animationIntensity", "normal")));
    if let Some(colors) = source.get("wordColors").and_then(Value::as_array).filter(|colors| !colors.is_empty()) {
        out.insert("wordColors".to_owned(), json!(colors));
    }
    if let Some(icons) = source.get("lyricsIcons").and_then(Value::as_array).filter(|icons| !icons.is_empty()) {
        out.insert("lyricsIcons".to_owned(), json!(icons));
    }
    insert_truthy_string(&mut out, source, "provider");
    insert_truthy_string(&mut out, source, "description");
    out.insert("isDaylight".to_owned(), json!(is_daylight));
    Value::Object(out)
}

pub const FOLIUM_SONG_REF_POOL_SIZE: usize = 5000;
pub const FOLIUM_SONG_REF_PREFIX: &str = "song-";

fn base36(mut value: u64) -> String {
    if value == 0 {
        return "0".to_owned();
    }
    let mut out = Vec::new();
    while value > 0 {
        let digit = (value % 36) as u8;
        out.push(if digit < 10 { b'0' + digit } else { b'a' + digit - 10 } as char);
        value /= 36;
    }
    out.iter().rev().collect()
}

/// Bounded least-recently-handed-out song-ref pool. JavaScript object identity is supplied by explicit song values here.
pub struct FoliumSongRefPool {
    refs_by_key: HashMap<String, String>,
    refs_by_identity: HashMap<u64, String>,
    songs_by_ref: Vec<(String, Value)>,
    counter: u64,
}

impl Default for FoliumSongRefPool {
    fn default() -> Self {
        Self { refs_by_key: HashMap::new(), refs_by_identity: HashMap::new(), songs_by_ref: Vec::new(), counter: 0 }
    }
}

impl FoliumSongRefPool {
    fn key(song: &Value) -> String {
        serde_json::to_string(song).unwrap_or_default()
    }

    pub fn ref_for(&mut self, song: &Value) -> String {
        let key = Self::key(song);
        if let Some(existing) = self.refs_by_key.get(&key).cloned() {
            if let Some(index) = self.songs_by_ref.iter().position(|(reference, _)| *reference == existing) {
                let entry = self.songs_by_ref.remove(index);
                self.songs_by_ref.push(entry);
                return existing;
            }
        }
        self.counter += 1;
        let reference = format!("{}{}", FOLIUM_SONG_REF_PREFIX, base36(self.counter));
        self.refs_by_key.insert(key, reference.clone());
        self.songs_by_ref.push((reference.clone(), song.clone()));
        if self.songs_by_ref.len() > FOLIUM_SONG_REF_POOL_SIZE {
            let (oldest, _) = self.songs_by_ref.remove(0);
            self.refs_by_key.retain(|_, value| *value != oldest);
        }
        reference
    }

    /// Upstream refs are keyed by JavaScript object identity. The JSON host supplies that identity as a stable token;
    /// structurally identical copies with different tokens intentionally receive different refs.
    pub fn ref_for_identity(&mut self, song: &Value, identity: u64) -> String {
        if let Some(existing) = self.refs_by_identity.get(&identity).cloned() {
            if let Some(index) = self.songs_by_ref.iter().position(|(reference, _)| *reference == existing) {
                let entry = self.songs_by_ref.remove(index);
                self.songs_by_ref.push(entry);
                return existing;
            }
        }
        self.counter += 1;
        let reference = format!("{}{}", FOLIUM_SONG_REF_PREFIX, base36(self.counter));
        self.refs_by_identity.insert(identity, reference.clone());
        self.songs_by_ref.push((reference.clone(), song.clone()));
        if self.songs_by_ref.len() > FOLIUM_SONG_REF_POOL_SIZE {
            let (oldest, _) = self.songs_by_ref.remove(0);
            self.refs_by_key.retain(|_, value| *value != oldest);
            self.refs_by_identity.retain(|_, value| *value != oldest);
        }
        reference
    }

    pub fn resolve(&self, reference: &str) -> Option<&Value> {
        self.songs_by_ref.iter().find(|(existing, _)| existing == reference).map(|(_, song)| song)
    }
}

fn js_string(value: Option<&Value>) -> Option<String> {
    match value {
        None | Some(Value::Null) => None,
        Some(Value::String(value)) => Some(value.clone()),
        Some(Value::Number(value)) => Some(value.to_string()),
        Some(Value::Bool(value)) => Some(value.to_string()),
        Some(other) => Some(other.to_string()),
    }
}

fn folium_song_projection(song: Option<&Value>, reference: String) -> Value {
    let Some(song) = song.filter(|song| truthy(Some(song))) else { return Value::Null };
    let source_ref = folia_core::get_playback_source_ref(song);
    let kind = source_ref.get("kind").and_then(Value::as_str).unwrap_or_default();
    let source = if kind == "online" { source_ref.get("providerId").and_then(Value::as_str).unwrap_or("netease") } else { kind };
    let artists = array(song.get("artists"))
        .iter()
        .filter_map(|artist| artist.get("name").and_then(Value::as_str))
        .filter(|name| !name.is_empty())
        .collect::<Vec<_>>()
        .join(" / ");
    json!({
        "id": js_string(song.get("id")),
        "title": song.get("name").and_then(Value::as_str).unwrap_or(""),
        "artist": artists,
        "album": song.get("album").and_then(Value::as_object).and_then(|album| album.get("name")).and_then(Value::as_str),
        "source": source,
        "ref": reference,
    })
}

/// Project a host song into the small Folium song DTO.
pub fn to_folium_song(song: Option<&Value>, pool: &mut FoliumSongRefPool) -> Value {
    let Some(song) = song.filter(|song| truthy(Some(song))) else { return Value::Null };
    let reference = pool.ref_for(song);
    folium_song_projection(Some(song), reference)
}


/// `to_folium_song` with the host-supplied object identity token upstream's WeakMap uses.
pub fn to_folium_song_with_identity(song: Option<&Value>, pool: &mut FoliumSongRefPool, identity: u64) -> Value {
    let Some(song) = song.filter(|song| truthy(Some(song))) else { return Value::Null };
    let reference = pool.ref_for_identity(song, identity);
    folium_song_projection(Some(song), reference)
}

pub fn to_folium_song_from_meta(title: Option<&str>, artist: Option<&str>, album: Option<&str>) -> Value {
    if !truthy(title.map(Value::from).as_ref()) && !truthy(artist.map(Value::from).as_ref()) {
        return Value::Null;
    }
    json!({"id":null,"title":title.unwrap_or(""),"artist":artist.unwrap_or(""),"album":album,"source":null,"ref":null})
}

pub fn to_folium_playback_failure_reason(reason: Option<&str>) -> &'static str {
    match reason {
        Some("sign-in-needed") => "auth",
        Some("account-refused" | "subscription-required" | "purchase-required" | "entitlement-required" | "preview-only" | "region-restricted" | "not-public") => "restricted",
        Some("taken-down") => "taken-down",
        Some("unreachable" | "local-service-stopped" | "retry-later") => "network",
        _ => "unknown",
    }
}

fn valid_timed_text(value: &Value) -> bool {
    truthy(Some(value)) && finite(value.get("startTime")).is_some() && finite(value.get("endTime")).is_some() && value.get("text").is_some_and(Value::is_string)
}

fn host_rubies(value: Option<&Value>) -> Option<Vec<Value>> {
    let rubies = value.and_then(Value::as_array)?;
    Some(
        rubies
            .iter()
            .filter(|ruby| valid_timed_text(ruby))
            .map(|ruby| {
                json!({"text":ruby.get("text"),"startTime":ruby.get("startTime"),"endTime":ruby.get("endTime")})
            })
            .collect(),
    )
}

fn host_syllables(value: Option<&Value>) -> Option<Vec<Value>> {
    let syllables = value.and_then(Value::as_array)?;
    let syllables: Vec<Value> = syllables
        .iter()
        .filter(|syllable| valid_timed_text(syllable))
        .map(|syllable| {
            let mut out = Map::new();
            for key in ["text", "startTime", "endTime"] {
                out.insert(key.to_owned(), syllable.get(key).cloned().unwrap_or(Value::Null));
            }
            if let Some(value) = syllable.get("endsWithSpace").filter(|value| value.is_boolean()) {
                out.insert("endsWithSpace".to_owned(), value.clone());
            }
            if let Some(ruby) = host_rubies(syllable.get("ruby")) {
                out.insert("ruby".to_owned(), json!(ruby));
            }
            if let Some(value) = syllable.get("obscene").filter(|value| value.is_boolean()) {
                out.insert("obscene".to_owned(), value.clone());
            }
            if let Some(value) = syllable.get("emptyBeat").filter(|value| value.is_number()) {
                out.insert("emptyBeat".to_owned(), value.clone());
            }
            Value::Object(out)
        })
        .collect();
    (!syllables.is_empty()).then_some(syllables)
}

fn host_words(value: Option<&Value>) -> Vec<Value> {
    array(value)
        .iter()
        .filter(|word| valid_timed_text(word))
        .map(|word| {
            let mut out = Map::new();
            for key in ["text", "startTime", "endTime"] {
                out.insert(key.to_owned(), word.get(key).cloned().unwrap_or(Value::Null));
            }
            if let Some(syllables) = host_syllables(word.get("syllables")) {
                out.insert("syllables".to_owned(), json!(syllables));
            }
            Value::Object(out)
        })
        .collect()
}

fn host_alternate_texts(value: Option<&Value>) -> Option<Vec<Value>> {
    let alternates = value.and_then(Value::as_array)?;
    let alternates: Vec<Value> = alternates
        .iter()
        .filter(|alternate| alternate.get("text").is_some_and(Value::is_string) && alternate.get("role").is_some_and(Value::is_string))
        .map(|alternate| {
            let mut out = Map::new();
            out.insert("role".to_owned(), alternate.get("role").cloned().unwrap_or(Value::Null));
            if let Some(value) = alternate.get("language").filter(|value| value.is_string()) {
                out.insert("language".to_owned(), value.clone());
            }
            out.insert("text".to_owned(), alternate.get("text").cloned().unwrap_or(Value::Null));
            if let Some(syllables) = host_syllables(alternate.get("syllables")) {
                out.insert("syllables".to_owned(), json!(syllables));
            }
            Value::Object(out)
        })
        .collect();
    (!alternates.is_empty()).then_some(alternates)
}

fn host_background_vocals(value: Option<&Value>) -> Option<Vec<Value>> {
    let vocals = value.and_then(Value::as_array)?;
    let vocals: Vec<Value> = vocals
        .iter()
        .filter(|vocal| valid_timed_text(vocal))
        .map(|vocal| {
            let mut out = Map::new();
            for key in ["text", "startTime", "endTime"] {
                out.insert(key.to_owned(), vocal.get(key).cloned().unwrap_or(Value::Null));
            }
            out.insert("words".to_owned(), json!(host_words(vocal.get("words"))));
            for key in ["agentId", "translation", "romanization"] {
                if let Some(value) = vocal.get(key).filter(|value| value.is_string()) {
                    out.insert(key.to_owned(), value.clone());
                }
            }
            if let Some(alternates) = host_alternate_texts(vocal.get("alternateTexts")) {
                out.insert("alternateTexts".to_owned(), json!(alternates));
            }
            Value::Object(out)
        })
        .collect();
    (!vocals.is_empty()).then_some(vocals)
}

fn valid_segmentation(text: &str, segments: Option<&Value>) -> Option<Vec<String>> {
    let segments = segments?.as_array()?;
    if segments.is_empty() || !segments.iter().all(|segment| segment.is_string()) {
        return None;
    }
    let strings: Vec<String> = segments.iter().filter_map(|segment| segment.as_str().map(str::to_owned)).collect();
    (strings.join("") == text).then_some(strings)
}

/// Map transformed DTO lines back to host lines. Structural equality stands in for JS object identity at the Rust boundary.
pub fn from_folium_lines(original: &Value, original_dtos: &Value, next: &Value) -> Value {
    let original_lines = array(Some(original));
    let original_dtos = array(Some(original_dtos));
    let mut chorus_origin_by_start = HashMap::new();
    for line in original_lines {
        if truthy(line.get("isChorus")) && truthy(line.get("chorusOrigin")) {
            if let (Some(start), Some(origin)) = (finite(line.get("startTime")), line.get("chorusOrigin").and_then(Value::as_str)) {
                chorus_origin_by_start.insert(start.to_bits(), origin.to_owned());
            }
        }
    }
    let mut lines = Vec::new();
    for dto in array(Some(next)) {
        if let Some(index) = original_dtos.iter().position(|original_dto| original_dto == dto) {
            lines.push(original_lines[index].clone());
            continue;
        }
        if !truthy(Some(dto)) || !dto.get("fullText").is_some_and(Value::is_string) || finite(dto.get("startTime")).is_none() || finite(dto.get("endTime")).is_none() {
            continue;
        }
        let words = host_words(dto.get("words"));
        let start = finite(dto.get("startTime")).unwrap_or(0.0);
        let end = finite(dto.get("endTime")).unwrap_or(start);
        let mut line = Map::new();
        let fallback_words = if words.is_empty() {
            vec![json!({"text":dto.get("fullText"),"startTime":dto.get("startTime"),"endTime":dto.get("endTime")})]
        } else {
            words
        };
        line.insert("words".to_owned(), json!(fallback_words));
        line.insert("startTime".to_owned(), dto.get("startTime").cloned().unwrap_or(Value::Null));
        line.insert("endTime".to_owned(), dto.get("endTime").cloned().unwrap_or(Value::Null));
        line.insert("fullText".to_owned(), dto.get("fullText").cloned().unwrap_or(Value::Null));
        for key in ["translation", "romanization", "id", "agentId", "songPart"] {
            if let Some(value) = dto.get(key).filter(|value| value.is_string()) {
                line.insert(key.to_owned(), value.clone());
            }
        }
        if let Some(alternates) = host_alternate_texts(dto.get("alternateTexts")) {
            line.insert("alternateTexts".to_owned(), json!(alternates));
        }
        if let Some(value) = dto.get("blockIndex").filter(|value| value.is_number()) {
            line.insert("blockIndex".to_owned(), value.clone());
        }
        if let Some(value) = dto.get("isChorus").filter(|value| value.is_boolean()) {
            line.insert("isChorus".to_owned(), value.clone());
        }
        if matches!(dto.get("chorusEffect").and_then(Value::as_str), Some("bars" | "circles" | "beams")) {
            line.insert("chorusEffect".to_owned(), dto.get("chorusEffect").cloned().unwrap_or(Value::Null));
        }
        if dto.get("isChorus") == Some(&Value::Bool(true)) {
            let origin = chorus_origin_by_start.get(&start.to_bits()).cloned().unwrap_or_else(|| "text".to_owned());
            line.insert("chorusOrigin".to_owned(), json!(origin));
        }
        if let Some(vocals) = host_background_vocals(dto.get("backgroundVocals")) {
            line.insert("backgroundVocals".to_owned(), json!(vocals));
        }
        if let Some(segments) = valid_segmentation(dto.get("fullText").and_then(Value::as_str).unwrap_or_default(), dto.get("wordSegments")) {
            line.insert("wordSegments".to_owned(), json!(segments));
        }
        let line_value = Value::Object(line);
        let hints = build_line_render_hints_json(&line_value);
        let mut with_hints = line_value.as_object().cloned().unwrap_or_default();
        with_hints.insert("renderHints".to_owned(), hints);
        lines.push(Value::Object(with_hints));
    }
    json!(lines)
}
