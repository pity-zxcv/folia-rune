use folia_omni::{END_TOLERANCE_SEC, ExternalStatusEffect, ExternalStatusSession, REPEAT_WRAP_SLACK_SEC, announce_external_playback, apply_external_status};
use serde_json::{Value,json};

fn status(position_ms:f64,is_playing:bool,extra:Value)->Value{
 let mut out=json!({"mediaId":"123","isPlaying":is_playing,"positionMs":position_ms,"durationMs":200000.0,"ended":false});
 if let (Some(target),Some(source))=(out.as_object_mut(),extra.as_object()){for (key,value) in source{target.insert(key.clone(),value.clone());}}
 out
}
fn begin(initial:&Value,loop_one:bool)->ExternalStatusSession{
 let mut session=ExternalStatusSession::default();session.sampled_position=Some(0.0);
 assert_eq!(apply_external_status(&mut session,initial,true,loop_one,loop_one),ExternalStatusEffect::BeforeAnnouncement);
 announce_external_playback(&mut session,loop_one);
 session
}

#[test]
fn external_status_transitions_match_upstream_fixture(){
 let fixture:Value=serde_json::from_str(include_str!("fixtures/external-status-fixture.json")).unwrap();
 assert_eq!(END_TOLERANCE_SEC,0.75);assert_eq!(REPEAT_WRAP_SLACK_SEC,3.0);
 let initial=status(10_000.0,true,json!({}));
 let mut normal=begin(&initial,false);
 assert!(normal.playing);
 assert_eq!(apply_external_status(&mut normal,&initial,true,false,false),ExternalStatusEffect::Playing{went_round:false,resumed:false});
 assert!(normal.prefetch_ready);
 assert_eq!(apply_external_status(&mut normal,&status(40_000.0,false,json!({})),true,false,false),ExternalStatusEffect::Paused);
 assert!(!normal.playing&&!normal.prefetch_ready);
 assert_eq!(apply_external_status(&mut normal,&status(200_000.0,false,json!({"ended":true})),true,false,false),ExternalStatusEffect::Ended{replayed:false});
 assert!(normal.ended);
 assert_eq!(fixture["normal"]["frames"][1]["paused"],true);
 assert_eq!(fixture["normal"]["frames"][2]["playerState"],"PAUSED");
 assert_eq!(fixture["normal"]["events"].as_array().unwrap().iter().filter(|event|event.as_str()==Some("ended")).count(),1);

 let mut foreign=begin(&initial,false);
 apply_external_status(&mut foreign,&initial,true,false,false);
 assert_eq!(apply_external_status(&mut foreign,&status(10_000.0,true,json!({"mediaId":"other"})),false,false,false),ExternalStatusEffect::ForeignTrack);
 assert!(foreign.foreign&&!foreign.playing&&!foreign.prefetch_ready);
 assert_eq!(fixture["foreign"]["pauseCalls"],1);

 let mut looping=begin(&initial,true);
 apply_external_status(&mut looping,&initial,true,true,true);
 assert_eq!(apply_external_status(&mut looping,&status(200_000.0,false,json!({"ended":true})),true,true,true),ExternalStatusEffect::Ended{replayed:true});
 assert!(looping.playing&&!looping.ended&&!looping.prefetch_ready);
 assert_eq!(fixture["loopEnd"]["frames"][1]["position"],0);
 assert_eq!(fixture["loopEnd"]["playCalls"],2);
 assert_eq!(apply_external_status(&mut looping,&status(1_000.0,true,json!({})),true,true,true),ExternalStatusEffect::Playing{went_round:false,resumed:false});

 let mut wrap=begin(&initial,true);
 apply_external_status(&mut wrap,&initial,true,true,true);
 assert_eq!(apply_external_status(&mut wrap,&status(199_000.0,true,json!({})),true,true,true),ExternalStatusEffect::Playing{went_round:false,resumed:false});
 assert_eq!(apply_external_status(&mut wrap,&status(500.0,true,json!({})),true,true,true),ExternalStatusEffect::Playing{went_round:true,resumed:false});
 assert_eq!(fixture["wrap"]["frames"][2]["position"],0.5);

 let starting_initial=status(0.0,false,json!({"starting":true}));
 let mut starting=begin(&starting_initial,false);
 assert!(!starting.playing);
 assert_eq!(apply_external_status(&mut starting,&starting_initial,true,false,false),ExternalStatusEffect::Starting);
 assert!(!starting.playing&&!starting.prefetch_ready);
 assert_eq!(apply_external_status(&mut starting,&status(1_000.0,true,json!({"starting":false})),true,false,false),ExternalStatusEffect::Playing{went_round:false,resumed:true});
 assert_eq!(fixture["starting"]["frames"][1]["playerState"],"PLAYING");
}
