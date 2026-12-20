use serde_json::{Value,json};

pub const MODS_QUERY_FILTERS:[&str;9]=["installed","updates","enabled","disabled","builtin","source","beta","awesome","expired"];

pub fn parse_mods_query(input:&str)->Value{
    let mut filters=Vec::<&str>::new();let mut category=None;let mut words=Vec::new();
    for raw in input.split_whitespace(){
        let token=raw.to_lowercase();
        if let Some(id)=token.strip_prefix("@category:"){if !id.is_empty(){category=Some(id.to_string())}continue}
        if token.starts_with('@'){
            let filter=&token[1..];
            if MODS_QUERY_FILTERS.contains(&filter){if !filters.contains(&filter){filters.push(match filter{"installed"=>"installed","updates"=>"updates","enabled"=>"enabled","disabled"=>"disabled","builtin"=>"builtin","source"=>"source","beta"=>"beta","awesome"=>"awesome","expired"=>"expired",_=>unreachable!()})}continue}
        }
        words.push(token);
    }
    json!({"filters":filters,"category":category,"words":words})
}
pub fn is_empty_mods_query(query:&Value)->bool{
    query.get("filters").and_then(Value::as_array).is_some_and(Vec::is_empty)&&query.get("category").is_some_and(Value::is_null)&&query.get("words").and_then(Value::as_array).is_some_and(Vec::is_empty)
}
pub fn toggle_mods_query_token(input:&str,token:&str)->String{
    let parts=input.split_whitespace().collect::<Vec<_>>();
    let lower=token.to_lowercase();
    if parts.iter().any(|part|part.to_lowercase()==lower){return parts.iter().filter(|part|part.to_lowercase()!=lower).copied().collect::<Vec<_>>().join(" ")}
    let kept=if lower.starts_with("@category:"){parts.iter().filter(|part|!part.to_lowercase().starts_with("@category:")).copied().collect::<Vec<_>>()}else{parts};
    std::iter::once(token).chain(kept).collect::<Vec<_>>().join(" ")
}
