use folia_ui_rune::{explore_band, explore_caption, explore_from_afar, explore_large, explore_line, explore_picture, explore_rule, explore_section, explore_section_base, explore_section_leave, explore_settle, explore_soft, explore_tile, explore_tilt_values, explore_title};
use serde_json::{Value,json};
fn norm(value:&Value)->Value{match value{Value::Number(n)=>n.as_f64().map(Value::from).unwrap_or_else(||value.clone()),Value::Array(a)=>Value::Array(a.iter().map(norm).collect()),Value::Object(o)=>Value::Object(o.iter().map(|(k,v)|(k.clone(),norm(v))).collect()),_=>value.clone()}}
fn eq(a:&Value,b:&Value)->bool{norm(a)==norm(b)}
#[test]
fn explore_motion_variants_match_upstream_fixture(){
 let fixture:Value=serde_json::from_str(include_str!("fixtures/explore-motion-fixture.json")).unwrap();
 assert!(eq(&explore_settle(),&fixture["settle"]));assert!(eq(&explore_soft(),&fixture["soft"]));
 for (i,&order) in [0,6,9,3].iter().enumerate(){assert_eq!(explore_section_base(order,order==3),fixture["sectionBase"][i].as_f64().unwrap());assert_eq!(explore_section_leave(order,order==3),fixture["sectionLeave"][i].as_f64().unwrap());}
 assert_eq!(explore_from_afar("none"),fixture["fromAfar"][0]);assert_eq!(explore_from_afar("rotateY(45deg)"),fixture["fromAfar"][1]);
 let samples=[
  json!({"order":0,"base":0,"calm":false}),
  json!({"order":3,"base":0.5,"calm":false}),
  json!({"order":20,"base":0.2,"calm":true}),
  json!({"order":2,"base":0.1,"calm":false,"there":true}),
  json!({"order":2,"base":0.1,"calm":false,"turns":true}),
  json!({"order":2,"base":0.1,"calm":false,"late":true,"last":false}),
  json!({"order":2,"base":0.1,"calm":false,"late":true,"last":true}),
 ];
 for (name,make) in [("TILE",explore_tile as fn(&Value)->Value),("LINE",explore_line),("LARGE",explore_large),("BAND",explore_band)]{
  for (i,arrival) in samples.iter().enumerate(){let got=make(arrival);let want=&fixture["entries"][name][i];assert!(eq(&got["away"],&want["away"]),"{name} {i} away {got} vs {want}");assert!(eq(&got["here"],&want["here"]),"{name} {i} here");assert!(eq(&got["gone"],&want["gone"]),"{name} {i} gone");}
 }
 for (name,make) in [("PICTURE",explore_picture as fn(&Value)->Value),("CAPTION",explore_caption),("TITLE",explore_title),("RULE",explore_rule),("SECTION",explore_section)]{
  for (i,arrival) in samples.iter().enumerate(){let got=make(arrival);let want=&fixture["parts"][name][i];assert!(eq(&got["away"],&want["away"]),"{name} {i} away {got} vs {want}");assert!(eq(&got["here"],&want["here"]),"{name} {i} here {got} vs {want}");if name=="SECTION"{assert!(eq(&got["gone"],&want["gone"]),"{name} {i} gone")}}
 }
 let (ry,rx,px,py)=explore_tilt_values(15.0,5.0,0.0,0.0,10.0,10.0,8.0);assert_eq!((ry,rx,px,py),(8.0,-0.0,1.0,0.0));
}
