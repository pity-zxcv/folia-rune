use folia_ui_rune::{LoginWindowModel,login_platform_row_key,login_platform_row_wheel};
use serde_json::{Value,json};
fn row(id:&str,extra:Value)->Value{let mut out=json!({"providerId":id,"shortName":id,"displayName":id,"availability":{"configured":true},"status":"anonymous","user":null,"collections":[]});for(k,v)in extra.as_object().unwrap(){out[k]=v.clone()}out}
fn rows()->Vec<Value>{vec![row("a",json!({})),row("b",json!({})),row("off",json!({"availability":{"configured":false,"reason":"not-configured"}}))]}
fn part<'a>(f:&'a Value,label:&str)->&'a Value{f["rows"].as_array().unwrap().iter().find(|r|r["label"]==label).unwrap()}
fn canon(v:&Value)->Value{match v{Value::Number(n)=>{let x=n.as_f64().unwrap();if x.fract()==0.0{json!(x as i64)}else{v.clone()}},Value::Array(a)=>Value::Array(a.iter().map(canon).collect()),Value::Object(o)=>Value::Object(o.iter().map(|(k,v)|(k.clone(),canon(v))).collect()),_=>v.clone()}}
fn assert_state(w:&LoginWindowModel,f:&Value,label:&str){assert_eq!(canon(&w.to_json()),canon(&part(f,label)["state"]),"{label}")}
#[test]
fn login_window_store_and_row_input_match_upstream_fixture(){
 let f:Value=serde_json::from_str(include_str!("fixtures/login-window-fixture.json")).unwrap();
 let mut w=LoginWindowModel::new();assert_state(&w,&f,"initial");
 w.open(Some("a"),None,None);assert_state(&w,&f,"openPlain");
 w.open(Some("b"),Some((10.0,20.0,30.0,40.0)),Some("setup"));assert_state(&w,&f,"openPressed");
 w.close();assert_state(&w,&f,"closed");
 w.host_mounted();w.open(Some("a"),None,None);assert_state(&w,&f,"unmountedBeforeMicrotask");assert!(w.host_unmounted());assert!(w.host_unmount_microtask());assert_state(&w,&f,"unmountedAfterMicrotask");
 w.open(Some("a"),None,None);w.host_mounted();w.host_mounted();w.host_unmounted();w.host_unmounted();w.host_mounted();assert!(!w.host_unmount_microtask());assert_state(&w,&f,"strictRemount");
 assert!(w.host_unmounted());assert!(w.host_unmount_microtask());assert_state(&w,&f,"strictFinalUnmount");
 assert!(w.set_landing(Some("a")));assert!(!w.set_landing(Some("a")));assert!(w.set_landing(None));assert_state(&w,&f,"landingCleared");
 // Wheel depends on the scroll position before each event; replay those positions exactly.
 let before=[(-40.0,0.0,0.0),(40.0,0.0,0.0),(-40.0,0.0,40.0),(40.0,0.0,200.0),(0.0,40.0,100.0)];
 for(case,(dy,dx,start))in part(&f,"wheel")["cases"].as_array().unwrap().iter().zip(before){
  let(prevented,next)=login_platform_row_wheel(dy,dx,start,100.0,300.0);
  assert_eq!(prevented,case["prevented"].as_bool().unwrap());assert_eq!(next,case["scrollLeft"].as_f64().unwrap());
 }
 let rows=rows();let mut pointed=None;let mut lit:Option<String>=Some("a".into());
 for case in part(&f,"keys")["cases"].as_array().unwrap(){
  let(prevented,next_pointed,chosen)=login_platform_row_key(case["key"].as_str().unwrap(),false,&rows,lit.as_deref(),Some("a"),pointed);
  pointed=next_pointed;lit=pointed.clone().or(Some("a".into()));assert!(prevented);
  let want_active=case["active"].as_str().unwrap().strip_prefix("login-row-").unwrap();assert_eq!(lit.as_deref(),Some(want_active));
  let want_choices=case["choices"].as_array().unwrap().iter().map(Value::as_str).map(Option::unwrap).collect::<Vec<_>>();
  if let Some(chosen)=chosen{assert_eq!(chosen,*want_choices.last().unwrap())}
 }
}
