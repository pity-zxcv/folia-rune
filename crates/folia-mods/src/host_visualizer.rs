//! Host visualizer write decision rules from `runtime/visualizer/hostVisualizer.ts`.

use serde_json::Value;

/// The player-panel rule a mod write follows: even switching to the mode already on screen is a
/// change while random-per-song is on, because the write turns that switch off.
pub fn folium_mode_write_changes(current_mode:&str,target_mode:&str,random_per_song:bool)->bool{
    current_mode!=target_mode||random_per_song
}

pub fn folium_set_mode_changed(before_mode:&str,before_random:bool,after_mode:&str,after_random:bool)->bool{
    before_mode!=after_mode||before_random!=after_random
}

/// Invalid background ids are refused before the store is asked; valid ones report whether the picked id changed.
pub fn folium_set_background_outcome(valid_background:bool,before:&str,after:&str)->bool{
    valid_background&&before!=after
}

/// Empty patches, modes without mod tuning keys and modes without a setter never reach the store.
pub fn folium_tuning_write_reaches_store(has_mod_tuning:bool,setter_available:bool,patch:&Value)->bool{
    has_mod_tuning&&setter_available&&patch.as_object().is_some_and(|patch|!patch.is_empty())
}

pub fn folium_signature_changed(before:&Value,after:&Value)->bool{
    serde_json::to_string(before).unwrap()!=serde_json::to_string(after).unwrap()
}

pub fn folium_beat_patch_reaches_store(patch:&Value)->bool{
    patch.as_object().is_some_and(|patch|!patch.is_empty())
}
