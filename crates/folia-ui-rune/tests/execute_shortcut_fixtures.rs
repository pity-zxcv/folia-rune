use folia_ui_rune::execute_shortcuts::*;
use serde_json::Value;
fn command(value:&Value)->ExecutePaletteCommand{ExecutePaletteCommand{id:value["id"].as_str().unwrap().into(),execute_shortcut:value.get("executeShortcut").and_then(Value::as_str).map(str::to_owned),scope:value.get("scope").and_then(Value::as_str).map(str::to_owned),scope_owner:value.get("scopeOwner").and_then(Value::as_str).map(str::to_owned)}}
#[test]
fn execute_shortcuts_match_upstream_fixture(){
 let f:Value=serde_json::from_str(include_str!("fixtures/execute-shortcuts-fixture.json")).unwrap();
 for row in f["normalizations"].as_array().unwrap(){assert_eq!(normalize_execute_shortcut(row["input"].as_str().unwrap()),row["out"].as_str().unwrap())}
 for row in f["validations"].as_array().unwrap(){
  let commands=row["commands"].as_array().unwrap().iter().map(command).collect::<Vec<_>>();
  let got=assert_execute_shortcuts_are_prefix_free(&commands).err();
  assert_eq!(got.as_deref(),row["error"].as_str(),"{}",row["label"]);
 }
 let valid=&f["validations"][0];let commands=valid["commands"].as_array().unwrap().iter().map(command).collect::<Vec<_>>();let index=build_execute_shortcut_index(&commands);
 for row in f["resolutions"].as_array().unwrap(){
  let resolution=resolve_execute_shortcut(&index,row["buffer"].as_str().unwrap());
  let (status,command,candidates)=match resolution{ExecuteShortcutResolution::Exact(command)=>("exact",Some(command.id),vec![]),ExecuteShortcutResolution::Prefix(candidates)=>("prefix",None,candidates.into_iter().map(|command|command.id).collect()),ExecuteShortcutResolution::None=>("none",None,vec![])};
  assert_eq!(status,row["status"].as_str().unwrap(),"{}",row["buffer"]);assert_eq!(command.as_deref(),row["command"].as_str(),"{}",row["buffer"]);assert_eq!(candidates,row["candidates"].as_array().unwrap().iter().map(|id|id.as_str().unwrap().to_owned()).collect::<Vec<_>>(),"{}",row["buffer"]);
 }
}
