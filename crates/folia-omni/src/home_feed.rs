use serde_json::{Map,Value,json};

/// `getHomeFeed`'s three-way settled-result policy. Provider parallelism and async settling are host boundaries.
pub fn settle_home_feed(sections:[Result<Vec<Value>,Value>;3])->Result<Value,Value>{
    let failures=sections.iter().filter_map(|section|section.as_ref().err()).collect::<Vec<_>>();
    if let Some(abort)=failures.iter().find(|error|error.get("name").and_then(Value::as_str)==Some("AbortError")){return Err((*abort).clone())}
    if failures.len()==sections.len(){return Err(failures[0].clone())}
    let value=|index:usize|sections[index].as_ref().map(|items|json!(items)).unwrap_or_else(|_|json!([]));
    let mut out=Map::new();
    out.insert("personalFm".into(),value(0));
    out.insert("dailySongs".into(),value(1));
    out.insert("recommendedCollections".into(),value(2));
    if !failures.is_empty(){out.insert("partial".into(),json!(true));}
    Ok(Value::Object(out))
}
