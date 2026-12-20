use folia_mods::{FoliumSongRefPool,can_shuffle_folium_queue,folium_playback_state_projection};
use folia_core::OnlineLikeCapabilities;
use serde_json::{Value,json};
fn row<'a>(f:&'a Value,label:&str)->&'a Value{f["rows"].as_array().unwrap().iter().find(|r|r["label"]==label).unwrap()}
fn song(id:i64)->Value{json!({"id":id,"name":format!("song {id}")})}
fn caps(_:&str)->OnlineLikeCapabilities{OnlineLikeCapabilities{registered:false,source_has_likes:false,can_like_song:false,can_dislike_song:false,provider_label:String::new()}}
fn canon(v:&Value)->Value{match v{Value::Number(n)=>{let x=n.as_f64().unwrap();if x.fract()==0.0{json!(x as i64)}else{v.clone()}},Value::Array(a)=>Value::Array(a.iter().map(canon).collect()),Value::Object(o)=>Value::Object(o.iter().map(|(k,v)|(k.clone(),canon(v))).collect()),_=>v.clone()}}
#[test]
fn folium_host_actions_match_upstream_fixture(){
 let f:Value=serde_json::from_str(include_str!("fixtures/folium-hostactions-fixture.json")).unwrap();
 for(label,len,fm,stage)in [("one",1,false,false),("fm",2,true,false),("stage",2,false,true),("ok",2,false,false)]{assert_eq!(can_shuffle_folium_queue(len,fm,stage),row(&f,label)["out"].as_bool().unwrap() ,"{label}")}
 let base=|player:&str,loading:bool,duration:Value,current:Value|json!({"currentSong":current,"transitionDisplay":null,"playerState":player,"isLoadingToPlay":loading,"duration":duration,"activePlaybackContext":"main"});
 let mut pool=FoliumSongRefPool::default();
 let s1=base("IDLE",true,json!(42),song(1));assert_eq!(canon(&folium_playback_state_projection(&s1,12.5,false,false,1,&mut pool,caps)),canon(&row(&f,"statePlayingLoading")["out"]));
 let s2=base("PAUSED",false,json!(f64::NAN),song(1));assert_eq!(canon(&folium_playback_state_projection(&s2,12.5,false,false,1,&mut pool,caps)),canon(&row(&f,"statePausedNan")["out"]));
 let s3=base("IDLE",false,json!(0),Value::Null);assert_eq!(canon(&folium_playback_state_projection(&s3,12.5,false,false,0,&mut pool,caps)),canon(&row(&f,"stateNone")["out"]));
}
