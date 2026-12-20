use folia_omni::{build_remote_queue_items,is_remote_queue_command,plan_remote_queue_command,resolve_remote_queue_index,OnlineMusicProviderRegistry,SourceState};
use folia_core::get_playback_song_key;
use serde_json::{Value,json};
fn mk(id:&str,name:&str)->Value{json!({"id":id,"name":name,"artists":[{"id":1,"name":format!("Artist {id}")}],"album":{"id":2,"name":format!("Album {id}")},"durationMs":1,"sourceRef":{"kind":"online","providerId":"qq","mediaId":id}})}
#[test]
fn remote_queue_rules_match_upstream_fixture(){
 let f:Value=serde_json::from_str(include_str!("fixtures/remote-queue-fixture.json")).unwrap();
 let registry=OnlineMusicProviderRegistry::default();let queue=vec![mk("a","Song A"),mk("b","Song B"),mk("c","Song C")];
 assert_eq!(serde_json::to_value(build_remote_queue_items(&registry,&queue,SourceState::Enabled,"Unavailable","Video","Source not enabled")).unwrap(),f["items"]);
 for(cmd,want)in [json!({"type":"queue-play"}),json!({"type":"queue-play-next"}),json!({"type":"queue-move-to-end"}),json!({"type":"queue-remove"}),json!({"type":"volume"})].iter().zip(f["commandTypes"].as_array().unwrap()){assert_eq!(is_remote_queue_command(cmd),want.as_bool().unwrap())}
 let key=get_playback_song_key(&queue[1]);
 let resolves=[json!({"key":key,"index":1}),json!({"key":key,"index":0}),json!({"key":"missing","index":2})];
 for(input,want)in resolves.iter().zip(f["resolve"].as_array().unwrap()){assert_eq!(resolve_remote_queue_index(&queue,input),want.as_i64().unwrap() as isize)}
 let display=get_playback_song_key(&queue[1]);let playing=get_playback_song_key(&queue[2]);
 for row in f["plans"].as_array().unwrap(){let idx=queue.iter().position(|song|get_playback_song_key(song)==row["key"].as_str().unwrap()).unwrap();let command=json!({"type":row["type"],"key":row["key"],"index":idx});assert_eq!(plan_remote_queue_command(&queue,&command,false,Some(&display),Some(&playing)),row["out"].as_i64().unwrap() as isize,"{row}")}
 for (kind,want) in ["queue-play","queue-play-next","queue-move-to-end","queue-remove"].iter().zip(f["readOnlyPlans"].as_array().unwrap()){let command=json!({"type":kind,"key":get_playback_song_key(&queue[0]),"index":0});assert_eq!(plan_remote_queue_command(&queue,&command,true,Some(&display),Some(&playing)),want.as_i64().unwrap() as isize)}
}
