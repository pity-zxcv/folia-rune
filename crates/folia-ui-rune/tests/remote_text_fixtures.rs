use folia_ui_rune::{build_remote_lyric_segments, resolve_remote_lyric_block_height, resolve_remote_lyric_fit, resolve_remote_lyric_rows, resolve_remote_lyric_texts, resolve_remote_upcoming_fit, resolve_remote_upcoming_height, REMOTE_LYRIC_BLOCK_MAX_HEIGHT, REMOTE_LYRIC_IDLE_MAX_HEIGHT};
use serde_json::{Value,json};
fn norm(value:&Value)->Value{match value{Value::Number(n)=>n.as_f64().map(Value::from).unwrap_or_else(||value.clone()),Value::Array(a)=>Value::Array(a.iter().map(norm).collect()),Value::Object(o)=>Value::Object(o.iter().map(|(k,v)|(k.clone(),norm(v))).collect()),_=>value.clone()}}
fn eq(a:&Value,b:&Value)->bool{norm(a)==norm(b)}
fn line(extra:Value)->Value{let mut v=json!({"fullText":"lyric words","translation":"  translation  ","romanization":"roman"});for(k,x)in extra.as_object().unwrap(){v[k]=x.clone()}v}
fn next(text:&str,extra:Value)->Value{let mut v=json!({"fullText":text});for(k,x)in extra.as_object().unwrap(){v[k]=x.clone()}v}
#[test]
fn remote_lyric_text_rules_match_upstream_fixture(){
 let fixture:Value=serde_json::from_str(include_str!("fixtures/remote-text-fixture.json")).unwrap();
 assert_eq!(REMOTE_LYRIC_BLOCK_MAX_HEIGHT,fixture["max"][0]);assert_eq!(REMOTE_LYRIC_IDLE_MAX_HEIGHT,fixture["max"][1]);
 let mut index=0;for mode in ["translation","romanization","both","none"]{
  for input in [line(json!({})),line(json!({"translation":" ","romanization":null})),line(json!({"translation":"lyric words","romanization":"lyric words"}))]{
   let got=resolve_remote_lyric_texts(mode,Some(&input),Some(&next("next lyric",json!({}))),true);
   assert!(eq(&got,&fixture["texts"][index]["out"]),"{mode} {index} {got}");index+=1;
  }
 }
 assert!(eq(&resolve_remote_lyric_texts("both",Some(&line(json!({"romanization":"translation"}))),Some(&next("next lyric",json!({}))),true),&fixture["bothSame"]));
 assert!(eq(&resolve_remote_lyric_texts("translation",Some(&line(json!({"translation":null}))),Some(&next("next lyric",json!({}))),false),&fixture["noFallback"]));
 let layouts=[
  json!({"pairs":1,"rows":["original","auto","original","none"]}),
  json!({"pairs":1,"rows":["translation","translation","original","none"]}),
  json!({"pairs":2,"rows":["original","auto","translation","romanization"]}),
  json!({"pairs":2,"rows":["romanization","translation","original","none"]}),
 ];
 for (i,layout) in layouts.iter().enumerate(){
  let full_next=next("next lyric",json!({"translation":"next tr","romanization":"next rom"}));
  assert!(eq(&resolve_remote_lyric_rows(layout,"both",Some(&line(json!({}))),Some(&full_next)),&fixture["layouts"][i]["full"]),"layout full {i}");
  let missing=line(json!({"translation":null,"romanization":null}));let trnext=next("next lyric",json!({"translation":"next tr"}));
  assert!(eq(&resolve_remote_lyric_rows(layout,"translation",Some(&missing),Some(&trnext)),&fixture["layouts"][i]["missing"]),"layout missing {i}");
 }
 for row in fixture["fits"].as_array().unwrap(){
  let input=&row["input"];let fit=resolve_remote_lyric_fit(input["mainLinesAtLarge"].as_u64().unwrap()as usize,input["hasRomanization"].as_bool().unwrap(),input["hasSecond"].as_bool().unwrap(),input["secondOnOneLine"].as_bool().unwrap_or(false));
  assert!(eq(&fit,&row["fit"]),"{fit}");
  assert_eq!(resolve_remote_lyric_block_height(&fit),row["height"].as_f64().unwrap());
  assert!(eq(&resolve_remote_upcoming_fit(&fit,false),&row["upcomingNoSub"]));
  assert!(eq(&resolve_remote_upcoming_fit(&fit,true),&row["upcomingSub"]));
  assert_eq!(resolve_remote_upcoming_height(&resolve_remote_upcoming_fit(&fit,false)),row["upcomingHeightNoSub"].as_f64().unwrap());
  assert_eq!(resolve_remote_upcoming_height(&resolve_remote_upcoming_fit(&fit,true)),row["upcomingHeightSub"].as_f64().unwrap());
 }
 let timed=json!({"fullText":"ab cd!","startTime":0,"endTime":4,"words":[{"text":"ab cd","startTime":1,"endTime":3},{"text":"!","startTime":3,"endTime":4}]});
 assert!(eq(&build_remote_lyric_segments(&timed),&fixture["segments"]));
 assert!(eq(&build_remote_lyric_segments(&json!({"fullText":"abc","startTime":0,"endTime":1,"words":[]})),&fixture["untimed"]));
}
