use folia_mods::FoliumMountView;
use serde_json::Value;
use std::cell::RefCell;
#[test]
fn folium_mount_view_shape_and_release_match_upstream_fixture(){
 let f:Value=serde_json::from_str(include_str!("fixtures/folium-view-fixture.json")).unwrap();
 let mut view=FoliumMountView::new(true,true,true,true,&["other","plain"]);
 assert_eq!(view.shape["keys"],f["shape"]["keys"]);assert_eq!(view.shape["lyricKeys"],f["shape"]["lyricKeys"]);assert_eq!(view.shape["playbackKeys"],f["shape"]["playbackKeys"]);assert_eq!(view.shape["frozen"],Value::Bool(true));assert_eq!(view.shape["settingsFrozen"],Value::Bool(true));
 let events=RefCell::new(Vec::<String>::new());let attach=|name:&'static str|{
  let events=&events;move |_gated|{events.borrow_mut().push(format!("{name}:attach"));let id=events.borrow().len();id }
 };
 let listener=7;
 let context=view.on_change.as_mut().unwrap();let a1=context.subscribe(listener,attach("context")).unwrap();let a2=context.subscribe(listener,attach("context")).unwrap();
 let lyric=view.lyric_time.as_mut().unwrap().subscribe(listener,attach("lyric")).unwrap();
 let playback=view.playback_time.as_mut().unwrap().subscribe(listener,attach("playback")).unwrap();
 let settings=view.settings.as_mut().unwrap().subscribe(listener,attach("settings")).unwrap();
 let names=events.borrow().iter().map(|x|x.replace(":attach","")).collect::<Vec<_>>();assert_eq!(names,vec!["context","context","lyric","playback","settings"]);
 assert_eq!(a1.0,a2.0);assert_ne!(lyric.0,settings.0);
 let _=playback;let mut owned2=FoliumMountView::new(true,true,true,true,&["other","plain"]);let c=owned2.on_change.as_mut().unwrap().subscribe(listener,attach("context")).unwrap();let l=owned2.lyric_time.as_mut().unwrap().subscribe(listener,attach("lyric")).unwrap();let se=owned2.settings.as_mut().unwrap().subscribe(listener,attach("settings")).unwrap();let offs=owned2.release();assert_eq!(offs,vec![c.1,l.1,se.1]);
}
