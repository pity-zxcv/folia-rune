use serde_json::{Value,json};

fn positive(value:Option<&Value>)->Option<f64>{value.and_then(Value::as_f64).filter(|number|number.is_finite()&&*number>0.0)}
fn nonempty(value:Option<&Value>)->Option<String>{value.and_then(Value::as_str).map(str::trim).filter(|text|!text.is_empty()).map(str::to_owned)}
fn normalize_dsd_rate(rate:Option<f64>)->Option<f64>{
    const DSD64:f64=2_822_400.0;
    let rate=rate?;
    if rate>=DSD64/2.0{Some(rate)}else if rate*8.0>=DSD64/2.0{Some(rate*8.0)}else{None}
}
fn lossless(key:&str)->Option<bool>{match key{"flac"|"alac"|"wav"|"wave"|"aif"|"aiff"|"ape"|"wv"|"tta"|"dsf"|"dff"=>Some(true),"mp3"|"mpeg"|"aac"|"ogg"|"oga"|"opus"|"wma"|"mpc"=>Some(false),_=>None}}
fn codec(key:&str)->Option<&'static str>{match key{"flac"=>Some("FLAC"),"alac"=>Some("ALAC"),"wav"|"wave"|"aif"|"aiff"=>Some("PCM"),"ape"=>Some("Monkey's Audio"),"wv"=>Some("WavPack"),"tta"=>Some("TTA"),"dsf"|"dff"=>Some("DSD"),"mp3"|"mpeg"=>Some("MPEG 1 Layer 3"),"aac"=>Some("AAC"),"opus"=>Some("Opus"),_=>None}}
fn format_key(suffix:Option<&Value>,content_type:Option<&Value>)->Option<String>{
    if let Some(suffix)=nonempty(suffix){return Some(suffix.to_lowercase().trim_start_matches('.').to_owned())}
    let subtype=nonempty(content_type)?.to_lowercase().split(';').next()?.split('/').nth(1)?.trim().to_owned();
    let key=subtype.strip_prefix("x-").unwrap_or(&subtype).to_owned();
    Some(if key=="dsd"{"dsf".into()}else{key})
}
/// Upstream navidromeSourceSpec.
pub fn navidrome_source_spec(fields:&Value)->Value{
    let key=format_key(fields.get("suffix"),fields.get("contentType"));
    let is_dsd=key.as_deref().is_some_and(|key|matches!(key,"dsf"|"dff"));
    let sample_rate=positive(fields.get("samplingRate"));
    let bitrate_kbps=positive(fields.get("bitRate"));
    let bit_depth=positive(fields.get("bitDepth")).or(if is_dsd{Some(1.0)}else{None});
    json!({
        "origin":"navidrome",
        "codec":key.as_deref().and_then(codec),
        "container":key.as_deref(),
        "bitDepth":bit_depth,
        "sampleRate":sample_rate,
        "channels":positive(fields.get("channelCount")),
        "lossless":key.as_deref().and_then(lossless),
        "isDsd":is_dsd,
        "dsdRate":if is_dsd{normalize_dsd_rate(sample_rate)}else{None},
        "bitrate":bitrate_kbps.map(|rate|(rate*1000.0).round()),
    })
}
