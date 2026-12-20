use serde_json::Value;

pub fn pick_navidrome_result<'a>(results:&'a [Value],song_name:&str)->Option<&'a Value>{
    results.iter().find(|result|result.get("name").and_then(Value::as_str).is_some_and(|name|name.eq_ignore_ascii_case(song_name))).or_else(||results.first())
}
pub fn pick_online_result(results:&[Value])->Option<&Value>{results.first()}
pub fn local_song_match_failure_key(applied:&Value)->Option<&'static str>{
    if applied.get("partialLyricsFailure").and_then(Value::as_bool)==Some(true){return Some("localMusic.lyricsNotAppliedOtherSaved")}
    if applied.get("coverAttempted").and_then(Value::as_bool)==Some(true)&&applied.get("coverCached").and_then(Value::as_bool)!=Some(true){return Some("localMusic.coverCacheFailed")}
    None
}
