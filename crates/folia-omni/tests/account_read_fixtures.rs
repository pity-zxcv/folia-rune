use folia_omni::{AccountReadTiming, HOME_WAIT_MS, HomeReadDecision, account_read_failed_patch, decide_home_read, first_playlist_page, liked_read_join_result, next_playlist_page, playlist_page_continues, who_retry_wait_ms};
use serde_json::Value;

#[test]
fn account_read_timing_and_paging_match_upstream_fixture(){
 let fixture:Value=serde_json::from_str(include_str!("fixtures/account-read-fixture.json")).unwrap();
 assert_eq!(HOME_WAIT_MS,fixture["homeWait"].as_u64().unwrap());
 assert_eq!(first_playlist_page(),(50,0));
 assert_eq!(next_playlist_page(50),(50,50));
 assert_eq!(fixture["successState"]["events"][0],serde_json::json!(["page",50,0]));
 assert_eq!(fixture["successState"]["events"][1],serde_json::json!(["page",50,50]));
 assert!(playlist_page_continues(0,true,50));
 assert!(!playlist_page_continues(50,false,100));
 assert!(!playlist_page_continues(50,true,50));
 assert!(playlist_page_continues(50,true,999));
 assert!(!playlist_page_continues(950,true,1000));
 assert!(!playlist_page_continues(950,true,1001));
 assert_eq!(who_retry_wait_ms(1),5_000);
 assert_eq!(who_retry_wait_ms(2),10_000);
 assert_eq!(who_retry_wait_ms(5),60_000);
 let timing=AccountReadTiming{whole_under_way:false,playlists_alone:0,playlists_began_at:None,who_unknown_at:Some(200_000),who_unknown_times:1};
 assert_eq!(decide_home_read(true,false,timing,200_000),HomeReadDecision::NotAsked);
 assert_eq!(decide_home_read(true,false,timing,204_999),HomeReadDecision::NotAsked);
 assert_eq!(decide_home_read(true,false,timing,205_000),HomeReadDecision::NotAsked);
 assert_eq!(decide_home_read(true,false,timing,205_001),HomeReadDecision::ReadWhole);
 assert_eq!(fixture["homeSoon"],"not asked");
 assert_eq!(fixture["homeBeforeFive"],"not asked");
 assert_eq!(fixture["homeAfterFive"],"unknown");
 let shown=AccountReadTiming{whole_under_way:false,playlists_alone:0,playlists_began_at:Some(100_000),who_unknown_at:None,who_unknown_times:0};
 assert_eq!(decide_home_read(true,true,shown,105_000),HomeReadDecision::NotAsked);
 assert_eq!(decide_home_read(true,true,shown,105_001),HomeReadDecision::ReadPlaylists);
 assert_eq!(decide_home_read(true,true,AccountReadTiming{playlists_alone:1,..shown},106_000),HomeReadDecision::NotAsked);
 assert_eq!(decide_home_read(true,true,AccountReadTiming{whole_under_way:true,..shown},106_000),HomeReadDecision::NotAsked);
 assert_eq!(account_read_failed_patch(false,"offline"),fixture["unknownState"]);
 assert!(liked_read_join_result(true,false));
 assert!(!liked_read_join_result(true,true));
 assert!(!liked_read_join_result(false,false));
}
