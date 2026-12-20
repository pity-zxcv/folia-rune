use folia_omni::{is_hifi_load_cancelled,is_load_result,is_output_probe,is_pipewire_output_driver,is_same_engine_config,is_same_output_probe,output_probe_log_fields,CANCELLED_LOAD_DETAILS};
use serde_json::{Value,json};
fn cfg(extra:Value)->Value{let mut x=json!({"runtimePath":"x","device":"dev","ao":"pipewire","volume":80,"muted":false,"softwareVolume":false,"gapless":true,"exclusive":false,"resample":false});for(k,v)in extra.as_object().unwrap(){x[k]=v.clone()}x}
#[test]
fn hifi_engine_rules_match_upstream_fixture(){
 let f:Value=serde_json::from_str(include_str!("fixtures/hifi-rules-fixture.json")).unwrap();
 assert_eq!(CANCELLED_LOAD_DETAILS,["superseded","stopped"]);
 for row in f["loadResults"].as_array().unwrap(){
  assert_eq!(is_load_result(&row["input"]),row["isResult"].as_bool().unwrap());
  if is_load_result(&row["input"]){assert_eq!(is_hifi_load_cancelled(&row["input"]),row["cancelled"].as_bool().unwrap())}
 }
 let pairs=vec![(cfg(json!({})),cfg(json!({}))),(cfg(json!({})),cfg(json!({"volume":20}))),(cfg(json!({"softwareVolume":true})),cfg(json!({"softwareVolume":true,"volume":20}))),(cfg(json!({})),cfg(json!({"muted":true}))),(cfg(json!({})),cfg(json!({"ao":"pulse"}))),(cfg(json!({"volume":20})),cfg(json!({"volume":80,"softwareVolume":true})))];
 for((pair,want))in pairs.iter().zip(f["configs"].as_array().unwrap()){assert_eq!(is_same_engine_config(&pair.0,&pair.1),want.as_bool().unwrap())}
 for((driver,want))in [Some("pipewire"),Some("pulse"),Some(" PipeWire "),Some("wasapi"),None,None,Some("")].iter().zip(f["drivers"].as_array().unwrap()){assert_eq!(is_pipewire_output_driver(*driver),want.as_bool().unwrap())}
 let probe=json!({"backend":"pipewire","at":123,"stream":{"format":{"rate":44100}},"graph":{"allowedRates":[44100,48000]},"filters":[{"name":"f1"}],"otherStreams":[{"name":"s1","own":true},{"name":"s2","own":false}],"device":{"name":"dev","format":{"rate":48000}}});
 let probes=vec![probe.clone(),{let mut x=probe.clone();x["backend"]="alsa".into();x},{let mut x=probe.clone();x["device"]=Value::Null;x},{let mut x=probe.clone();x["stream"]=Value::Null;x},Value::Null,{let mut x=probe.clone();x["filters"]=json!({});x}];
 for(input,want)in probes.iter().zip(f["probes"].as_array().unwrap()){assert_eq!(is_output_probe(input),want.as_bool().unwrap())}
 let mut changed=probe.clone();changed["at"]=999.into();let mut device_changed=probe.clone();device_changed["device"]["name"]="x".into();
 assert_eq!(is_same_output_probe(&probe,&changed),f["sameProbe"][0].as_bool().unwrap());
 assert_eq!(is_same_output_probe(&probe,&device_changed),f["sameProbe"][1].as_bool().unwrap());
 assert_eq!(is_same_output_probe(&probe,&Value::Null),f["sameProbe"][2].as_bool().unwrap());
 assert_eq!(is_same_output_probe(&Value::Null,&Value::Null),f["sameProbe"][3].as_bool().unwrap());
 assert_eq!(output_probe_log_fields(&probe),f["probeLog"]);assert!(output_probe_log_fields(&Value::Null).is_null());
}
