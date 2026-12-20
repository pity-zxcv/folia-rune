use serde_json::{Value,json};
use crate::{build_system_findings,is_pipewire_output_driver};

fn positive(value:Option<&Value>)->Option<f64>{value.and_then(Value::as_f64).filter(|number|number.is_finite()&&*number>0.0)}
fn integer_width(base:&str)->Option<f64>{
    let bytes=base.as_bytes();if bytes.len()<2||!matches!(bytes[0],b's'|b'u'){return None}
    let digits=&base[1..];if digits.is_empty()||!digits.chars().all(|ch|ch.is_ascii_digit()){return None}
    let width=digits.parse::<f64>().ok()?;matches!(width as u32,8|16|24|32|64).then_some(width)
}
fn float_width(base:&str)->Option<f64>{match base{"float"=>Some(32.0),"double"=>Some(64.0),_=>None}}
fn parse_sample_format(format:&str)->( &'static str,String,Option<f64>){
    let name=format.trim().to_lowercase();
    if name.starts_with("spdif"){return ("spdif",name,None)}
    let stem=name.strip_suffix('p').filter(|stem|integer_width(stem).is_some()||float_width(stem).is_some()).unwrap_or(&name);
    if let Some(width)=integer_width(stem){return ("int",stem.to_owned(),Some(width))}
    if let Some(width)=float_width(stem){return ("float",stem.to_owned(),Some(width))}
    ("other",stem.to_owned(),None)
}
fn format_of_params(params:&Value,dsd_rate:Option<f64>)->Value{json!({"sampleRate":positive(params.get("samplerate")),"bitDepth":parse_sample_format(params.get("format").and_then(Value::as_str).unwrap_or("")).2,"sampleFormat":params.get("format").cloned().unwrap_or(Value::Null),"channels":positive(params.get("channelCount")),"dsdRate":dsd_rate})}
fn stage_status(conversions:&[&str])->&'static str{if conversions.iter().any(|conversion|*conversion!="dop"){"converted"}else{"passthrough"}}
fn is_dsd_source(spec:&Value,state:&Value)->bool{spec.get("isDsd").and_then(Value::as_bool)==Some(true)||state.pointer("/track/codec").and_then(Value::as_str).is_some_and(|codec|codec.to_ascii_lowercase().starts_with("dsd"))}
fn dsd_rate_of(spec:&Value,state:&Value)->Option<f64>{positive(spec.get("dsdRate")).or_else(||positive(state.pointer("/track/demuxSamplerate")).map(|rate|rate*8.0))}
fn is_dop_output(input:&Value,out:&Value,spdif:Option<&str>,dsd_rate:Option<f64>)->bool{
    let out_format=out.get("format").and_then(Value::as_str).unwrap_or("").to_lowercase();
    if out_format.contains("dsd")||out_format.contains("dop")||out_format.contains("spdif"){return true}
    if spdif!=Some("dsd")||input.is_null(){return false}
    if parse_sample_format(input.get("format").and_then(Value::as_str).unwrap_or("")).0=="float"{return false}
    if input.get("samplerate")!=out.get("samplerate"){return false}
    let parsed=parse_sample_format(out_format.as_str());
    if parsed.0!="int"||parsed.2.is_none_or(|width|width<24.0){return false}
    let rate=out.get("samplerate").and_then(Value::as_f64).unwrap_or(f64::NAN);
    match dsd_rate{None=>[176400.0,352800.0,705600.0,1411200.0,192000.0,384000.0,768000.0,1536000.0].contains(&rate),Some(dsd_rate)=>rate*16.0==dsd_rate}
}
fn is_lossless_format_change(input:&Value,out:&Value,spec:&Value)->bool{
    let from=parse_sample_format(input.get("format").and_then(Value::as_str).unwrap_or(""));let to=parse_sample_format(out.get("format").and_then(Value::as_str).unwrap_or(""));
    if from.1==to.1{return true}
    if from.0!="int"||to.0!="int"{return false}
    let (Some(from_width),Some(to_width))=(from.2,to.2)else{return false};
    let source_bits=if spec.get("isDsd").and_then(Value::as_bool)!=Some(true){positive(spec.get("bitDepth"))}else{None};
    let effective=source_bits.filter(|bits|*bits<=from_width).unwrap_or(from_width);
    to_width>=effective
}
fn is_float_to_s32(input:&Value,out:&Value)->bool{parse_sample_format(input.get("format").and_then(Value::as_str).unwrap_or("")).1=="float"&&parse_sample_format(out.get("format").and_then(Value::as_str).unwrap_or("")).1=="s32"}
fn is_exact_to_float(input:&Value,out:&Value,spec:&Value)->bool{
    let from=parse_sample_format(input.get("format").and_then(Value::as_str).unwrap_or(""));let to=parse_sample_format(out.get("format").and_then(Value::as_str).unwrap_or(""));
    let exact_bits=match (to.0,to.2){("float",Some(32.0))=>24.0,("float",Some(64.0))=>53.0,_=>return false};
    let Some(from_width)=from.2 else{return false};
    if from.0=="float"{return to.2.is_some_and(|width|width>from_width)}
    if from.0!="int"{return false}
    let source_bits=if spec.get("isDsd").and_then(Value::as_bool)!=Some(true){positive(spec.get("bitDepth"))}else{None};
    source_bits.filter(|bits|*bits<=from_width).unwrap_or(from_width)<=exact_bits
}
fn is_shared_output(ao:Option<&str>,device:Option<&str>,exclusive:bool)->bool{
    let driver=ao.unwrap_or("").trim().to_lowercase();
    if driver=="alsa"{return !device.unwrap_or("").to_ascii_lowercase().starts_with("hw:")&&!device.unwrap_or("").to_ascii_lowercase().starts_with("alsa/hw:")}
    if driver=="coreaudio_exclusive"{return false}
    if driver.is_empty()||matches!(driver.as_str(),"wasapi"|"coreaudio"){return !exclusive}
    true
}
fn app_volume_percent(mpv_volume:f64)->i64{(((mpv_volume/100.0).powi(3))*100.0).round()as i64}
fn output_detail(ao:Option<&str>,device:Option<&str>)->Value{
    match(ao,device){
        (None,device)=>device.map_or(Value::Null,|device|json!(device)),
        (Some(ao),None)|(Some(ao),Some("auto"))=>json!(ao),
        (Some(ao),Some(device))=>json!(if device.starts_with(&format!("{ao}/")){device.to_owned()}else{format!("{ao} {device}")}),
    }
}
fn stage(id:&str,status:&str,conversions:Vec<&str>,format:Value,detail:Value)->Value{json!({"id":id,"status":status,"conversions":conversions,"format":format,"detail":detail})}
pub fn build_signal_path(source_spec:&Value,mpv_state:&Value,settings:&Value,probe:&Value)->Value{
    let source_format=if source_spec.is_null(){Value::Null}else{json!({"sampleRate":source_spec.get("sampleRate").cloned().unwrap_or(Value::Null),"bitDepth":source_spec.get("bitDepth").cloned().unwrap_or(Value::Null),"sampleFormat":source_spec.get("codec").cloned().unwrap_or(Value::Null),"channels":source_spec.get("channels").cloned().unwrap_or(Value::Null),"dsdRate":source_spec.get("dsdRate").cloned().unwrap_or(Value::Null)})};
    let source_stage=stage("source",if source_spec.is_null(){"unknown"}else{"passthrough"},vec![],source_format,source_spec.get("codec").or_else(||source_spec.get("container")).cloned().unwrap_or(Value::Null));
    if mpv_state.is_null(){
        return json!({"verdict":"unknown","stages":[source_stage,stage("transport","unknown",vec![],Value::Null,Value::Null),stage("decode","unknown",vec![],Value::Null,Value::Null),stage("process","unknown",vec![],Value::Null,Value::Null),stage("output","unknown",vec![],Value::Null,Value::Null)],"conversions":[],"output":{"ao":null,"device":null,"exclusive":settings.get("exclusive").cloned().unwrap_or(Value::Null)},"system":null})
    }
    let input=mpv_state.get("audioParams").cloned().unwrap_or(Value::Null);let out=mpv_state.get("audioOutParams").cloned().unwrap_or(Value::Null);
    let dsd=is_dsd_source(source_spec,mpv_state);let dsd_rate=if dsd{dsd_rate_of(source_spec,mpv_state)}else{None};
    let spdif=mpv_state.get("spdif").and_then(Value::as_str).or(if settings.get("dsdMode").and_then(Value::as_str)==Some("dop"){Some("dsd")}else{None});
    let dop=dsd&&!out.is_null()&&is_dop_output(&input,&out,spdif,dsd_rate);
    let transport_stage=stage("transport",if mpv_state.get("sourceKind").is_some_and(|x|!x.is_null()){"passthrough"}else{"unknown"},vec![],Value::Null,if mpv_state.get("sourceKind").and_then(Value::as_str)==Some("navidrome"){json!("format=raw")}else{Value::Null});
    let decode_conversions:Vec<&str>=if dsd&&!dop&&!input.is_null(){vec!["dsd-to-pcm"]}else{vec![]};
    let decode_stage=stage("decode",if input.is_null(){"unknown"}else{stage_status(&decode_conversions)},decode_conversions.clone(),if input.is_null(){Value::Null}else{format_of_params(&input,if dop{dsd_rate}else{None})},mpv_state.pointer("/track/decoder").or_else(||mpv_state.pointer("/track/codec")).cloned().unwrap_or(Value::Null));
    let volume=mpv_state.get("volume").and_then(Value::as_f64).unwrap_or(f64::NAN);
    let volume_applied=!dop&&(settings.get("softwareVolume").and_then(Value::as_bool)==Some(true)||(volume.is_finite()&&volume!=100.0));
    let process_conversions=if volume_applied{vec!["volume"]}else{vec![]};
    let process_stage=stage("process",if volume_applied{"converted"}else{"bypassed"},process_conversions.clone(),Value::Null,if volume_applied{json!(format!("{}%",app_volume_percent(volume)))}else{Value::Null});
    let mut output_conversions=Vec::new();
    let shared=!out.is_null()&&is_shared_output(mpv_state.get("currentAo").and_then(Value::as_str),mpv_state.get("audioDevice").and_then(Value::as_str),mpv_state.get("exclusive").and_then(Value::as_bool)==Some(true));
    if !out.is_null()&&dop{output_conversions.push("dop")}else if !out.is_null()&&!input.is_null(){
        if input.get("samplerate")!=out.get("samplerate"){output_conversions.push("resample")}
        if input.get("channelCount")!=out.get("channelCount"){output_conversions.push("channels")}
        if !is_lossless_format_change(&input,&out,source_spec){output_conversions.push(if is_float_to_s32(&input,&out){"float-to-int"}else if is_exact_to_float(&input,&out,source_spec){"to-float"}else{"format"})}
    }
    let system=if !out.is_null()&&!input.is_null()&&!dop&&!probe.is_null()&&is_pipewire_output_driver(mpv_state.get("currentAo").and_then(Value::as_str)){build_system_findings(&out,probe)}else{Value::Null};
    if shared&&!dop&&system.is_null(){output_conversions.push("shared-mixer")}
    let output_stage=stage("output",if !out.is_null()&&(!input.is_null()||dop){stage_status(&output_conversions)}else{"unknown"},output_conversions.clone(),if out.is_null(){Value::Null}else{format_of_params(&out,if dop{dsd_rate}else{None})},output_detail(mpv_state.get("currentAo").and_then(Value::as_str),mpv_state.get("audioDevice").and_then(Value::as_str)));
    let mut mpv_conversions=decode_conversions;mpv_conversions.extend(process_conversions);mpv_conversions.extend(output_conversions);
    let system_conversions=system.pointer("/stage/conversions").and_then(Value::as_array).cloned().unwrap_or_default();
    let mut conversions=mpv_conversions.iter().map(|x|json!(x)).collect::<Vec<_>>();conversions.extend(system_conversions.clone());
    let verdict=if out.is_null()||(input.is_null()&&!dop){"unknown"}else if dop{"dop"}else if mpv_conversions.iter().any(|conversion|*conversion!="shared-mixer"){"converted"}else if !system.is_null(){if system.get("ratePasses").and_then(Value::as_bool)==Some(true){"rate-passthrough"}else{"shared-mixer"}}else if shared{"shared-mixer"}else{"bit-perfect"};
    let mut stages=vec![source_stage,transport_stage,decode_stage,process_stage,output_stage];
    if !system.is_null(){let mut system_stage=system["stage"].clone();system_stage["status"]=json!(stage_status(&system_conversions.iter().filter_map(Value::as_str).collect::<Vec<_>>()));stages.push(system_stage)}
    json!({"verdict":verdict,"stages":stages,"conversions":conversions,"output":{"ao":mpv_state.get("currentAo").cloned().unwrap_or(Value::Null),"device":mpv_state.get("audioDevice").cloned().unwrap_or(Value::Null),"exclusive":mpv_state.get("exclusive").cloned().unwrap_or(Value::Null)},"system":system.get("report").cloned().unwrap_or(Value::Null)})
}
