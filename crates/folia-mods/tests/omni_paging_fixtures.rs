use folia_mods::{FoliumOmniList,FoliumOmniPaging};
use serde_json::{Value,json};
use std::cell::RefCell;

fn norm(value:&Value)->Value{match value{Value::Number(n)=>json!(n.as_f64().unwrap()),Value::Array(a)=>Value::Array(a.iter().map(norm).collect()),Value::Object(o)=>Value::Object(o.iter().map(|(k,v)|(k.clone(),norm(v))).collect()),v=>v.clone()}}
#[test]
fn omni_paging_matches_upstream_fixture(){
 let fixture:Value=serde_json::from_str(include_str!("fixtures/omni-paging-fixture.json")).unwrap();
 let list=FoliumOmniList{method:"x".into(),provider_id:"p".into(),subject:"q".into()};
 let mut paging=FoliumOmniPaging::new();
 let calls=RefCell::new(Vec::new());
 let answers=RefCell::new(vec![json!({"items":[1,2,3,4],"nextOffset":4,"hasMore":true,"total":10}),json!({"items":[5],"hasMore":false,"total":12})]);
 let mut fetch=|limit:usize,offset:f64,_basis:&Value|{calls.borrow_mut().push(json!({"limit":limit,"offset":offset}));answers.borrow_mut().remove(0)};
 let p1=paging.read_page(&list,json!("basis"),None,2,&mut fetch,None).unwrap();
 assert_eq!(norm(&p1),norm(&fixture["first"]["page"]));
 assert_eq!(norm(&json!(calls.borrow().clone())),norm(&fixture["first"]["calls"]));
 assert_eq!(paging.peek_list(p1["nextCursor"].as_str().unwrap()),Some(&list));
 let p2=paging.read_page(&list,json!("other"),p1["nextCursor"].as_str(),99,&mut fetch,None).unwrap();
 assert_eq!(norm(&p2),norm(&fixture["second"]["page"]));
 assert_eq!(norm(&json!(calls.borrow().clone())),norm(&fixture["second"]["calls"]));
 let p3=paging.read_page(&list,json!("other"),p2["nextCursor"].as_str(),99,&mut fetch,None).unwrap();
 assert_eq!(norm(&p3),norm(&fixture["third"]["page"]));
 assert_eq!(norm(&json!(calls.borrow().clone())),norm(&fixture["third"]["calls"]));
 let err=paging.read_page(&list,Value::Null,Some("missing"),2,&mut fetch,None).unwrap_err();
 assert_eq!(err,("Error".into(),"stale-ref".into()));

 let calls2=RefCell::new(Vec::new());
 let answers2=RefCell::new(vec![json!({"items":[0,"a","b","c"],"hasMore":true}),json!({"items":["d"],"hasMore":false})]);
 let mut fetch2=|limit:usize,offset:f64,_basis:&Value|{calls2.borrow_mut().push(json!({"limit":limit,"offset":offset}));answers2.borrow_mut().remove(0)};
 let keep=|item:&Value|item.is_string();
 let f1=paging.read_page(&list,Value::Null,None,2,&mut fetch2,Some(&keep)).unwrap();
 assert_eq!(norm(&f1),norm(&fixture["filteredFirst"]["page"]));
 let wrong=FoliumOmniList{subject:"other".into(),..list.clone()};
 let err=paging.read_page(&wrong,Value::Null,f1["nextCursor"].as_str(),2,&mut fetch2,Some(&keep)).unwrap_err();
 assert_eq!(err,("TypeError".into(),"invalid-arguments: cursor is for another list".into()));
 let f2=paging.read_page(&list,Value::Null,f1["nextCursor"].as_str(),2,&mut fetch2,Some(&keep)).unwrap();
 assert_eq!(norm(&f2),norm(&fixture["filteredSecond"]["page"]));
 assert_eq!(norm(&json!(calls2.borrow().clone())),norm(&fixture["filteredSecond"]["calls"]));
}
