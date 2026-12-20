use serde_json::{Value,json};
pub fn hifi_runtime_line(runtime:&Value,translate:&impl Fn(&str,Value)->String)->Value{
    if runtime.is_null(){return json!({"text":translate("hifi.settings.runtimeChecking",json!({}))})}
    if runtime.get("available").and_then(Value::as_bool)==Some(true){
        let source=match runtime.get("source").and_then(Value::as_str){Some("manual")=>translate("hifi.settings.sourceManual",json!({})),Some("downloaded")=>translate("hifi.settings.sourceDownloaded",json!({})),Some("system")=>translate("hifi.settings.sourceSystem",json!({})),_=>String::new()};
        return json!({"tone":"ok","text":translate("hifi.settings.runtimeFound",json!({"source":source,"version":runtime.get("version").and_then(Value::as_str).unwrap_or("")}))})
    }
    if runtime.get("errorCode").and_then(Value::as_str)==Some("MPV_TOO_OLD"){return json!({"tone":"warn","text":translate("hifi.settings.runtimeTooOld",json!({"version":runtime.get("version").and_then(Value::as_str).unwrap_or("")}))})}
    json!({"tone":"warn","text":translate("hifi.settings.runtimeNotFound",json!({}))})
}
pub fn is_hifi_runtime_installing(runtime:&Value,install_progress:&Value)->bool{
    runtime.pointer("/download/installing").and_then(Value::as_bool)==Some(true)||matches!(install_progress.get("phase").and_then(Value::as_str),Some("downloading"|"verifying"|"extracting"))
}
pub fn can_offer_hifi_runtime_download(runtime:&Value,install_progress:&Value,platform:Option<&str>)->bool{
    let download=runtime.get("download");
    if platform==Some("linux")||download.and_then(|x|x.get("supported")).and_then(Value::as_bool)!=Some(true)||is_hifi_runtime_installing(runtime,install_progress){return false}
    download.and_then(|x|x.get("installedVersion")).is_none_or(Value::is_null)||download.and_then(|x|x.get("updateAvailable")).and_then(Value::as_bool)==Some(true)
}
