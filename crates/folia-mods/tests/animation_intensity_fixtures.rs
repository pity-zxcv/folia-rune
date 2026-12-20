use folia_mods::FoliumAnimationIntensityModel;
use serde_json::Value;
fn row<'a>(f:&'a Value,label:&str)->&'a Value{f["rows"].as_array().unwrap().iter().find(|r|r["label"]==label).unwrap()}
#[test]
fn animation_intensity_write_and_origin_match_upstream_fixture(){
 let f:Value=serde_json::from_str(include_str!("fixtures/animation-intensity-fixture.json")).unwrap();
 assert_eq!("normal",row(&f,"initialRead")["out"].as_str().unwrap());
 let mut stored="normal".to_owned();let mut model=FoliumAnimationIntensityModel::new(&stored);
 let changed=model.write(true,"intensity-mod","calm",&stored.clone(),|value|{stored=value.to_owned();stored.clone()}).unwrap();
 assert_eq!(changed,row(&f,"modWriteReturn")["out"].as_bool().unwrap());
 assert_eq!(model.rendered_intensity("calm").unwrap(),row(&f,"afterModWrite")["events"][0]);
 assert!(model.rendered_intensity("calm").is_none());
 let before=stored.clone();
 let same=model.write(true,"intensity-mod","calm",&before,|value|{stored=value.to_owned();stored.clone()}).unwrap();
 assert_eq!(same,row(&f,"sameWriteReturn")["out"].as_bool().unwrap());
 assert!(model.rendered_intensity("calm").is_none());
 assert_eq!(model.rendered_intensity("chaotic").unwrap(),row(&f,"afterUserWrite")["events"][0]);
 assert_eq!(model.write(false,"intensity-mod","normal","chaotic", |_| "chaotic".to_owned()).unwrap_err(),row(&f,"writeAfterUnmountThrows")["out"].as_str().unwrap());
}
