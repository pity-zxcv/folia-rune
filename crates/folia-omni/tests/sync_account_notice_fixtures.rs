use folia_omni::sync_account_status_message;
use serde_json::Value;
#[test]
fn sync_account_notice_matches_upstream_fixture(){
 let fixture:Value=serde_json::from_str(include_str!("fixtures/sync-account-fixture.json")).unwrap();
 for status in ["synced","ran-out","failed","already-syncing","not-signed-in"]{
  let expected=&fixture[status]["messages"][0];
  let actual=sync_account_status_message(status);
  if expected.is_null(){assert_eq!(actual,Value::Null)}else{assert_eq!(&actual,expected)}
 }
}
