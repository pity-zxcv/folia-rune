use folia_mods::{AccountSaltOutcome,FoliumAccountChangeTracker,FoliumAccountKeys,ACCOUNT_KEY_LENGTH,ACCOUNT_SALT_KEY,resolve_account_salt,valid_account_salt};
use serde_json::{Value,json};

fn summary(provider:&str,status:&str,user:Option<(&str,&str)>)->Value{
 json!({
  "providerId":provider,
  "status":status,
  "requiresAccount":true,
  "user":user.map(|(id,nickname)|json!({"id":id,"nickname":nickname})).unwrap_or(Value::Null)
 })
}

#[test]
fn account_change_tracker_matches_upstream_subscription_microtask_semantics(){
 let mut keys=FoliumAccountKeys::new("00112233445566778899aabbccddeeff");
 let mut tracker=FoliumAccountChangeTracker::new();
 tracker.prime(&[summary("qq","unknown",None)]);

 assert!(!tracker.accounts_notification(true),"same accounts object never schedules");
 assert!(tracker.accounts_notification(false));
 assert!(!tracker.accounts_notification(false),"multiple store writes coalesce into one microtask");

 let signed_in=summary("qq","ready",Some(("user-one","Listener")));
 let emitted=tracker.flush_scheduled(&[signed_in.clone()],true,&mut keys);
 assert_eq!(emitted.len(),1);
 assert_eq!(emitted[0]["providerId"],"qq");
 assert_eq!(emitted[0]["status"],"signed-in");
 assert_eq!(emitted[0]["user"]["nickname"],"Listener");
 assert_eq!(emitted[0]["accountKey"].as_str().unwrap().len(),ACCOUNT_KEY_LENGTH);
 assert!(!emitted[0]["accountKey"].as_str().unwrap().contains("user-one"));

 assert!(tracker.accounts_notification(false));
 assert!(tracker.flush_scheduled(&[signed_in.clone()],true,&mut keys).is_empty(),"status+user round-tripping to the same signature is silent");

 let other_user=summary("qq","ready",Some(("user-two","Other")));
 assert!(tracker.accounts_notification(false));
 assert!(tracker.flush_scheduled(&[other_user.clone()],false,&mut keys).is_empty(),"no listener means no event");
 assert!(tracker.accounts_notification(false));
 let emitted=tracker.flush_scheduled(&[signed_in],true,&mut keys);
 assert_eq!(emitted.len(),1,"the no-listener flush still advanced the baseline");
 assert_eq!(emitted[0]["user"]["nickname"],"Listener");
}

#[test]
fn first_seen_provider_is_a_baseline_not_a_change(){
 let mut keys=FoliumAccountKeys::new("00112233445566778899aabbccddeeff");
 let mut tracker=FoliumAccountChangeTracker::new();
 tracker.prime(&[]);
 let appeared=summary("netease","ready",Some(("42","New")));
 assert!(tracker.flush_scheduled(&[appeared],true,&mut keys).is_empty());
}

#[test]
fn account_salt_resolution_matches_upstream_storage_rules(){
 assert_eq!(ACCOUNT_SALT_KEY,"folia_folium_account_salt_v1");
 assert!(valid_account_salt("00112233445566778899aabbccddeeff"));
 assert!(!valid_account_salt("00112233445566778899AABBCCDEEFF"));
 assert!(!valid_account_salt("00112233445566778899aabbccddee"));

 let (salt,outcome)=resolve_account_salt(
  ||Ok::<_,()>("00112233445566778899aabbccddeeff".to_owned()),
  |_|panic!("a valid stored salt is never written"),
  ||panic!("a valid stored salt does not need randomness"),
 );
 assert_eq!((salt.as_str(),outcome),("00112233445566778899aabbccddeeff",AccountSaltOutcome::Stored));

 let mut written=None;
 let random=[0xab;16];
 let (salt,outcome)=resolve_account_salt(
  ||Ok::<_,()>(String::new()),
  |value|{written=Some(value.to_owned());Ok::<_,()>(())},
  ||random,
 );
 assert_eq!(salt,"abababababababababababababababab");
 assert_eq!(outcome,AccountSaltOutcome::GeneratedKept);
 assert_eq!(written.as_deref(),Some(salt.as_str()));

 let (salt,outcome)=resolve_account_salt(
  ||Err::<String,_>(()),
  |_|Err::<(),_>(()),
  ||[0;16],
 );
 assert_eq!((salt.as_str(),outcome),("00000000000000000000000000000000",AccountSaltOutcome::GeneratedTransient));
}
