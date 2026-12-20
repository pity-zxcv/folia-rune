use folia_mods::{FoliumStatus, WriteEffect, describe_error};
use serde_json::{Value,json};

fn error(message:&str)->Value{json!({"name":"Error","message":message})}
fn projection(rows:Vec<Value>)->Vec<Value>{rows.into_iter().map(|row|json!({"where":row["where"],"count":row["count"]})).collect()}
fn notices(items:&[Option<(String,Option<String>)>],slow:&[Option<(String,&str)>])->Vec<Value>{
 let mut out=Vec::new();
 for item in items.iter().flatten(){out.push(json!([item.0,item.1]))}
 for item in slow.iter().flatten(){out.push(json!([item.0,item.1]))}
 out
}
#[test]
fn status_machine_matches_upstream_fixture(){
 let fixture:Value=serde_json::from_str(include_str!("fixtures/status-fixture.json")).unwrap();
 let mut status=FoliumStatus::default();
 let first=status.record("sm","place one",&error("first"),None,1_000_000);
 assert_eq!(first.write,WriteEffect::Written);
 assert_eq!(first.log_line.as_deref(),Some("[Folium:sm] place one: first"));
 assert_eq!(json!(status.issues("sm")),fixture["initial"]["issues"]);
 assert_eq!(json!(status.store_issues("sm")),fixture["initial"]["store"]);
 let second=status.record("sm","place one",&json!("second"),None,1_000_100);
 assert_eq!(second.write,WriteEffect::ScheduleIn(900));
 assert_eq!(second.log_line,None);
 assert_eq!(json!(status.issues("sm")),fixture["repeatBeforeFlush"]["issues"]);
 assert_eq!(json!(status.store_issues("sm")),fixture["repeatBeforeFlush"]["store"]);
 status.flush("sm",1_001_100);
 assert_eq!(json!(status.issues("sm")),fixture["repeatAfterFlush"]["issues"]);
 assert_eq!(json!(status.store_issues("sm")),fixture["repeatAfterFlush"]["store"]);
 status.record("sm","long",&error(&"x".repeat(600)),None,1_002_000);
 assert_eq!(describe_error(&error(&"x".repeat(600))).len() as u64,fixture["longMessage"].as_u64().unwrap());
 for i in 0..55{status.record("sm",&format!("p{i}"),&error(&format!("e{i}")),None,1_003_000);}
 assert_eq!(json!(projection(status.issues("sm"))),fixture["placeRows"]);
 assert_eq!(status.issues("sm").len() as u64,fixture["placeCount"].as_u64().unwrap());
 let other=status.issues("sm").into_iter().find(|row|row["where"]=="other places").unwrap();
 assert_eq!(json!({"where":other["where"],"count":other["count"]}),fixture["other"]);
 let (_outcome,notice)=status.report_fault("sm","mount fault",&error("bad mount"),Some("visualizer"),1_004_000,true);
 assert_eq!(json!([vec![json!([notice.as_ref().unwrap().0,notice.as_ref().unwrap().1])]][0]),fixture["faultOnce"]["notices"]);
 let (_outcome,none)=status.report_fault("sm","mount fault2",&error("bad again"),Some("visualizer"),1_004_100,true);
 assert!(none.is_none());
 let slow=status.announce_slow_start("sm",true);
 let slow_again=status.announce_slow_start("sm",true);
 assert!(slow_again.is_none());
 assert_eq!(json!([json!([notice.as_ref().unwrap().0,notice.as_ref().unwrap().1]),json!([slow.as_ref().unwrap().0,slow.as_ref().unwrap().1])]),fixture["slowNotices"]);
 assert_eq!(status.set_muted("sm",true),Some(vec!["sm".into()]));
 let (_outcome,muted_notice)=status.report_fault("sm","muted fault",&error("muted"),Some("start"),1_005_000,true);
 assert!(muted_notice.is_none());
 assert_eq!(serde_json::to_string(&status.muted_notices()).unwrap(),fixture["muted"]["stored"]);
 assert_eq!(status.is_muted("sm"),fixture["muted"]["isMuted"]);
 assert_eq!(status.set_muted("sm",false),Some(Vec::<String>::new()));
 let (_outcome,unmuted_notice)=status.report_fault("sm","unmuted fault",&error("unmuted"),Some("start"),1_005_100,true);
 assert_eq!(unmuted_notice,Some(("sm".into(),Some("start".into()))));
 assert_eq!(serde_json::to_string(&status.muted_notices()).unwrap(),fixture["unmuted"]["stored"]);
 assert_eq!(status.is_muted("sm"),fixture["unmuted"]["isMuted"]);
 status.clear("sm");
 assert_eq!(json!(status.issues("sm")),fixture["cleared"]["issues"]);
 assert!(status.store_issues("sm").is_empty());
}
