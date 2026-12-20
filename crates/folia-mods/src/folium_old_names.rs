use regex::Regex;
use serde_json::{Map, Value, json};
use std::collections::HashMap;

#[derive(Clone, Copy)]
pub struct FoliumOldNameRow {
    pub key: &'static str,
    pub old: &'static str,
    pub now: Option<&'static str>,
    pub advice: Option<&'static str>,
    pub pattern: Option<&'static str>,
    pub in_strings: bool,
}

pub const FOLIUM_OLD_CLIENT_NAMES: [FoliumOldNameRow; 12] = [
    FoliumOldNameRow {
        key: "subscribe",
        old: "ctx.subscribe",
        now: Some("ctx.onChange"),
        advice: None,
        pattern: Some(r"\bctx\s*\??\.\s*subscribe\b"),
        in_strings: false,
    },
    FoliumOldNameRow {
        key: "currentTime",
        old: "ctx.currentTime",
        now: Some("ctx.lyricTime (visualizers, stage layers) or ctx.playbackTime (progress buttons and layers)"),
        advice: None,
        pattern: Some(r"\bctx\s*\??\.\s*currentTime\b"),
        in_strings: false,
    },
    FoliumOldNameRow {
        key: "clockOn",
        old: "ctx.currentTime.on",
        now: Some("ctx.onLyricTime or ctx.onPlaybackTime"),
        advice: None,
        pattern: Some(r"\bcurrentTime\s*\??\.\s*on\s*\("),
        in_strings: false,
    },
    FoliumOldNameRow {
        key: "onTime",
        old: "ctx.onTime",
        now: Some("ctx.onLyricTime or ctx.onPlaybackTime"),
        advice: None,
        pattern: Some(r"\bctx\s*\??\.\s*onTime\b"),
        in_strings: false,
    },
    FoliumOldNameRow {
        key: "params",
        old: "params (of a settings section handle, of ctx in a settingsPanel)",
        now: Some("settings"),
        advice: None,
        pattern: Some(r"\.\s*params\s*\??\.\s*(?:get|set|reset|subscribe|schema)\b"),
        in_strings: false,
    },
    FoliumOldNameRow {
        key: "settingsSubscribe",
        old: "params.subscribe",
        now: Some("settings.onChange"),
        advice: None,
        pattern: Some(r"\bparams\s*\??\.\s*subscribe\b"),
        in_strings: false,
    },
    FoliumOldNameRow {
        key: "controlButtons",
        old: "folium.registries.controlButtons",
        now: Some("folium.registries.progressButtons"),
        advice: None,
        pattern: Some(r"\bregistries\s*\??\.\s*controlButtons\b"),
        in_strings: false,
    },
    FoliumOldNameRow {
        key: "tuningParams",
        old: "tunings.register({ params })",
        now: Some("tunings.register({ settings })"),
        advice: None,
        pattern: Some(r"\btunings\s*\??\.\s*register\s*\(\s*\{[^;]*?\bparams\s*:"),
        in_strings: false,
    },
    FoliumOldNameRow {
        key: "controlButtonMount",
        old: "data-folium-kind=\"control-button\"",
        now: Some("data-folium-kind=\"progress-button\""),
        advice: None,
        pattern: Some(r"data-folium-kind[^\]]*control-button\b"),
        in_strings: true,
    },
    FoliumOldNameRow {
        key: "internals",
        old: "folium.internals",
        now: None,
        advice: None,
        pattern: Some(r"\bfolium\s*\??\.\s*internals\b"),
        in_strings: false,
    },
    FoliumOldNameRow {
        key: "lyricsLrc",
        old: "getLyrics answering { lrc, translationLrc }",
        now: Some("{ main: { format: 'lrc', text, translationText } }"),
        advice: None,
        pattern: None,
        in_strings: false,
    },
    FoliumOldNameRow {
        key: "unknownEvent",
        old: "folium.events.on('<a name that is no event>')",
        now: None,
        advice: Some("does nothing; Folium 2 throws unknown-event:<name>"),
        pattern: None,
        in_strings: false,
    },
];

pub fn folium_old_client_names_json() -> Value {
    let mut out = Map::new();
    for row in FOLIUM_OLD_CLIENT_NAMES {
        out.insert(
            row.key.to_owned(),
            json!({"old":row.old,"now":row.now,"pattern":row.pattern,"inStrings":row.in_strings.then_some(true)}),
        );
    }
    Value::Object(out)
}

pub fn folium_old_registry_names_json() -> Value {
    json!({"controlButtons":"progressButtons"})
}

pub fn folium_old_name_advice(now: Option<&str>, advice: Option<&str>) -> String {
    advice.map(str::to_owned).unwrap_or_else(|| match now {
        None => "removed in Folium 2, nothing takes its place".to_owned(),
        Some(now) => format!("removed in Folium 2, use {now}"),
    })
}

pub fn folium_old_name_pattern_matches(row: &FoliumOldNameRow, text: &str) -> Option<bool> {
    let pattern = row.pattern?;
    Regex::new(pattern).ok().map(|regex| regex.is_match(text))
}

#[derive(Default)]
pub struct FoliumOldNameStore {
    by_mod: HashMap<String, Vec<String>>,
}

impl FoliumOldNameStore {
    pub fn note(&mut self, mod_id: &str, line: &str) {
        self.by_mod.entry(mod_id.to_owned()).or_default().push(line.to_owned());
    }

    /// Returns the warning line when it was newly said; upstream writes it to console here.
    pub fn say_once(&mut self, mod_id: &str, row: &FoliumOldNameRow) -> Option<String> {
        let line = format!("{}: {}", row.old, folium_old_name_advice(row.now, row.advice));
        if self.by_mod.get(mod_id).is_some_and(|lines| lines.iter().any(|existing| existing == &line)) {
            return None;
        }
        self.note(mod_id, &line);
        Some(line)
    }

    pub fn clear(&mut self, mod_id: &str) {
        self.by_mod.remove(mod_id);
    }

    pub fn by_mod_json(&self) -> Value {
        let mut out = Map::new();
        for (mod_id, lines) in &self.by_mod {
            out.insert(mod_id.clone(), json!(lines));
        }
        Value::Object(out)
    }
}
