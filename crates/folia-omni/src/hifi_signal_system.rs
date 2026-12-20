use serde_json::{Value,json};

pub const SYSTEM_DEVICE_UNKNOWN:&str="unknown";
pub const OWN_STREAM_MARK:&str=" (Folia)";
const UNITY_TOLERANCE:f64=1e-4;
fn positive(value:Option<&Value>)->Option<f64>{value.and_then(Value::as_f64).filter(|number|number.is_finite()&&*number>0.0)}
fn is_unity(value:f64)->bool{value.is_finite()&&(value-1.0).abs()<=UNITY_TOLERANCE}
fn percent_text(values:&[f64])->String{let mut out=Vec::new();for value in values.iter().filter(|value|value.is_finite()).map(|value|format!("{}%",(value*100.0).round()as i64)){if !out.contains(&value){out.push(value)}}out.join(" / ")}
pub fn is_system_device_unknown(report:&Value)->bool{report.get("checks").and_then(Value::as_array).is_some_and(|checks|checks.iter().any(|check|check.get("id").and_then(Value::as_str)==Some("rate")&&check.get("detail").and_then(Value::as_str)==Some(SYSTEM_DEVICE_UNKNOWN)))}
pub fn lists_own_stream(detail:Option<&str>)->bool{detail.is_some_and(|detail|detail.split(", ").any(|name|name.ends_with(OWN_STREAM_MARK)))}
fn pipewire_format_width(format:Option<&str>)->Option<f64>{
    let format=format?.trim();let bytes=format.as_bytes();if bytes.len()<2||!matches!(bytes[0],b'S'|b's'|b'U'|b'u'|b'F'|b'f'){return None}
    let digits=format[1..].chars().take_while(char::is_ascii_digit).collect::<String>();let width=digits.parse::<f64>().ok()?;
    if !matches!(width as u32,8|16|24|32|64){return None}
    let rest=&format[1+digits.len()..];
    if rest.is_empty()||rest.starts_with('_')||rest.to_ascii_uppercase().starts_with("LE")||rest.to_ascii_uppercase().starts_with("BE")||rest.to_ascii_uppercase().starts_with('P'){Some(width)}else{None}
}
fn format_of_pipewire(format:&Value)->Value{json!({"sampleRate":positive(format.get("rate")),"bitDepth":pipewire_format_width(format.get("format").and_then(Value::as_str)),"sampleFormat":format.get("format").cloned().unwrap_or(Value::Null),"channels":positive(format.get("channels")),"dsdRate":null})}
fn finite(value:Option<&Value>)->Option<f64>{value.and_then(Value::as_f64).filter(|number|number.is_finite())}
fn stream_volume_check(volume:Option<&Value>)->Value{
    let Some(volume)=volume.filter(|v|v.is_object())else{return Value::Null};
    let base=finite(volume.get("volume")).into_iter().collect::<Vec<_>>();
    let channels=volume.get("channelVolumes").and_then(Value::as_array).cloned().unwrap_or_default().iter().filter_map(Value::as_f64).collect::<Vec<_>>();
    let soft=volume.get("softVolumes").and_then(Value::as_array).cloned().unwrap_or_default().iter().filter_map(Value::as_f64).collect::<Vec<_>>();
    let values=base.iter().chain(&channels).chain(&soft).copied().collect::<Vec<_>>();
    let muted=volume.get("mute").and_then(Value::as_bool)==Some(true)||volume.get("softMute").and_then(Value::as_bool)==Some(true);
    let ok=!muted&&values.iter().copied().all(is_unity);
    let multiplier=volume.get("volume").and_then(Value::as_f64).unwrap_or(1.0);
    let effective=channels.iter().map(|channel|channel*multiplier).collect::<Vec<_>>();
    let shown=[effective,soft,values.clone()].into_iter().find(|list|list.iter().any(|value|!is_unity(*value))).unwrap_or(values);
    json!({"id":"streamVolume","ok":ok,"detail":if ok{Value::Null}else if muted{json!("0%")}else{json!(percent_text(&shown))}})
}
fn device_volume_check(volume:Option<&Value>)->Value{
    let Some(volume)=volume.filter(|v|v.is_object())else{return Value::Null};
    let Some(soft_values)=volume.get("softVolumes").filter(|v|v.is_array())else{return Value::Null};
    let soft=soft_values.as_array().unwrap().iter().filter_map(Value::as_f64).collect::<Vec<_>>();
    let muted=volume.get("softMute").and_then(Value::as_bool)==Some(true);
    let ok=!muted&&soft.iter().copied().all(is_unity);
    json!({"id":"deviceVolume","ok":ok,"detail":if ok{Value::Null}else if muted{json!("0%")}else{json!(percent_text(&soft))}})
}
fn filter_name(filter:&Value)->String{filter.get("description").and_then(Value::as_str).filter(|x|!x.is_empty()).or_else(||filter.get("name").and_then(Value::as_str)).unwrap_or("").to_owned()}
fn filters_check(probe:&Value)->Value{let filters=probe.get("filters").and_then(Value::as_array).cloned().unwrap_or_default();json!({"id":"filters","ok":filters.is_empty(),"detail":if filters.is_empty(){Value::Null}else{json!(filters.iter().map(filter_name).collect::<Vec<_>>().join(", "))}})}
fn is_stale_probe(out:&Value,probe:&Value)->bool{
    let rate=positive(probe.pointer("/stream/format/rate"));let channels=positive(probe.pointer("/stream/format/channels"));
    (rate.is_some()&&rate!=positive(out.get("samplerate")))||(channels.is_some()&&channels!=positive(out.get("channelCount")))
}
fn push_check(checks:&mut Vec<Value>,check:Value){if !check.is_null(){checks.push(check)}}
fn build_unknown_device_findings(probe:&Value)->Value{
    let mut checks=vec![json!({"id":"rate","ok":false,"detail":SYSTEM_DEVICE_UNKNOWN}),filters_check(probe)];
    let stream_volume=stream_volume_check(probe.pointer("/stream/volume"));push_check(&mut checks,stream_volume.clone());
    let mut conversions=vec!["filter"];if stream_volume.get("ok").and_then(Value::as_bool)==Some(false){conversions.push("volume")}
    let filters=probe.get("filters").and_then(Value::as_array).cloned().unwrap_or_default();
    json!({"stage":{"id":"system","conversions":conversions,"format":null,"detail":filters.last().map(filter_name)},"report":{"backend":"pipewire","checks":checks,"deviceName":null,"deviceRate":null,"deviceFormat":null,"allowedRates":probe.pointer("/graph/allowedRates").cloned().unwrap_or(Value::Null),"forceRate":positive(probe.pointer("/graph/forceRate"))},"ratePasses":false})
}
pub fn build_system_findings(out:&Value,probe:&Value)->Value{
    if is_stale_probe(out,probe){return Value::Null}
    let device=probe.get("device");
    if device.is_none()||device==Some(&Value::Null){
        return if probe.get("filters").and_then(Value::as_array).is_some_and(|filters|!filters.is_empty()){build_unknown_device_findings(probe)}else{Value::Null};
    }
    let device=device.unwrap();
    let device_rate=positive(device.pointer("/format/rate"));let device_channels=positive(device.pointer("/format/channels"));
    let out_rate=positive(out.get("samplerate"));let out_channels=positive(out.get("channelCount"));
    let rate_passes=device_rate.is_some()&&device_rate==out_rate;
    let mut checks=vec![json!({"id":"rate","ok":rate_passes,"detail":if rate_passes{Value::Null}else{json!(format!("{} → {}",out_rate.map(|x|x.to_string()).unwrap_or_default(),device_rate.map(|x|x.to_string()).unwrap_or_else(||"?".into())))}}),filters_check(probe)];
    let stream_volume=stream_volume_check(probe.pointer("/stream/volume"));push_check(&mut checks,stream_volume.clone());
    let device_volume=device_volume_check(device.get("volume"));push_check(&mut checks,device_volume.clone());
    let others=probe.get("otherStreams").and_then(Value::as_array).cloned().unwrap_or_default();
    checks.push(json!({"id":"otherStreams","ok":others.is_empty(),"detail":if others.is_empty(){Value::Null}else{json!(others.iter().map(|stream|{let name=stream.get("name").and_then(Value::as_str).unwrap_or("");if stream.get("own").and_then(Value::as_bool)==Some(true){format!("{name}{OWN_STREAM_MARK}")}else{name.to_owned()}}).collect::<Vec<_>>().join(", "))}}));
    let channels_pass=device_channels.is_none()||device_channels==out_channels;
    if device_channels.is_some(){checks.push(json!({"id":"channels","ok":channels_pass,"detail":if channels_pass{Value::Null}else{json!(format!("{} → {}",out_channels.map(|x|x.to_string()).unwrap_or_default(),device_channels.map(|x|x.to_string()).unwrap_or_default()))}}))}
    let mut conversions=Vec::new();
    if !rate_passes&&device_rate.is_some(){conversions.push("resample")}
    if !channels_pass{conversions.push("channels")}
    if probe.get("filters").and_then(Value::as_array).is_some_and(|filters|!filters.is_empty()){conversions.push("filter")}
    if stream_volume.get("ok").and_then(Value::as_bool)==Some(false)||device_volume.get("ok").and_then(Value::as_bool)==Some(false){conversions.push("volume")}
    let name=device.get("description").and_then(Value::as_str).filter(|x|!x.is_empty()).or_else(||device.get("name").and_then(Value::as_str)).unwrap_or("");
    json!({"stage":{"id":"system","conversions":conversions,"format":format_of_pipewire(device.get("format").unwrap_or(&Value::Null)),"detail":name},"report":{"backend":"pipewire","checks":checks,"deviceName":name,"deviceRate":device_rate,"deviceFormat":device.pointer("/format/format").cloned().unwrap_or(Value::Null),"allowedRates":probe.pointer("/graph/allowedRates").cloned().unwrap_or(Value::Null),"forceRate":positive(probe.pointer("/graph/forceRate"))},"ratePasses":rate_passes})
}
