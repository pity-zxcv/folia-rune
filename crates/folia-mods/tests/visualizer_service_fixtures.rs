use folia_mods::{FoliumVisualizerWriteLimits, VisualizerWriteStatus, validate_animation_intensity, validate_background_id, validate_beat_effects_patch, validate_render_quality_patch, validate_tuning_patch, validate_visualizer_mode_id, visualizer_write_with};
use serde_json::{Value,json};

fn normalize_numbers(value: &Value) -> Value {
    match value {
        Value::Number(number) => number.as_f64().map(Value::from).unwrap_or_else(|| value.clone()),
        Value::Array(items) => Value::Array(items.iter().map(normalize_numbers).collect()),
        Value::Object(object) => Value::Object(object.iter().map(|(key, value)| (key.clone(), normalize_numbers(value))).collect()),
        _ => value.clone(),
    }
}

#[test]
fn visualizer_validation_and_write_rules_match_upstream_fixture(){
 let fixture:Value=serde_json::from_str(include_str!("fixtures/visualizer-service-fixture.json")).unwrap();
 assert_eq!(validate_render_quality_patch(&json!({"scale":1.5,"antialias":"off","drop":1})),Ok(json!({"scale":1.5,"antialias":"off"})));
 assert_eq!(validate_render_quality_patch(&json!({"scale":1.25})).unwrap_err(),fixture["qualityBad"]["error"]);
 assert_eq!(validate_render_quality_patch(&json!({"antialias":"x"})).unwrap_err(),fixture["qualityBadAnti"]["error"]);
 let keys=json!({"gain":{"type":"number","min":0,"max":10,"step":0.5},"free":{"type":"number","min":-2,"max":2,"step":null},"on":{"type":"boolean"},"choice":{"type":"choice","options":["a","b"]}});
 let current=json!({"gain":2,"free":0,"on":true,"choice":"a"});
 let (checked,ignored)=validate_tuning_patch(&keys,&current,&json!({"gain":8.76,"free":9,"on":false,"choice":"b","unknown":1})).unwrap();
 assert_eq!(normalize_numbers(&checked),normalize_numbers(&fixture["calls"][1][1]));
 assert_eq!(ignored,fixture["tuning"]["value"]["ignored"].as_array().unwrap().iter().map(|x|x.as_str().unwrap().to_string()).collect::<Vec<_>>());
 assert_eq!(validate_tuning_patch(&keys,&current,&json!({"gain":null})).unwrap_err(),fixture["tuningBadNumber"]["error"]);
 assert_eq!(validate_tuning_patch(&keys,&current,&json!({"on":1})).unwrap_err(),fixture["tuningBadBool"]["error"]);
 assert_eq!(validate_tuning_patch(&keys,&current,&json!({"choice":"c"})).unwrap_err(),fixture["tuningBadChoice"]["error"]);
 assert_eq!(validate_visualizer_mode_id("x",false).unwrap_err(),fixture["tuningBadMode"]["error"]);
 assert_eq!(validate_visualizer_mode_id("x",false).unwrap_err(),fixture["modeBad"]["error"]);
 let (beat,ignored)=validate_beat_effects_patch(&json!({"pulse":{"on":false,"strength":9,"parts":{"kick":-1,"snare":0.5,"other":2}},"other":{"on":true}}),|id|if id=="pulse"{Some(vec!["kick".into(),"snare".into()])}else{None}).unwrap();
 assert_eq!(normalize_numbers(&beat),normalize_numbers(&fixture["calls"][2][1]));
 assert_eq!(ignored,vec!["pulse:other","other"]);
 assert_eq!(validate_beat_effects_patch(&json!({"pulse":1}),|id|if id=="pulse"{Some(vec![])}else{None}).unwrap_err(),fixture["beatBadShape"]["error"]);
 assert_eq!(validate_beat_effects_patch(&json!({"pulse":{"parts":{"kick":null}}}),|id|if id=="pulse"{Some(vec!["kick".into()])}else{None}).unwrap_err(),fixture["beatBadPart"]["error"]);
 assert_eq!(validate_animation_intensity("wild").unwrap_err(),fixture["intensityBad"]["error"]);
 assert_eq!(validate_background_id("x",false).unwrap_err(),fixture["backgroundBad"]["error"]);
 let mut limits=FoliumVisualizerWriteLimits::default();
 let failed=visualizer_write_with(&mut limits,"vizw\ntuning",400_000,false,false,||Err::<bool,&str>("write failed"),||json!({"ok":true}));
 assert!(failed.is_err());
 let retry=visualizer_write_with(&mut limits,"vizw\ntuning",401_100,false,false,||Ok::<bool,&str>(true),||json!({"ok":true,"tuning":{"gain":2},"ignored":[]}));
 assert_eq!(retry,Ok(VisualizerWriteStatus::Done(fixture["retryAdvanced"].clone())));
 assert_eq!(fixture["throwAdvanced"]["message"],"write failed");
 assert_eq!(fixture["recoveredWrites"],1);
 assert_eq!(fixture["noPermission"]["message"],"permission-denied:visualizer.renderQuality");
 assert_eq!(fixture["exportContext"]["message"],"visualizer-unavailable-in-export-context");
}
