use folia_omni::{NavidromeStableUrlSalts,navidrome_cover_art_url,navidrome_song_dto,navidrome_stream_url};
use serde_json::{Value,json};
fn row<'a>(f:&'a Value,label:&str)->&'a Value{f["rows"].as_array().unwrap().iter().find(|r|r["label"]==label).unwrap()}
fn canon(v:&Value)->Value{match v{Value::Number(n)=>{let x=n.as_f64().unwrap();if x.fract()==0.0{json!(x as i64)}else{v.clone()}},Value::Array(a)=>Value::Array(a.iter().map(canon).collect()),Value::Object(o)=>Value::Object(o.iter().map(|(k,v)|(k.clone(),canon(v))).collect()),_=>v.clone()}}
#[test]
fn navidrome_service_decisions_match_upstream_fixture(){
 let f:Value=serde_json::from_str(include_str!("fixtures/navidrome-service-fixture.json")).unwrap();let config=json!({"serverUrl":"https://music.example/base","username":"user name","passwordHash":"päss word"});let mut salts=NavidromeStableUrlSalts::default();let mut byte=0u8;let mut next=||{let out=(0..8).map(|_|{let b=byte;byte=byte.wrapping_add(1);format!("{b:02x}")}).collect::<String>();out};
 let first=navidrome_stream_url(&config,"song 1",None,&mut salts,&mut next);assert_eq!(first,row(&f,"firstStream")["url"].as_str().unwrap());
 let repeat=navidrome_stream_url(&config,"song 1",None,&mut salts,&mut next);assert_eq!(repeat,row(&f,"repeatStream")["url"].as_str().unwrap());
 let opus=navidrome_stream_url(&config,"song 1",Some("opus"),&mut salts,&mut next);assert_eq!(opus,row(&f,"opusStream")["url"].as_str().unwrap());
 let cover=navidrome_cover_art_url(&config,"cover 1",Some(600),&mut salts,&mut next);assert_eq!(cover,row(&f,"cover")["url"].as_str().unwrap());
 let song=json!({"id":"abc123def","title":"Title","artist":"Artist","album":"Album","duration":12.5,"coverArt":"cover 1","albumId":"al","artistId":"ar","path":"/x","bitRate":320,"suffix":"flac","contentType":"audio/flac","bitDepth":24,"samplingRate":96000,"channelCount":2,"starred":"2024-01-01","replayGain":{"trackGain":-7.5}});
 let dto=navidrome_song_dto(&config,&song,None,999,&mut salts,&mut next);assert_eq!(canon(&dto),canon(&row(&f,"song")["song"]));
}
