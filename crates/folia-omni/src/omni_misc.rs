use serde_json::{Value,json};

/// User id handed to the song's lyric provider: hidden matching-only sources are anonymous; otherwise
/// the account id wins only when non-nullish, then the caller context.
pub fn lyrics_provider_user_id(source_shown:bool,account_user_id:Option<&Value>,context_user_id:Option<&Value>)->Value{
    if !source_shown{return Value::Null}
    account_user_id.filter(|id|!id.is_null()).or(context_user_id).cloned().unwrap_or(Value::Null)
}

pub fn preview_notice_key(provider_key:Option<&str>)->&str{provider_key.unwrap_or("status.songPreviewOnly")}
pub fn preview_clip_start_ms(recorded:Option<f64>)->f64{recorded.unwrap_or(0.0).max(0.0)}

/// `canReportPlayback`: capability, object, shown source, item trait and provider veto are all conjunctive.
pub fn can_report_playback(capability:bool,reports_present:bool,source_shown:bool,item_reported:bool,provider_can_report:Option<bool>)->bool{
    capability&&reports_present&&source_shown&&item_reported&&provider_can_report.unwrap_or(true)
}

pub fn song_availability_or_unknown(availability:Option<Value>)->Value{availability.unwrap_or_else(||json!({"state":"unknown"}))}
