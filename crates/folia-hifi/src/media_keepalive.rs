use serde_json::Value;

pub const KEEP_ALIVE_ATTRIBUTE:&str="data-hifi-media-session-keep-alive";
pub const SILENCE_SAMPLE_RATE:u32=44_100;
pub const SILENCE_SECONDS:f64=6.0;
pub const OUTPUT_PROBE_SETTLE_MS:u64=1500;
pub const OUTPUT_PROBE_PANEL_INTERVAL_MS:u64=2000;

/// The silent 44-byte-header WAV used only to keep a system media session registered. Samples are zero bytes.
pub fn build_silent_wav(seconds:f64,sample_rate:u32)->Vec<u8>{
    let data_bytes=(seconds*sample_rate as f64).round() as u32*2;
    let mut out=vec![0u8;44+data_bytes as usize];
    fn ascii(out:&mut [u8],offset:usize,text:&str){out[offset..offset+text.len()].copy_from_slice(text.as_bytes())}
    fn u16le(out:&mut [u8],offset:usize,value:u16){out[offset..offset+2].copy_from_slice(&value.to_le_bytes())}
    fn u32le(out:&mut [u8],offset:usize,value:u32){out[offset..offset+4].copy_from_slice(&value.to_le_bytes())}
    ascii(&mut out,0,"RIFF");u32le(&mut out,4,36+data_bytes);ascii(&mut out,8,"WAVE");ascii(&mut out,12,"fmt ");
    u32le(&mut out,16,16);u16le(&mut out,20,1);u16le(&mut out,22,1);u32le(&mut out,24,sample_rate);u32le(&mut out,28,sample_rate*2);
    u16le(&mut out,32,2);u16le(&mut out,34,16);ascii(&mut out,36,"data");u32le(&mut out,40,data_bytes);
    out
}

pub fn is_exclusive_hifi_output(platform:Option<&str>,exclusive:bool,audio_device:&str)->bool{
    (matches!(platform,Some("win32"|"darwin"))&&exclusive)||audio_device.to_ascii_lowercase().starts_with("alsa/hw:")
}

pub fn keep_alive_action(route:&str,engine_playing:bool,exclusive_output:bool,main_process_media_controls:bool)->&'static str{
    if route!="hifi"||exclusive_output||main_process_media_controls{return "remove"}
    if engine_playing{"play"}else{"pause"}
}

fn pipewire_driver(ao:Option<&str>)->bool{matches!(ao,Some("pipewire"|"pulse"))}

pub fn should_probe_output(platform:Option<&str>,is_hifi_route:bool,track_key:Option<&str>,engine_track_key:Option<&str>,status:Option<&str>,ao:Option<&str>)->bool{
    platform==Some("linux")&&is_hifi_route&&track_key.is_some()&&engine_track_key==track_key&&status==Some("playing")&&pipewire_driver(ao)
}

pub fn audio_out_params_key(params:&Value)->Option<String>{
    if params.is_null(){return None}
    Some(format!("{}/{}/{}/{}",params["samplerate"].as_f64().unwrap_or(0.0),params["format"].as_str().unwrap_or(""),params["channelCount"].as_f64().unwrap_or(0.0),params["channels"].as_str().unwrap_or("")))
}
