use serde_json::Value;
use serde_json::json;

fn or_default<'a>(display:&'a Value,key:&str,default:&'a Value)->&'a Value {
    display.get(key).filter(|value|!value.is_null()).unwrap_or(default)
}

pub fn resolve_folium_display(display:&Value)->Value {
    let show_translation=or_default(display,"showSubtitleTranslation",&Value::Bool(true))==&Value::Bool(true);
    let default_mode=Value::String(if show_translation{"translation".into()}else{"none".into()});
    let mode=or_default(display,"subtitleContentMode",&default_mode).as_str().unwrap_or("none");
    let mode=if mode=="both"{"translation"}else{mode};
    json!({
        "showText":or_default(display,"showText",&Value::Bool(true)),
        "lyricsFontScale":or_default(display,"lyricsFontScale",&json!(1)),
        "subtitleFontScale":or_default(display,"subtitleFontScale",&json!(1)),
        "subtitleOverlayOpacity":or_default(display,"subtitleOverlayOpacity",&json!(0.6)),
        "subtitleOverlayBackground":or_default(display,"subtitleOverlayBackground",&Value::Bool(true)),
        "subtitleUpcomingLyricsBlur":or_default(display,"subtitleUpcomingLyricsBlur",&Value::Bool(true)),
        "showHarmonySubtitle":or_default(display,"showHarmonySubtitle",&Value::Bool(true)),
        "harmonySubtitleBackground":or_default(display,"harmonySubtitleBackground",&Value::Bool(true)),
        "showSubtitleTranslation":show_translation,
        "hideTranslationSubtitle":or_default(display,"hideTranslationSubtitle",&Value::Bool(false)),
        "subtitleContentMode":mode,
        "isPlayerChromeHidden":or_default(display,"isPlayerChromeHidden",&Value::Bool(false)),
        "isPanelOpen":or_default(display,"isPanelOpen",&Value::Bool(false)),
        "visualizerOpacity":or_default(display,"visualizerOpacity",&json!(1)),
    })
}
