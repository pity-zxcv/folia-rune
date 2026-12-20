use folia_hifi::{KEEP_ALIVE_ATTRIBUTE,audio_out_params_key,build_silent_wav,is_exclusive_hifi_output,keep_alive_action,should_probe_output};
use serde_json::{Value,json};
#[test]
fn media_keepalive_and_probe_rules_match_upstream_fixture(){
 let f:Value=serde_json::from_str(include_str!("fixtures/hifi-keepalive-probe-fixture.json")).unwrap();
 assert_eq!(KEEP_ALIVE_ATTRIBUTE,f["wav"]["attribute"].as_str().unwrap());
 let wav=build_silent_wav(0.01,8000);assert_eq!(wav.len(),f["wav"]["length"].as_u64().unwrap() as usize);assert_eq!(wav[..44],f["wav"]["prefix"].as_array().unwrap().iter().map(|x|x.as_u64().unwrap() as u8).collect::<Vec<_>>()[..]);assert_eq!(wav.iter().filter(|x|**x!=0).count(),f["wav"]["nonzero"].as_u64().unwrap() as usize);
 for row in f["exclusive"].as_array().unwrap(){let platform=row["platform"].as_str();assert_eq!(is_exclusive_hifi_output(platform,row["exclusive"].as_bool().unwrap(),row["device"].as_str().unwrap()),row["out"].as_bool().unwrap())}
 for row in f["actions"].as_array().unwrap(){assert_eq!(keep_alive_action(row["route"].as_str().unwrap(),row["playing"].as_bool().unwrap(),row["exclusive"].as_bool().unwrap(),row["main"].as_bool().unwrap()),row["action"].as_str().unwrap())}
 for row in f["probes"].as_array().unwrap(){
  let (label,platform,route,track,engine,status,ao)=match row["label"].as_str().unwrap(){
   "yes"=>("yes",Some("linux"),true,Some("t"),Some("t"),Some("playing"),Some("pipewire")),"windows"=>("windows",Some("win32"),true,Some("t"),Some("t"),Some("playing"),Some("pipewire")),"web"=>("web",Some("linux"),false,Some("t"),Some("t"),Some("playing"),Some("pipewire")),"noTrack"=>("noTrack",Some("linux"),true,None,Some("t"),Some("playing"),Some("pipewire")),"otherTrack"=>("otherTrack",Some("linux"),true,Some("t"),Some("x"),Some("playing"),Some("pipewire")),"paused"=>("paused",Some("linux"),true,Some("t"),Some("t"),Some("paused"),Some("pipewire")),"pulse"=>("pulse",Some("linux"),true,Some("t"),Some("t"),Some("playing"),Some("pulse")),"alsa"=>("alsa",Some("linux"),true,Some("t"),Some("t"),Some("playing"),Some("alsa")),_=>("nullAo",Some("linux"),true,Some("t"),Some("t"),Some("playing"),None)};
  let _=label;assert_eq!(should_probe_output(platform,route,track,engine,status,ao),row["out"].as_bool().unwrap());
 }
 let params=json!({"samplerate":48000,"format":"f32","channelCount":2,"channels":"stereo"});assert_eq!(audio_out_params_key(&params).as_deref(),f["paramsKey"].as_str());assert_eq!(audio_out_params_key(&Value::Null),None);
}
