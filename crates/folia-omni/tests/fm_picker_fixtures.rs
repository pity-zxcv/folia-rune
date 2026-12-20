use folia_omni::{PersonalFmCatalog,PersonalFmModeStore,default_personal_fm_catalog_ref};
use serde_json::Value;
use std::sync::Arc;
fn norm(v:&Value)->Value{match v{Value::Number(n)=>n.as_f64().map(Value::from).unwrap_or_else(||v.clone()),Value::Array(a)=>Value::Array(a.iter().map(norm).collect()),Value::Object(o)=>Value::Object(o.iter().map(|(k,x)|(k.clone(),norm(x))).collect()),_=>v.clone()}}
fn catalog(v:&Value)->Arc<PersonalFmCatalog>{Arc::new(serde_json::from_value(v.clone()).unwrap())}
#[test]
fn personal_fm_picker_context_matches_upstream_fixture(){
 let f:Value=serde_json::from_str(include_str!("fixtures/fm-picker-fixture.json")).unwrap();
 for row in f["rows"].as_array().unwrap(){
  let store=PersonalFmModeStore::new(Arc::new(|_,fallback|fallback.to_owned()),Arc::new(|_,_|{}));
  let mut store=store;let state=&row["state"];
  if let Some(selection)=state.get("selection"){store.selection=serde_json::from_value(selection.clone()).unwrap()}
  if let Some(selections)=state.get("providerSelections").and_then(Value::as_object){store.provider_selections=selections.clone()}
  if let Some(catalogs)=state.get("catalogs").and_then(Value::as_object){for(id,value)in catalogs{store.catalogs.insert(id.clone(),if row["label"]=="defaultCatalog"{default_personal_fm_catalog_ref()}else{catalog(value)});}}
  if let Some(stations)=state.get("stations").and_then(Value::as_object){for(id,station)in stations{store.stations.insert(id.clone(),folia_omni::ActivePersonalFmStation{id:station["id"].as_str().unwrap().into(),selection:serde_json::from_value(station["selection"].clone()).unwrap()});}}
  if let Some(all)=state.get("stationCatalogs").and_then(Value::as_object){for(provider,catalogs)in all{for(station,value)in catalogs.as_object().unwrap(){store.station_catalogs.entry(provider.clone()).or_default().insert(station.clone(),catalog(value));}}}
  let got=store.personal_fm_picker_context("qq",row["isFm"].as_bool().unwrap());
  assert_eq!(norm(&got),norm(&row["out"]),"{}",row["label"]);
  assert_eq!(store.fm_mode_command_id_now("qq",row["isFm"].as_bool().unwrap()),row["command"].as_str().unwrap());
 }
}
