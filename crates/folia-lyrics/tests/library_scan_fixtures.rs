use folia_lyrics::{compile_rule,run_library_scan_worker,scan_library_song,start_library_scan,CompiledRule,LineRule,RuleShape,LIBRARY_ROWS,LIBRARY_SCAN_PARTIAL_MS};
use serde_json::{Value,json};
fn rule(id:&str,shape:RuleShape,text:&str,extra:Option<(&str,bool)>)->CompiledRule{let mut r=LineRule{id:id.into(),on:true,shape,text:text.into(),colon:None,edges_only:None};if let Some((key,val))=extra{if key=="colon"{r.colon=Some(val)}else{r.edges_only=Some(val)}}CompiledRule{regex:compile_rule(&r).unwrap(),rule:r}}
#[test]
fn lyric_library_scan_matches_upstream_fixture(){
 let fixture:Value=serde_json::from_str(include_str!("fixtures/library-scan-fixture.json")).unwrap();
 assert_eq!(LIBRARY_ROWS,fixture["rows"].as_u64().unwrap()as usize);
 let items=vec![rule("contains",RuleShape::Contains,"chorus",None),rule("prefix",RuleShape::Starts,"op",Some(("colon",true))),rule("midword",RuleShape::Contains,"middle",None),rule("written",RuleShape::Written,r"special\d+",None)];
 let lines=|prefix:&str|(0..10).map(|i|if i==0{"OP: opening".to_string()}else if i==4{"middle chorus here".to_string()}else if i==7{"chorus tail".to_string()}else{format!("{prefix} line {i}")}).collect::<Vec<_>>();
 let songs=vec![json!({"key":"a","title":"Song A","lines":lines("a")}),json!({"key":"b","title":"Song B","lines":lines("b")}),json!({"key":"c","title":null,"lines":["quiet","nothing","plain","calm","plain","quiet","nothing","plain","calm","last"]})];
 let on_rules=vec![rule("contains",RuleShape::Contains,"chorus",None),rule("prefix",RuleShape::Starts,"op",Some(("colon",true))),rule("midword",RuleShape::Contains,"middle",None)];
 let mut scan=start_library_scan(&["contains","prefix","midword","written"],songs.len());
 for song in &songs{scan_library_song(&mut scan,song,&items,&on_rules)}
 assert_eq!(serde_json::to_string_pretty(&scan).unwrap(),serde_json::to_string_pretty(&fixture["scan"]).unwrap());
}

#[test]
fn worker_loop_posts_upstream_partials_and_completion(){
 assert_eq!(LIBRARY_SCAN_PARTIAL_MS,1000);
 let items=vec![rule("contains",RuleShape::Contains,"chorus",None),rule("prefix",RuleShape::Starts,"op",Some(("colon",true)))];
 let song=|key:&str|json!({"key":key,"title":null,"lines":["quiet","chorus","calm","last"]});
 let songs=vec![song("a"),song("b"),song("c")];
 let mut times=[0,999,1000,1001,3000,3000].into_iter();
 let mut posted=Vec::new();
 let final_scan=run_library_scan_worker(&songs,&items,&["prefix","contains"],||times.next().unwrap(),|scan|posted.push(scan.clone()));
 assert_eq!(posted.len(),3);
 assert_eq!(posted[0]["checked"],2);
 assert_eq!(posted[0]["complete"],false);
 assert_eq!(posted[1]["checked"],3);
 assert_eq!(posted[1]["complete"],false);
 assert_eq!(posted[2]["complete"],true);
 assert_eq!(posted[2],final_scan);
 assert_eq!(final_scan["checked"],3);
}
