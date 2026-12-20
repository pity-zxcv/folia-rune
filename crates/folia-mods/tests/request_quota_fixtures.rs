use folia_mods::{ANSWER_WITHIN_MS, FoliumRequestQuota, FoliumSourceOrigin, HOLD_AT_MOST_MS, PER_MOD_AT_ONCE, PER_MOD_PER_MINUTE, PER_SOURCE_AT_ONCE, PER_SOURCE_PER_MINUTE, QuotaStart, WINDOW_MS};
use serde_json::Value;

#[test]
fn request_quota_ledger_matches_upstream_fixture(){
 let fixture:Value=serde_json::from_str(include_str!("fixtures/request-quota-fixture.json")).unwrap();
 assert_eq!(PER_MOD_PER_MINUTE,120);assert_eq!(PER_MOD_AT_ONCE,8);assert_eq!(PER_SOURCE_PER_MINUTE,240);assert_eq!(PER_SOURCE_AT_ONCE,8);
 assert_eq!(WINDOW_MS,60_000);assert_eq!(ANSWER_WITHIN_MS,30_000);assert_eq!(HOLD_AT_MOST_MS,120_000);
 let mut quota=FoliumRequestQuota::default();let now=1_000;
 let mut accepted=0;for _ in 0..120{let admission=quota.submit("minute-mod","minute-p",FoliumSourceOrigin::Host,true,now,false);if admission.1==QuotaStart::Started{accepted+=1;quota.finish(admission.0);}}
 assert_eq!(accepted,fixture["modMinute"]["accepted"].as_u64().unwrap() as usize);
 assert_eq!(quota.submit("minute-mod","minute-p",FoliumSourceOrigin::Host,true,now,false).1,QuotaStart::RateLimited);
 assert_eq!(fixture["modMinute"]["rate"]["code"],"rate-limited");
 let mut quota=FoliumRequestQuota::default();
 let mut accepted=0;for index in 0..240{let admission=quota.submit(&format!("m{}",index%3),"shared-p",FoliumSourceOrigin::Host,true,now,false);if admission.1==QuotaStart::Started{accepted+=1;quota.finish(admission.0);}}
 assert_eq!(accepted,fixture["sourceMinute"]["accepted"].as_u64().unwrap() as usize);
 assert_eq!(quota.submit("m4","shared-p",FoliumSourceOrigin::Host,true,now,false).1,QuotaStart::RateLimited);
 let mut quota=FoliumRequestQuota::default();
 let ids=(0..10).map(|_|quota.submit("queue-mod","queue-p",FoliumSourceOrigin::Host,false,now,false)).collect::<Vec<_>>();
 let started=ids.iter().filter(|(_,state)|*state==QuotaStart::Started).count();
 assert_eq!(started,fixture["beforeRelease"].as_array().unwrap().len());
 assert_eq!(ids[8].1,QuotaStart::Queued);assert_eq!(ids[9].1,QuotaStart::Queued);
 assert_eq!(quota.finish(ids[0].0),vec![ids[8].0]);
 assert_eq!(fixture["afterRelease"].as_array().unwrap().len(),9);
 let mut quota=FoliumRequestQuota::default();
 let started=(0..20).filter(|_|quota.submit("mod-origin","mod-p",FoliumSourceOrigin::Mod,false,now,false).1==QuotaStart::Started).count();
 assert_eq!(started,fixture["modOriginStarted"].as_u64().unwrap() as usize);
 let mut quota=FoliumRequestQuota::default();
 let started=(0..130).filter(|_|quota.submit_gate("owner","owned-p",FoliumSourceOrigin::Host,true,now,false).1==QuotaStart::Started).count();
 assert_eq!(started,fixture["ownedStarted"].as_u64().unwrap() as usize);
}
