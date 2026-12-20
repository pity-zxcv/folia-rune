use folia_mods::{FoliumDispatchPlayer, FoliumExternalDispatch, folium_item_kinds, folium_route_of_answer, project_folium_audio_source, project_folium_replacement, project_folium_song_availability};
use serde_json::{Value, json};
use std::cell::RefCell;
use std::rc::Rc;

fn now(value:&Value,_:&str)->String { value.as_str().map(|value|format!("now:{value}")).unwrap_or_default() }
fn normalize_numbers(value:&Value)->Value {
    match value {
        Value::Number(number)=>number.as_f64().and_then(|number|(number.fract()==0.0).then(||Value::from(number as i64))).unwrap_or_else(||value.clone()),
        Value::Array(items)=>Value::Array(items.iter().map(normalize_numbers).collect()),
        Value::Object(object)=>Value::Object(object.iter().map(|(key,value)|(key.clone(),normalize_numbers(value))).collect()),
        _=>value.clone(),
    }
}

struct Player { name:&'static str, events:Rc<RefCell<Vec<String>>> }
impl Player {
    fn push(&self,event:String){self.events.borrow_mut().push(event)}
}
impl FoliumDispatchPlayer for Player {
    fn can_play(&mut self,_:&Value)->bool{self.push(format!("{}.canPlay",self.name));true}
    fn prepare_next(&mut self,_:&Value){self.push(format!("{}.prepareNext",self.name))}
    fn is_prepared(&mut self,_:&Value)->bool{self.push(format!("{}.isPrepared",self.name));false}
    fn play(&mut self,song:&Value,_:f64){self.push(format!("{}.play:{}",self.name,song["id"].as_str().unwrap()))}
    fn adopt(&mut self,song:&Value){self.push(format!("{}.adopt:{}",self.name,song["id"].as_str().unwrap()))}
    fn pause(&mut self){self.push(format!("{}.pause",self.name))}
    fn resume(&mut self){self.push(format!("{}.resume",self.name))}
    fn seek(&mut self,seconds:f64){self.push(format!("{}.seek:{}",self.name,if seconds.fract()==0.0{format!("{}",seconds as i64)}else{seconds.to_string()}))}
    fn set_volume(&mut self,volume:f64){self.push(format!("{}.volume:{}",self.name,volume))}
    fn set_repeat_one(&mut self,enabled:bool){self.push(format!("{}.repeat:{}",self.name,enabled))}
    fn status(&mut self,song:&Value){self.push(format!("{}.status:{}",self.name,song["id"].as_str().unwrap()))}
}

#[test]
fn playback_adapter_matches_upstream_fixture() {
    let fixture:Value=serde_json::from_str(include_str!("fixtures/playback-adapter-fixture.json")).expect("fixture");
    assert_eq!(project_folium_song_availability(&json!({"state":"playable","label":"Playable","extra":1}),now),fixture["availability"]);
    assert_eq!(project_folium_song_availability(&json!({"state":"bad","reason":"bad","label":"Bad"}),now),fixture["availabilityBad"]);
    let audio=json!({"url":"https://x","quality":"high","expiresAt":1,"replayGain":{"track":-1},"preview":true,"clipStartMs":5});
    assert_eq!(normalize_numbers(&project_folium_audio_source(&audio,"standard",1700000000000.0).unwrap()),fixture["audio"]);
    let replacement=json!({"song":{"id":"r","title":"Replacement"},"label":"Because"});
    assert_eq!(normalize_numbers(&project_folium_replacement("host",&replacement,now).unwrap()),fixture["replacement"]);
    let sparse=json!({"url":"https://x","quality":"weird","expiresAt":null,"replayGain":null,"preview":false});
    assert_eq!(normalize_numbers(&project_folium_audio_source(&sparse,"lossless",1700000000000.0).unwrap()),fixture["audioSparse"]);
    assert_eq!(json!(project_folium_audio_source(&json!({"url":""}),"standard",1700000000000.0)),fixture["audioInvalid"]);

    let routes=vec!["external".to_owned(),"surface".to_owned()];
    assert_eq!(json!(folium_route_of_answer(&["surface".into()],Some("external")).unwrap()),fixture["routeSingle"]);
    let routed=["x","surface","bad"].iter().map(|id|{
        let answer=match *id{"surface"=>Some("surface"),"bad"=>Some("audio"),_=>Some("external")};
        folium_route_of_answer(&routes,answer).unwrap()
    }).collect::<Vec<_>>();
    assert_eq!(json!(routed),fixture["routes"]);
    assert_eq!(json!(folium_route_of_answer(&routes,None).unwrap()),fixture["routeNoDef"]);
    assert_eq!(json!(folium_route_of_answer(&[],Some("external"))),fixture["routeEmpty"]);

    let kinds=json!({"episode":{"lyrics":"own","likable":true,"reported":false},"song":{"lyrics":"own"},"bad":"x","":{"lyrics":"own"},"podcast":{"lyrics":"bad","likable":false,"extra":1},"plain":{}});
    assert_eq!(json!(folium_item_kinds(&kinds)),fixture["itemKinds"]);
    assert_eq!(json!(folium_item_kinds(&json!({"song":{},"bad":null}))),fixture["itemKindsEmpty"]);
    assert_eq!(json!(folium_item_kinds(&Value::Null)),fixture["itemKindsNull"]);

    let events=Rc::new(RefCell::new(Vec::new()));
    let mut external=Player{name:"external",events:events.clone()};
    let mut surface=Player{name:"surface",events:events.clone()};
    let route=|song:&Value| if song["id"].as_str()==Some("s"){"surface".to_string()}else{"external".to_string()};
    let s=json!({"id":"s"});let x=json!({"id":"x"});
    let can_play;
    let is_prepared;
    {
        let mut dispatch=FoliumExternalDispatch::new(&mut external,&mut surface,"external");
        can_play=dispatch.can_play(&s,route);
        dispatch.prepare_next(&s,route);
        is_prepared=dispatch.is_prepared(&s,route);
        dispatch.play(&s,0.0,route);
        dispatch.pause();dispatch.resume();dispatch.seek(9.0);dispatch.set_volume(0.5);dispatch.set_repeat_one(true);
        dispatch.adopt(&x,route);
        dispatch.pause();
        dispatch.play(&x,0.0,route);
    }
    assert_eq!(json!({"canPlay":can_play,"isPrepared":is_prepared,"events":events.borrow().clone()}),fixture["dispatch"]);
}
