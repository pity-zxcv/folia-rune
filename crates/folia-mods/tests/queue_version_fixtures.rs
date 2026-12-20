use folia_mods::FoliumQueueVersions;
use serde_json::{Value,json};
fn song(id:&str)->Value{json!({"id":id,"sourceRef":{"kind":"online","providerId":"p","mediaId":id}})}
#[test]
fn queue_version_matches_upstream_fixture(){
 let fixture:Value=serde_json::from_str(include_str!("fixtures/queue-version-fixture.json")).unwrap();
 let mut versions=FoliumQueueVersions::new("hujg1l");
 let a=vec![song("1")];let copy=vec![song("1")];let b=vec![song("2")];
 let v1=versions.read(&a,1,"default");
 assert_eq!(versions.read(&a,1,"default")==v1,fixture["sameArray"].as_bool().unwrap());
 assert_eq!(versions.read(&copy,2,"default")==v1,fixture["sameKeys"].as_bool().unwrap());
 let vb=versions.read(&b,3,"default");
 assert_eq!(vb!=v1,fixture["changedKeys"].as_bool().unwrap());
 assert_eq!(versions.read(&b,3,"stage")!=vb,fixture["kindChanged"].as_bool().unwrap());
 versions.reset();
 let replaced=vec![song("x")];
 let vr=versions.record_replace(&replaced,4,"default","mod-a");
 assert_eq!(vr==versions.read(&replaced,4,"default"),fixture["replace"]["sameAsRead"].as_bool().unwrap());
 assert_eq!(versions.take_change(&replaced,4,"default"),fixture["replace"]["take"]);
 assert_eq!(versions.take_change(&replaced,4,"default"),fixture["takeAgain"]);
 let vrecord=versions.record_replace(&replaced,4,"default","mod-b");
 versions.drop_writer();
 assert_eq!(versions.take_change(&replaced,4,"default"),fixture["afterDrop"]);
 assert_eq!(vrecord==fixture["afterDrop"]["version"].as_str().unwrap(),fixture["afterDropMatchesVersion"].as_bool().unwrap());
}
