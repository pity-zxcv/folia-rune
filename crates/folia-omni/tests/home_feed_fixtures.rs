use folia_omni::settle_home_feed;
use serde_json::{Value,json};
fn err(message:&str)->Value{json!({"name":"Error","message":message})}
fn abort()->Value{json!({"name":"AbortError","message":"aborted"})}
fn run(sections:[Result<Vec<Value>,Value>;3])->Value{match settle_home_feed(sections){Ok(value)=>json!({"value":value,"error":null}),Err(error)=>json!({"value":null,"error":error})}}
#[test]
fn home_feed_matches_upstream_fixture(){
 let fixture:Value=serde_json::from_str(include_str!("fixtures/home-feed-fixture.json")).unwrap();
 assert_eq!(run([Ok(vec![json!({"id":"fm"})]),Ok(vec![json!({"id":"daily"})]),Ok(vec![json!({"id":"col"})])]),fixture["success"]);
 assert_eq!(run([Err(err("fm bad")),Ok(vec![json!({"id":"daily"})]),Err(err("col bad"))]),fixture["partial"]);
 assert_eq!(run([Err(err("fm bad")),Err(err("daily bad")),Err(err("col bad"))]),fixture["allFailed"]);
 assert_eq!(run([Err(abort()),Err(err("daily bad")),Ok(vec![json!({"id":"col"})])]),fixture["abortFirst"]);
 assert_eq!(run([Err(err("fm bad")),Err(abort()),Err(err("col bad"))]),fixture["abortSecond"]);
 assert_eq!(run([Ok(vec![]),Ok(vec![]),Ok(vec![])]),fixture["missing"]);
}
