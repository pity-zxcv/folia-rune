use serde_json::Value;

pub const CANCELLED_LOAD_DETAILS:[&str;2]=["superseded","stopped"];
pub const RUNTIME_FAILURE_CODES:[&str;3]=["MPV_NOT_FOUND","MPV_SPAWN_FAILED","MPV_TOO_OLD"];

pub fn is_load_result(value:&Value)->bool{value.get("ok").is_some_and(Value::is_boolean)}
pub fn is_hifi_load_cancelled(result:&Value)->bool{result.get("ok").and_then(Value::as_bool)==Some(false)&&result.get("detail").and_then(Value::as_str).is_some_and(|detail|CANCELLED_LOAD_DETAILS.contains(&detail))}
fn field_equal(a:&Value,b:&Value,key:&str)->bool{
    let av=a.get(key);let bv=b.get(key);
    if key=="volume"&&a.get("softwareVolume").and_then(Value::as_bool)!=Some(true)&&b.get("softwareVolume").and_then(Value::as_bool)!=Some(true){return true}
    match(av,bv){(None,None)=>true,(Some(x),Some(y))=>x==y,_=>false}
}
pub fn is_same_engine_config(a:&Value,b:&Value)->bool{
    use std::collections::BTreeSet;
    let mut keys=BTreeSet::new();
    if let Some(object)=a.as_object(){keys.extend(object.keys().cloned())}
    if let Some(object)=b.as_object(){keys.extend(object.keys().cloned())}
    keys.iter().all(|key|field_equal(a,b,key))
}
pub fn is_pipewire_output_driver(ao:Option<&str>)->bool{matches!(ao.unwrap_or("").trim().to_lowercase().as_str(),"pipewire"|"pulse")}
pub fn is_output_probe(value:&Value)->bool{
    value.get("backend").and_then(Value::as_str)==Some("pipewire")
        && value.pointer("/stream/format").is_some_and(Value::is_object)
        && value.pointer("/graph/allowedRates").is_some_and(Value::is_array)
        && value.get("filters").is_some_and(Value::is_array)
        && value.get("otherStreams").is_some_and(Value::is_array)
        && (value.get("device").is_some_and(Value::is_null)||value.pointer("/device/format").is_some_and(Value::is_object))
}
fn strip_at(value:&Value)->Value{
    let mut object=value.as_object().cloned().unwrap_or_default();object.insert("at".into(),Value::from(0));Value::Object(object)
}
pub fn is_same_output_probe(a:&Value,b:&Value)->bool{
    if a.is_null()||b.is_null(){return a.is_null()&&b.is_null()}
    strip_at(a)==strip_at(b)
}
pub fn output_probe_log_fields(probe:&Value)->Value{
    if probe.is_null(){return Value::Null}
    serde_json::json!({
        "streamRate":probe.pointer("/stream/format/rate").cloned().unwrap_or(Value::Null),
        "device":probe.pointer("/device/name").cloned().unwrap_or(Value::Null),
        "deviceRate":probe.pointer("/device/format/rate").cloned().unwrap_or(Value::Null),
        "allowedRates":probe.pointer("/graph/allowedRates").cloned().unwrap_or(Value::Null),
        "filters":probe.get("filters").and_then(Value::as_array).map(|filters|filters.iter().map(|filter|filter.get("name").cloned().unwrap_or(Value::Null)).collect::<Vec<_>>()).unwrap_or_default(),
        "otherStreams":probe.get("otherStreams").and_then(Value::as_array).map(|streams|streams.iter().map(|stream|{let name=stream.get("name").and_then(Value::as_str).unwrap_or("");if stream.get("own").and_then(Value::as_bool)==Some(true){serde_json::json!(format!("{name} (own)"))}else{serde_json::json!(name)}}).collect::<Vec<_>>()).unwrap_or_default(),
    })
}
