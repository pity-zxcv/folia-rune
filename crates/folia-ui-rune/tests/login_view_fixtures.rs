use folia_ui_rune::login_view::{filter_login_rows,login_account_view,login_failure_note_key,login_failure_quote,login_row_leads_to,login_scene,login_scene_headline,login_step_marks};
use serde_json::{Value,json};

fn row<'a>(f:&'a Value,label:&str)->&'a Value{f["rows"].as_array().unwrap().iter().find(|r|r["label"]==label).unwrap()}
fn rows()->Vec<Value>{vec![
 json!({"providerId":"qq","shortName":"QQ","displayName":"QQ Music","availability":{"configured":true},"requiresAccount":true,"status":"authenticated","hydration":"ready","error":null}),
 json!({"providerId":"ne","shortName":"NE","displayName":"NetEase","availability":{"configured":true},"requiresAccount":true,"status":"anonymous","hydration":"ready","error":null}),
 json!({"providerId":"sp","shortName":"SP","displayName":"Spotify","availability":{"configured":true},"requiresAccount":false,"status":"anonymous","hydration":"ready","error":null}),
]}

#[test]
fn login_view_matches_upstream_fixture(){
 let f:Value=serde_json::from_str(include_str!("fixtures/login-view-fixture.json")).unwrap();
 for q in [""," qq ","net","music","zzz"]{
   let got=filter_login_rows(&rows(),q,|row|format!("{} shown",row["displayName"].as_str().unwrap())).iter().map(|row|row["providerId"].clone()).collect::<Vec<_>>();
   assert_eq!(got,row(&f,&format!("filter:{q}"))["out"].as_array().unwrap().clone(),"filter {q}");
 }
 for status in ["off","signed-in","accountless","ran-out","signed-out","checking"]{
   let got=login_row_leads_to(status);let want=row(&f,&format!("lead:{status}"))["out"].as_str();assert_eq!(got,want,"lead {status}");
 }
 for(label,status,has_user)in[("account:signed-in/true",Some("signed-in"),true),("account:signed-in/false",Some("signed-in"),false),("account:signed-out/true",Some("signed-out"),true),("account:null/true",None,true)]{
   assert_eq!(login_account_view(status,has_user),row(&f,label)["out"].as_str().unwrap(),"{label}");
 }
 for fixture in f["rows"].as_array().unwrap().iter().filter(|row|row["label"]=="scene"){
   let x=&fixture["input"];
   let got=login_scene(x["lead"].as_str(),x["phase"].as_str(),x["inBrowser"].as_bool().unwrap(),x["failed"].as_bool().unwrap(),x["providerId"].as_str()==Some("fnmusic"),x["setup"].as_bool().unwrap_or(false));
   assert_eq!(got,fixture["out"].as_str().unwrap(),"scene {x}");
 }
 for scene in ["none","account","accountless","methods","preparing","browser","scanned","reading","checking","failed","form","code"]{
   for browser in [false,true]{assert_eq!(login_scene_headline(scene,browser),row(&f,&format!("headline:{scene}/{browser}"))["out"].as_str().unwrap())}
 }
 for label in ["noteCustom","noteDefault"]{
   let fixture=row(&f,label);let notes=if label=="noteCustom"{Some(&json!({"unreachable":"custom.note"}))}else{Some(&json!({}))};
   let got=login_failure_note_key("unreachable",notes);assert_eq!(got.as_deref(),fixture["out"].as_str(),"{label}");
 }
 assert_eq!(login_failure_note_key("code-expired",Some(&json!({}))),None,"noteNone");
 let quote_cases=[
  ("quoteMessage",Some("msg"),Some("E"),false,None),
  ("quoteCode",None,Some("E"),false,None),
  ("quoteService",None,None,true,Some("svc err")),
  ("quoteNone",None,None,false,None),
 ];
 for(label,message,code,restart,service)in quote_cases{
   close_or_null(&login_failure_quote(message,code,restart,service),&row(&f,label)["out"],label);
 }
 for label in ["steps:preparing/false/false","steps:scanned/false/false","steps:reading/false/false","steps:checking/false/true","steps:browser/true/false","steps:reading/true/true","steps:none/false/false"]{
   let parts=label.strip_prefix("steps:").unwrap().split('/').collect::<Vec<_>>();
   close_or_null(&login_step_marks(parts[0],parts[1]=="true",parts[2]=="true"),&row(&f,label)["out"],label);
 }
}
fn close_or_null(got:&Value,want:&Value,label:&str){
 if want.is_null()||label=="quoteNone"{assert!(got.is_null(),"{label}")}else{assert_eq!(got,want,"{label}")}
}
