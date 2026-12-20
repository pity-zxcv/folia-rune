use folia_mods::{FoliumTuningKeyOwners, merge_folium_tunings, validate_folium_tuning};
use serde_json::{Value,json};

#[test]
fn tuning_validation_ownership_and_merge_match_upstream_fixture(){
 let fixture:Value=serde_json::from_str(include_str!("fixtures/tunings-registry-fixture.json")).unwrap();
 let tunables=json!({"speed":{"min":0.5,"max":2,"identity":1},"size":{"min":0,"max":10,"identity":5}});
 let input=json!([
  {"key":"speed","type":"number","min":0.8,"max":3,"defaultValue":1.4,"label":{}},
  {"key":"size","type":"number","min":-1,"max":4,"defaultValue":99,"label":{}},
  {"key":"other","type":"number","label":{}},
  {"key":"speedText","type":"text","label":{}}
 ]);
 let mut owners=FoliumTuningKeyOwners::default();let mut issues=Vec::new();
 assert_eq!(validate_folium_tuning("m:bad","none",&json!([{"key":"speed","type":"number"}]),None,&owners,|w,m|issues.push((w.to_string(),m.to_string()))).unwrap_err(),fixture["badTarget"]["error"]);
 issues.clear();
 let settings=validate_folium_tuning("m:one","mode",&input,Some(&tunables),&owners,|w,m|issues.push((w.to_string(),m.to_string()))).unwrap();
 assert_eq!(json!(settings),fixture["firstStored"]);
 let expected1=fixture["issues1"].as_array().unwrap().iter().map(|row|(row[1].as_str().unwrap().to_string(),row[2].as_str().unwrap().to_string())).collect::<Vec<_>>();
 assert_eq!(issues,expected1);
 owners.claim_keys("mode","m:one",&["speed".into(),"size".into()]);
 issues.clear();
 assert_eq!(validate_folium_tuning("n:two","mode",&json!([{"key":"speed","type":"number","label":{}},{"key":"size","type":"number","label":{}}]),Some(&tunables),&owners,|w,m|issues.push((w.to_string(),m.to_string()))).unwrap_err(),fixture["conflict"]["error"]);
 let expected2=fixture["issues2"].as_array().unwrap()[2..].iter().map(|row|(row[1].as_str().unwrap().to_string(),row[2].as_str().unwrap().to_string())).collect::<Vec<_>>();
 assert_eq!(issues,expected2);
 let entry=json!({"def":{"target":"mode","settings":settings}});
 let merged=merge_folium_tunings(&[entry],"mode",|_|json!({"speed":1.4,"size":4}));
 assert_eq!(merged,fixture["initialMerged"]);
 owners.release_keys("mode","m:one");
 assert_eq!(owners.owner("mode","speed"),None);
 assert_eq!(merge_folium_tunings(&[],"mode",|_|json!({})),fixture["afterRemove"]);
}
