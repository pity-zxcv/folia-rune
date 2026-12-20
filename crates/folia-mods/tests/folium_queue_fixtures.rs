use folia_mods::{FoliumSongRefPool,build_folium_queue_snapshot,find_folium_queue_current_index,resolve_folium_queue_kind,resolve_folium_queue_play_request};
use serde_json::{Value,json};
fn song(id:&str)->Value{json!({"id":id,"name":format!("n{id}"),"artists":[{"name":"a"}],"album":{"name":"al"},"duration":10,"sourceRef":{"kind":"online","providerId":"qq","mediaId":id}})}
fn state(queue:&[Value],current:Option<&Value>,over:&Value)->Value{let mut out=json!({"activePlaybackContext":"main","isFmMode":false,"playQueue":queue,"currentSong":current,"transitionDisplay":null});for(k,v)in over.as_object().unwrap(){out[k]=v.clone()}out}
fn over(pairs:&[(&str,Value)])->Value{let mut map=serde_json::Map::new();for(k,v)in pairs{map.insert((*k).to_owned(),v.clone());}Value::Object(map)}
#[test]
fn folium_host_queue_matches_upstream_fixture(){
 let f:Value=serde_json::from_str(include_str!("fixtures/folium-queue-fixture.json")).unwrap();
 let q=vec![song("1"),song("2"),song("3"),song("4")];
 for row in f["rows"].as_array().unwrap().iter().take(4){let input=match row["label"].as_str().unwrap(){"fm"=>over(&[("isFmMode",json!(true))]),"stageContext"=>over(&[("activePlaybackContext",json!("stage"))]),"stageSong"=>over(&[]),_=>over(&[])};let current=if row["label"]=="stageSong"{let mut s=song("s");s["isStage"]=json!(true);Some(s)}else{Some(q[1].clone())};let st=state(&q,current.as_ref(),&input);assert_eq!(resolve_folium_queue_kind(&st),row["kind"].as_str().unwrap(),"{}",row["label"]);}
 assert_eq!(find_folium_queue_current_index(&state(&q,Some(&q[1]),&over(&[]))),1);
 let dup=vec![q[0].clone(),q[0].clone(),q[1].clone()];assert_eq!(find_folium_queue_current_index(&state(&dup,Some(&q[0]),&over(&[]))),0);
 assert_eq!(find_folium_queue_current_index(&state(&q,None,&over(&[]))),-1);
 assert_eq!(find_folium_queue_current_index(&state(&q,Some(&q[1]),&over(&[("transitionDisplay",json!({"song":q[3]}))]))),3);
 let mut pool=FoliumSongRefPool::default();
 for row in f["rows"].as_array().unwrap().iter().filter(|row|row["kind"]=="snapshot"){
  let (offset,limit,current)=match row["label"].as_str().unwrap(){
   "centered"=>(None,2,Some(q[1].clone())),"centerClampEnd"=>(None,3,Some(q[3].clone())),"missingStart"=>(None,2,None),"offsetClampNegative"=>(Some(-2),2,Some(q[1].clone())),"offsetClampLength"=>(Some(99),2,Some(q[1].clone())),_=>(Some(1),3,Some(q[1].clone()))};
  let st=state(&q,current.as_ref(),&over(&[]));let got=build_folium_queue_snapshot(&st,offset,limit,"v",&mut pool);let exp=&row["snapshot"];
  assert_eq!(got["length"],exp["length"],"{}",row["label"]);assert_eq!(got["currentIndex"],exp["currentIndex"],"{}",row["label"]);assert_eq!(got["kind"],exp["kind"],"{}",row["label"]);
  let got_items=got["items"].as_array().unwrap();let exp_items=exp["items"].as_array().unwrap();assert_eq!(got_items.len(),exp_items.len(),"{}",row["label"]);
  for (g,e)in got_items.iter().zip(exp_items){assert_eq!(g["index"],e["index"],"{}",row["label"]);assert_eq!(g["song"]["id"],e["id"],"{}",row["label"]);assert_eq!(g["song"]["ref"],e["ref"],"{} ref",row["label"]);assert_eq!(g["song"]["title"],e["title"],"{}",row["label"]);assert_eq!(g["song"]["artist"],e["artist"],"{}",row["label"]);assert_eq!(g["song"]["album"],e["album"],"{}",row["label"]);assert_eq!(g["song"]["source"],e["source"],"{}",row["label"]);}
 }
 for row in f["rows"].as_array().unwrap().iter().filter(|row|row["kind"]=="playRequest"){
  let mut input=over(&[]);if row["label"]=="playStage"{input["activePlaybackContext"]=json!("stage")};let st=state(&q,Some(&q[1]),&input);
  let (index,expected,supplied)=match row["label"].as_str().unwrap(){"playNormal"|"playStage"=>(1,None,false),"playOutOfRange"=>(9,None,false),"playBadRef"=>(1,None,true),"playExpected"=>(1,Some(&q[1]),true),"playExpectedCopyKey"=>(1,Some(&song("2")),true),_=>(0,Some(&q[1]),true)};
  let got=resolve_folium_queue_play_request(&st,index,expected,supplied);
  if row["request"].is_null(){assert!(got.is_null(),"{}",row["label"])}else{assert_eq!(got["song"]["id"],row["request"]["id"],"{}",row["label"]);assert_eq!(got["isFm"],row["request"]["isFm"],"{}",row["label"])}
 }
}
