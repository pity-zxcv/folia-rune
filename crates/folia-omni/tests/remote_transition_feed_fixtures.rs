use folia_omni::RemoteTransitionFeedState;
use serde_json::{Value,json};
#[test]
fn remote_transition_feed_matches_upstream_fixture(){
 let f:Value=serde_json::from_str(include_str!("fixtures/remote-transition-feed-fixture.json")).unwrap();
 let mut feed=RemoteTransitionFeedState::new();let mut rows=Vec::new();
 let mut mark=|label:&str,feed:&RemoteTransitionFeedState,can:bool|rows.push(json!({"label":label,"read":feed.read(can)}));
 mark("initial",&feed,true);
 feed.announce(Some(&json!({"seconds":8,"crossover":0.4,"periodSec":0.5})),true,100000.0);mark("real",&feed,true);
 mark("blockedRead",&feed,false);
 feed.announce(Some(&json!({"seconds":9,"crossover":0.5,"periodSec":null})),false,100000.0);mark("blockedCue",&feed,false);
 mark("unblockedRead",&feed,true);
 feed.announce(Some(&json!({"seconds":7,"crossover":0.3,"periodSec":null,"preview":"ring"})),true,100000.0);mark("preview",&feed,true);
 feed.announce(None,true,100000.0);mark("ended",&feed,true);
 feed.announce(Some(&json!({"seconds":5,"crossover":0.2,"periodSec":null,"plain":true})),true,200000.0);mark("plain",&feed,true);
 mark("disposed",&feed,true);
 fn norm(value:&Value)->Value{match value{Value::Number(n)=>n.as_f64().map(Value::from).unwrap_or_else(||value.clone()),Value::Array(a)=>Value::Array(a.iter().map(norm).collect()),Value::Object(o)=>Value::Object(o.iter().map(|(k,v)|(k.clone(),norm(v))).collect()),_=>value.clone()}}
 assert_eq!(norm(&serde_json::to_value(rows).unwrap()),norm(&f));
}
