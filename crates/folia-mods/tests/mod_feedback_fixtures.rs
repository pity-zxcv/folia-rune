use folia_mods::{https_link_of,issues_url_of,mod_feedback_of};
use serde_json::{Value,json};
#[test]
fn mod_feedback_matches_upstream_fixture(){
 let fixture:Value=serde_json::from_str(include_str!("fixtures/mod-feedback-fixture.json")).unwrap();
 for (input,key) in [("https://example.com/a b","normal"),("https://example.com","root"),("https://u:p@example.com/a","credentials"),("http://example.com/a","http"),("not a url","bad")]{assert_eq!(https_link_of(&json!(input)).map(Value::from).unwrap_or(Value::Null),fixture["links"][key])}
 let long=format!("https://example.com/{}","x".repeat(600));assert_eq!(https_link_of(&json!(long)).map(Value::from).unwrap_or(Value::Null),fixture["links"]["long"]);
 for (input,key) in [("https://github.com/owner/repo","github"),("https://github.com/owner/repo.git","githubGit"),("https://gitlab.com/group/sub/repo","gitlab"),("https://codeberg.org/o/r","codeberg"),("https://example.com/o/r","unknown"),("https://github.com/owner","shallow")]{assert_eq!(issues_url_of(&json!(input)).map(Value::from).unwrap_or(Value::Null),fixture["issues"][key],"{}",key)}
 let cases:Vec<(Option<Value>,Option<Value>,Option<Value>,&str)>=vec![
  (Some(json!({"tier":"builtin","signature":{"status":"none"},"bugs":"https://author.example/bugs","repository":"https://github.com/a/b"})),None,None,"builtin"),
  (Some(json!({"tier":"community","signature":{"status":"signed"},"bugs":"https://bugs.example/x","repository":"https://github.com/a/b"})),None,None,"authorBugs"),
  (Some(json!({"tier":"community","signature":{"status":"signed"},"repository":"https://github.com/a/b.git"})),None,None,"authorRepo"),
  (Some(json!({"tier":"community","signature":{"status":"signed"}})),Some(json!({"repository":"https://gitlab.com/g/s/r","bugs":null})),None,"marketFallback"),
  (None,Some(json!({"origin":"official","repository":"https://github.com/o/r"})),None,"official"),
  (None,None,Some(json!({"bugs":null,"url":"https://codeberg.org/a/b"})),"awesome"),
  (None,None,None,"none"),
 ];
 for (installed,market,awesome,key) in cases{assert_eq!(mod_feedback_of(installed.as_ref(),market.as_ref(),awesome.as_ref()),fixture[key],"{}",key)}
}
