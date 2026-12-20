use folia_omni::{format_badge_format,format_bit_depth,format_channels,format_dsd_rate,format_sample_depth,format_sample_rate,format_stage_format,is_conversion_lossless,is_value_preserving_path,signal_path_tone,verdict_key,verdict_tone};
use serde_json::Value;
fn tr(key:&str,params:Value)->String{format!("{}|{}",key,serde_json::to_string(&params).unwrap())}
fn optnum(v:&Value)->Option<f64>{if v.is_null(){None}else{v.as_f64()}}
#[test]
fn hifi_signal_formatting_matches_upstream_fixture(){
 let f:Value=serde_json::from_str(include_str!("fixtures/hifi-format-fixture.json")).unwrap();
 for row in f["formatCases"].as_array().unwrap(){
  let inputs=row["inputs"].as_array().unwrap();let outs=row["out"].as_array().unwrap();
  for(input,want)in inputs.iter().zip(outs){
   let got=match row["kind"].as_str().unwrap(){
    "rate"=>format_sample_rate(optnum(input),&tr),"dsd"=>format_dsd_rate(optnum(input),&tr),"bits"=>format_bit_depth(optnum(input),&tr),"channels"=>format_channels(optnum(input),&tr),"depth"=>format_sample_depth(input,&tr),_=>unreachable!()};
   assert_eq!(got.map(Value::String).unwrap_or(Value::Null),*want,"{} {input}",row["kind"])
  }
 }
 for row in f["rows"].as_array().unwrap(){
  let path=&row["path"];
  assert_eq!(format_badge_format(path,&tr).map(Value::String).unwrap_or(Value::Null),row["badge"]);
  assert_eq!(signal_path_tone(path),row["tone"].as_str().unwrap());assert_eq!(is_value_preserving_path(path),row["valuePreserving"].as_bool().unwrap());
  assert_eq!(verdict_tone(path["verdict"].as_str().unwrap()),row["verdictTone"].as_str().unwrap());
  assert_eq!(format!("hifi.signal.verdictShort.{}|{{}}",verdict_key(path["verdict"].as_str().unwrap())),row["verdictLabel"].as_str().unwrap());
  assert_eq!(format!("hifi.signal.verdict.{}|{{}}",verdict_key(path["verdict"].as_str().unwrap())),row["verdictTitle"].as_str().unwrap());
  let stage_formats=path["stages"].as_array().unwrap().iter().map(|stage|format_stage_format(stage,&tr).map(Value::String).unwrap_or(Value::Null)).collect::<Vec<_>>();
  assert_eq!(stage_formats,row["stageFormats"].as_array().unwrap().iter().cloned().collect::<Vec<_>>());
 }
 for row in f["lossless"].as_array().unwrap(){assert_eq!(is_conversion_lossless(row["conversion"].as_str().unwrap()),row["out"].as_bool().unwrap())}
}
