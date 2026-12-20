use serde_json::Value;

/// Static group/row declarations of the four settings pages whose upstream `options.ts` files are plain data.
/// `hasAvailable` marks a host-computed availability callback; evaluating that callback is host state, not part of this catalog.
pub fn settings_page_options_catalog()->Value{serde_json::from_str(include_str!("settings_pages_catalog.json")).expect("embedded settings page options catalog must be valid JSON")}
pub fn settings_page_options(page:&str)->Value{settings_page_options_catalog()["pages"].as_array().unwrap().iter().find(|entry|entry["page"]==page).cloned().unwrap_or(Value::Null)}

/// Evaluate an availability callback that the catalog marks with `hasAvailable`.
/// Returns `None` for rows with no callback. Host inputs mirror the upstream stores/preload:
/// `hifiEnabled`, `platform`, `dsdMode`, `playbackReportOffered`, `localLibraryAutoScanSupported`.
pub fn settings_option_available(page:&str,key_or_id:&str,host:&Value)->Option<bool>{
    let uses_mpv=host.get("hifiEnabled").and_then(Value::as_bool).unwrap_or(false);
    let platform=host.get("platform").and_then(Value::as_str);
    let dsd_mode=host.get("dsdMode").and_then(Value::as_str);
    match (page,key_or_id){
        ("hifi","OUTPUT")|("hifi","runtime")|("hifi","mpvPath")|("hifi","navidrome")=>Some(uses_mpv),
        ("hifi","exclusive")=>Some(platform!=Some("linux")),
        ("hifi","dsdMode")=>Some(platform==Some("win32")||dsd_mode==Some("dop")),
        ("integration","scrobble")=>Some(host.get("playbackReportOffered").and_then(Value::as_bool).unwrap_or(false)),
        ("localLibrary","WATCH")=>Some(host.get("localLibraryAutoScanSupported").and_then(Value::as_bool).unwrap_or(false)),
        _=>None,
    }
}
