use folia_ui_rune::LoginHostModel;
use serde_json::{Value,json};
fn row(id:&str,extra:Value)->Value{let mut out=json!({"providerId":id,"shortName":id,"displayName":id,"availability":{"configured":true},"status":"anonymous","user":null,"collections":[]});for(k,v)in extra.as_object().unwrap(){out[k]=v.clone()}out}
fn rows()->Vec<Value>{vec![row("code-a",json!({})),row("code-b",json!({})),row("in",json!({"status":"authenticated","user":{"id":1}})),row("out",json!({"error":"auth-required"})),row("free",json!({"requiresAccount":false})),row("off",json!({"availability":{"configured":false,"reason":"not-configured"}})),row("form",json!({}))]}
fn scenario<'a>(f:&'a Value,label:&str)->&'a Value{f["scenarios"].as_array().unwrap().iter().find(|s|s["label"]==label).unwrap()}
fn close_window_side_effect(host:&mut LoginHostModel){if host.events.last().is_some_and(|e|e=="close"){host.closed()}}
fn compare(host:&LoginHostModel,step:&Value){assert_eq!(host.state_json(),step["state"]);assert_eq!(host.events,step["said"].as_array().unwrap().iter().map(|x|x.as_str().unwrap().to_owned()).collect::<Vec<_>>())}
#[test]
fn login_host_matches_upstream_fixture_scenarios(){
 let f:Value=serde_json::from_str(include_str!("fixtures/login-host-fixture.json")).unwrap();
 // Leads.
 let mut h=LoginHostModel::new();let rs=rows();h.opened(Some("code-a"),&rs,None,None,false);compare(&h,&scenario(&f,"leads")["steps"][0]);
 h.choose("in",&rs,None,false);h.choose("free",&rs,None,false);h.choose("out",&rs,None,false);compare(&h,&scenario(&f,"leads")["steps"][1]);
 // Closed turn ignores choose/completion.
 let mut h=LoginHostModel::new();h.opened(Some("code-a"),&rs,None,None,false);h.closed();h.choose("code-b",&rs,None,false);h.completed("code-a","completed",true);compare(&h,&scenario(&f,"closed")["steps"][0]);
 // Under-way phases do not restart; ended phases restart without closing first.
 let mut h=LoginHostModel::new();h.opened(Some("code-a"),&rs,None,None,false);
 for phase in ["resolving-methods","loading","waiting","scanned","confirmed"]{h.login_changed(Some("code-a"),Some(phase));h.choose("code-a",&rs,Some(phase),false)}
 assert_eq!(h.events,scenario(&f,"rechoose")["steps"][0]["before"].as_array().unwrap().iter().map(|x|x.as_str().unwrap().to_owned()).collect::<Vec<_>>());
 for phase in ["choosing-method","ready","expired","error"]{h.choose("code-a",&rs,Some(phase),false)}
 compare(&h,&scenario(&f,"rechoose")["steps"][0]);
 // A switch answer from an ended turn is stale.
 let mut h=LoginHostModel::new();h.opened(Some("in"),&rs,None,None,false);let token=h.switch_to_chosen().unwrap();compare(&h,&scenario(&f,"staleSwitch")["steps"][0]);h.choose("free",&rs,None,false);h.answer_async(token,true);compare(&h,&scenario(&f,"staleSwitch")["steps"][1]);
 // Fresh yes closes the window; the host's close effect ends the turn as upstream's closeWindow does.
 let mut h=LoginHostModel::new();h.opened(Some("in"),&rs,None,None,false);let token=h.switch_to_chosen().unwrap();h.answer_async(token,true);close_window_side_effect(&mut h);compare(&h,&scenario(&f,"switchYes")["steps"][0]);
 // Motion completion stays until doneEnded; no-motion completion closes.
 let mut h=LoginHostModel::new();h.opened(Some("code-a"),&rs,None,None,false);h.completed("code-a","completed",true);compare(&h,&scenario(&f,"completionMotion")["steps"][0]);h.done_ended();compare(&h,&scenario(&f,"completionMotion")["steps"][1]);
 let mut h=LoginHostModel::new();h.opened(Some("code-a"),&rs,None,None,false);h.completed("code-a","activation-declined",false);close_window_side_effect(&mut h);compare(&h,&scenario(&f,"completionNoMotion")["steps"][0]);
 // A late account from an earlier sign-in becomes an account row and stops the current one.
 let mut h=LoginHostModel::new();h.opened(Some("code-a"),&rs,None,None,false);h.login_changed(Some("code-a"),Some("waiting"));let mut late=rows();late[0]["status"]=json!("authenticated");late[0]["user"]=json!({"id":7});h.rows_changed(&late,Some("waiting"));compare(&h,&scenario(&f,"lateAccount")["steps"][0]);
 // Authentication following this turn's confirmed phase is its own completion, not a late account.
 let mut h=LoginHostModel::new();h.opened(Some("code-a"),&rs,None,None,false);h.login_changed(Some("code-a"),Some("confirmed"));h.rows_changed(&late,Some("confirmed"));compare(&h,&scenario(&f,"ownConfirmedRows")["steps"][0]);
}
