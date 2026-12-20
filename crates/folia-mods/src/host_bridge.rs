//! Runtime snapshot assembly from `runtime/hostBridge.ts` (IPC scheduling itself is host-side).

use serde_json::{Value,json};
use crate::folium_dto::{FoliumSongRefPool,to_folium_lines,to_folium_song_with_identity,to_folium_theme};

pub const FOLIUM_SNAPSHOT_PUSH_DEBOUNCE_MS:u64=120;

pub fn folium_playback_state_name(player_state:&str)->&'static str{
    match player_state{"PLAYING"=>"playing","PAUSED"=>"paused",_=>"stopped"}
}

fn finite_or_zero(value:&Value)->f64{value.as_f64().filter(|value|value.is_finite()).unwrap_or(0.0)}
fn clamp_media_volume(volume:f64)->f64{volume.max(0.0).min(1.0)}

/// The snapshot pushed after the debounce. `song_identity` is the host's object identity token for
/// the displayed song; `captured_at_ms` and the tuner/param bundles are host-supplied because they are
/// live timestamps and store objects upstream.
pub fn build_folium_runtime_snapshot(
    captured_at_ms:i64,
    song:Option<&Value>,
    song_identity:u64,
    player_state:&str,
    position:f64,
    duration:&Value,
    lyrics:Option<&Value>,
    theme:Option<&Value>,
    is_daylight:bool,
    visualizer_mode:Option<&str>,
    volume:f64,
    muted:bool,
    loop_mode:&str,
    visualizer_tunings:&Value,
    folium_params:&Value,
    pool:&mut FoliumSongRefPool,
)->Value{
    let lines=lyrics.and_then(|lyrics|lyrics.get("lines"));
    let artists=song.and_then(|song|song.get("artists").and_then(Value::as_array)).map(|artists|artists.iter().filter_map(|artist|artist.get("name").and_then(Value::as_str)).collect::<Vec<_>>().join(" / ")).unwrap_or_default();
    let duration_value=finite_or_zero(duration);
    json!({
        "capturedAt":captured_at_ms,
        "public":{
            "song":to_folium_song_with_identity(song,pool,song_identity),
            "state":folium_playback_state_name(player_state),
            "position":position,
            "duration":duration_value,
            "lines":to_folium_lines(lines),
            "theme":to_folium_theme(theme,is_daylight),
            "visualizerMode":visualizer_mode,
            "volume":clamp_media_volume(volume),
            "muted":muted,
            "loopMode":loop_mode,
        },
        "internal":{
            "lyricData":lyrics.cloned().unwrap_or(Value::Null),
            "visualizerMode":visualizer_mode,
            "visualizerTunings":visualizer_tunings,
            "theme":theme.cloned().unwrap_or(Value::Null),
            "songMeta":{"title":song.and_then(|song|song.get("name").and_then(Value::as_str)).unwrap_or(""),"artist":artists,"duration":duration_value},
            "foliumParams":folium_params,
        }
    })
}
