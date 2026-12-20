use serde_json::{Value,json};
use url::Url;

pub const FOLIA_ISSUES_URL:&str="https://github.com/chthollyphile/folia-major/issues";
pub const COMPOUND_ISSUES_URL:&str="https://github.com/chthollyphile/folium-compound/issues";

pub fn https_link_of(value:&Value)->Option<String>{
    let text=value.as_str()?;
    if text.encode_utf16().count()>512{return None}
    let url=Url::parse(text).ok()?;
    (url.scheme()=="https"&&url.username().is_empty()&&url.password().is_none()).then(||url.to_string())
}

pub fn issues_url_of(repository:&Value)->Option<String>{
    let link=https_link_of(repository)?;
    let url=Url::parse(&link).ok()?;
    let host=url.host_str()?.to_lowercase();
    let suffix=match host.as_str(){"github.com"|"codeberg.org"=>"/issues","gitlab.com"=>"/-/issues",_=>return None};
    let parts=url.path().split('/').filter(|part|!part.is_empty()).collect::<Vec<_>>();
    if parts.len()<2{return None}
    let repo=if parts[1].to_ascii_lowercase().ends_with(".git"){&parts[1][..parts[1].len()-4]}else{parts[1]};
    Some(format!("https://{}/{}/{}{}",host,parts[0],repo,suffix))
}
fn from_links(bugs:Option<&Value>,repository:Option<&Value>)->Option<String>{
    bugs.and_then(https_link_of).or_else(||repository.and_then(issues_url_of)).or_else(||repository.and_then(https_link_of))
}

pub fn mod_feedback_of(installed:Option<&Value>,market:Option<&Value>,awesome:Option<&Value>)->Value{
    if let Some(awesome)=awesome{
        return json!({"url":from_links(awesome.get("bugs"),awesome.get("url")),"repository":awesome.get("url").and_then(https_link_of),"owner":"author"});
    }
    if installed.is_some_and(|installed|installed.get("tier").and_then(Value::as_str)==Some("builtin")||installed.pointer("/signature/status").and_then(Value::as_str)==Some("builtin")){
        return json!({"url":FOLIA_ISSUES_URL,"repository":null,"owner":"folia"});
    }
    let repository=installed.and_then(|value|value.get("repository")).and_then(https_link_of).or_else(||market.and_then(|value|value.get("repository")).and_then(https_link_of));
    let own=installed.and_then(|installed|from_links(installed.get("bugs"),installed.get("repository")));
    if own.is_some(){return json!({"url":own,"repository":repository,"owner":"author"})}
    let listed=market.and_then(|market|from_links(market.get("bugs"),market.get("repository")));
    if listed.is_some(){return json!({"url":listed,"repository":repository,"owner":"author"})}
    if market.and_then(|market|market.get("origin")).and_then(Value::as_str)==Some("official"){
        return json!({"url":COMPOUND_ISSUES_URL,"repository":repository,"owner":"compound"});
    }
    json!({"url":null,"repository":repository,"owner":null})
}
