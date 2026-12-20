use folia_mods::{FoliumGatedChannel,FoliumGuard,Guarded};
use serde_json::Value;
use std::cell::RefCell;
fn stats_json(g:&FoliumGuard,id:&str)->Value{g.stats(id).map(|s|s.as_json()).unwrap_or(Value::Null)}
fn close(a:f64,b:f64)->bool{(a-b).abs()<1e-9}
fn eq_stats(got:&Value,expected:&Value)->bool{
 if got.is_null()||expected.is_null(){return got==expected}
 for key in ["calls","failures","listenerSeconds"]{if got[key]!=expected[key]{return false}}
 for key in ["totalMs","longestMs","listenerMs"]{if !close(got[key].as_f64().unwrap(),expected[key].as_f64().unwrap()){return false}}
 true
}
#[test]
fn folium_guard_matches_upstream_fixture(){
 let f:Value=serde_json::from_str(include_str!("fixtures/folium-guard-fixture.json")).unwrap();
 let mut g=FoliumGuard::default();let now=RefCell::new(1000.0);let mut clock=||*now.borrow();
 assert_eq!(stats_json(&g,"m0"),f["rows"][0]["stats"]);
 let ok=g.call_folium_mod("m1",||{*now.borrow_mut()+=12.0;Ok::<_,&str>("ok")},&mut clock);
 assert!(matches!(ok,Guarded::Ok("ok")));assert!(eq_stats(&stats_json(&g,"m1"),&f["rows"][1]["stats"]));
 *now.borrow_mut()=2000.0;let fail=g.call_folium_mod("m1",||{*now.borrow_mut()+=7.0;Err::<(),_>("bad")},&mut clock);
 assert!(matches!(fail,Guarded::Reported));assert!(eq_stats(&stats_json(&g,"m1"),&f["rows"][2]["stats"]));
 *now.borrow_mut()=3000.0;let re=g.time_folium_mod("m2",||{*now.borrow_mut()+=5.0;Err::<(),_>("hard")},&mut clock);
 assert!(matches!(re,Guarded::Rethrown("hard")));assert!(eq_stats(&stats_json(&g,"m2"),&f["rows"][3]["stats"]));
 *now.borrow_mut()=4000.0;let gated=g.call_source_member("m3",||{*now.borrow_mut()+=3.0;Ok::<_,&str>(9)},&mut clock);assert!(matches!(gated,Guarded::Ok(9)));g.mark_source_mod("m3",true);assert!(eq_stats(&stats_json(&g,"m3"),&f["rows"][4]["before"]));let direct=g.call_source_member("m3",||{*now.borrow_mut()+=3.0;Ok::<_,&str>(10)},&mut clock);assert!(matches!(direct,Guarded::Ok(10)));assert!(eq_stats(&stats_json(&g,"m3"),&f["rows"][4]["after"]));
 let (fallback,newly)=g.source_member("m3","hot",||Err::<&str,_>("x"),||"fallback");assert_eq!(fallback,"fallback");assert!(newly);assert!(eq_stats(&stats_json(&g,"m3"),&f["rows"][5]["stats"]));
 *now.borrow_mut()=5000.0;let first=g.gated_callback("m4",||{*now.borrow_mut()+=4.0;Ok::<_,&str>(6)},&mut clock);assert!(matches!(first,Guarded::Ok(6)));*now.borrow_mut()=5999.0;let second=g.gated_callback("m4",||{*now.borrow_mut()+=4.0;Ok::<_,&str>(8)},&mut clock);assert!(matches!(second,Guarded::Ok(8)));assert!(eq_stats(&stats_json(&g,"m4"),&f["rows"][6]["stats"]));
 *now.borrow_mut()=6000.0;let promise=g.call_folium_mod("m5",||Ok::<_,&str>(1),&mut clock);assert!(matches!(promise,Guarded::Ok(1)));g.record_async_rejection("m5");assert!(eq_stats(&stats_json(&g,"m5"),&f["rows"][7]["stats"]));
 let mut channel=FoliumGatedChannel::new(true);let attached=RefCell::new(0);let attach=|_gated|{*attached.borrow_mut()+=1;*attached.borrow()};let (key1,off1)=channel.subscribe(7,attach).unwrap();let (key2,_off2)=channel.subscribe(7,attach).unwrap();assert_eq!(*attached.borrow(),2);assert_eq!(key1,key2);assert_eq!(channel.unsubscribe(key1,off1),1);assert!(channel.release().is_empty());
 let mut nonunique=FoliumGatedChannel::new(false);*attached.borrow_mut()=0;nonunique.subscribe(7,attach);nonunique.subscribe(7,attach);assert_eq!(*attached.borrow(),2);assert_eq!(nonunique.live_len(),2);
}
