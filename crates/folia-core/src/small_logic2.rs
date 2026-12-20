//! Additional small upstream helpers: media signal shape, settings class constants, and
//! account/style/playback-panel decisions.

use serde_json::{Value, json};

pub fn web_audio_signal(source: Option<&str>, representation: Option<&Value>) -> Value {
    let active = source.is_some_and(|source| !source.is_empty());
    let matching = if active && representation.and_then(|item| item.get("url")).and_then(Value::as_str) == source {
        representation
    } else {
        None
    };
    let transcoded = active
        && (matching.and_then(|item| item.get("kind")).and_then(Value::as_str) == Some("transcoded")
            || source.is_some_and(|source| source.starts_with("folia-transcode:")));
    json!({
        "active":active,
        "transcode":if !active { "noSource" } else if transcoded { "transcoded" } else { "notTranscoded" },
        "mimeType":matching.and_then(|item| item.get("mimeType")).and_then(Value::as_str).filter(|mime| !mime.is_empty()),
    })
}

pub fn settings_card_class_for(is_daylight: bool) -> &'static str {
    if is_daylight { "bg-black/[0.025] border-black/10" } else { "bg-white/5 border-white/5" }
}

pub fn settings_toggle_off_class_for(is_daylight: bool) -> &'static str {
    if is_daylight { "bg-zinc-300/90" } else { "bg-white/10" }
}

pub fn settings_divider_class_for(is_daylight: bool) -> &'static str {
    if is_daylight { "border-black/5" } else { "border-white/5" }
}

pub fn local_metadata_fill_idle_status_key(last_finished_at: Option<f64>, last_end: Option<&str>) -> &'static str {
    if last_finished_at.is_none() {
        return "options.localLibraryFillNever";
    }
    match last_end {
        Some("stopped") => "options.localLibraryFillStopped",
        Some("unreachable") => "options.localLibraryFillUnreachable",
        _ => "options.localLibraryFillDone",
    }
}

pub fn describe_daily_style(groups: &Value, selection: Option<&Value>) -> String {
    let Some(selection) = selection else { return String::new() };
    let group_id = selection.get("groupId").and_then(Value::as_str).unwrap_or_default();
    let tags = groups
        .as_array()
        .and_then(|items| items.iter().find(|group| group.get("id").and_then(Value::as_str) == Some(group_id)))
        .and_then(|group| group.get("tags"))
        .and_then(Value::as_array);
    selection
        .get("tagIds")
        .and_then(Value::as_array)
        .map(|ids| {
            ids.iter()
                .filter_map(|id| {
                    let id = id.as_str()?;
                    tags?.iter().find(|tag| tag.get("id").and_then(Value::as_str) == Some(id))?.get("name")?.as_str()
                })
                .collect::<Vec<_>>()
                .join(" · ")
        })
        .unwrap_or_default()
}

pub fn toggle_daily_style_tag(selection: Option<&Value>, group_id: &str, tag_id: &str) -> Value {
    let Some(selection) = selection else {
        return json!({"groupId":group_id,"tagIds":[tag_id]});
    };
    if selection.get("groupId").and_then(Value::as_str) != Some(group_id) {
        return json!({"groupId":group_id,"tagIds":[tag_id]});
    }
    let existing: Vec<String> = selection
        .get("tagIds")
        .and_then(Value::as_array)
        .map(|ids| ids.iter().filter_map(Value::as_str).map(str::to_owned).collect())
        .unwrap_or_default();
    let tag_ids: Vec<String> = if existing.iter().any(|id| id == tag_id) {
        existing.into_iter().filter(|id| id != tag_id).collect()
    } else {
        let mut next = existing;
        next.push(tag_id.to_owned());
        next
    };
    json!({"groupId":group_id,"tagIds":tag_ids})
}

pub fn same_daily_style(left: Option<&Value>, right: Option<&Value>) -> bool {
    match (left, right) {
        (None, None) => true,
        (Some(left), Some(right)) => {
            let left_ids: Vec<&str> = left
                .get("tagIds")
                .and_then(Value::as_array)
                .map(|ids| ids.iter().filter_map(Value::as_str).collect())
                .unwrap_or_default();
            let right_ids: Vec<&str> = right
                .get("tagIds")
                .and_then(Value::as_array)
                .map(|ids| ids.iter().filter_map(Value::as_str).collect())
                .unwrap_or_default();
            left.get("groupId") == right.get("groupId")
                && left_ids.len() == right_ids.len()
                && left_ids.iter().all(|id| right_ids.contains(id))
        }
        _ => false,
    }
}

pub fn resolve_online_provider_account_view(
    requires_account: Option<bool>,
    has_user: bool,
    platform_available: bool,
    hydration: Option<&str>,
    status: Option<&str>,
) -> &'static str {
    if requires_account == Some(false) {
        return "accountless";
    }
    if has_user {
        return "authenticated";
    }
    if platform_available && (hydration == Some("loading") || status == Some("unknown")) {
        return "resolving";
    }
    "guest"
}

pub fn can_switch_to_provider_directly(status: &str, requires_account: Option<bool>) -> bool {
    status == "authenticated" || requires_account == Some(false)
}

#[derive(Default)]
pub struct HifiPanelState {
    pub is_signal_path_open: bool,
}

impl HifiPanelState {
    pub fn open_signal_path(&mut self) {
        self.is_signal_path_open = true;
    }

    pub fn close_signal_path(&mut self) {
        self.is_signal_path_open = false;
    }
}

pub const NEW_FEATURES_RELEASE_I18N_KEY: &str = "releaseNotes.v0_8_4";
pub const NEW_FEATURES_RELEASE_CODENAME: &str = "Fresco";
pub const NEW_FEATURES_RELEASE_SERVICE_PACK: u64 = 1;
pub const NEW_FEATURES_RELEASE_FEATURE_IDS: [&str; 6] =
    ["communitySources", "lyricFallback", "localLibrary", "tune", "bravaisHome", "moreDetails"];
