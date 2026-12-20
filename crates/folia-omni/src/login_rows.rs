use serde_json::{Value,json};

pub fn login_row_status(provider:&Value)->&'static str{
    if provider.pointer("/availability/configured").and_then(Value::as_bool)!=Some(true){return "off"}
    if provider.get("requiresAccount").and_then(Value::as_bool)==Some(false){return "accountless"}
    if provider.get("status").and_then(Value::as_str)==Some("authenticated"){return "signed-in"}
    if provider.get("status").and_then(Value::as_str)==Some("unknown")||provider.get("hydration").and_then(Value::as_str)==Some("loading"){return "checking"}
    if provider.get("error").and_then(Value::as_str)==Some("auth-required"){"ran-out"}else{"signed-out"}
}
fn rank(status:&str)->i64{match status{"signed-in"=>1,"ran-out"=>2,_=>3}}
pub fn order_login_rows(providers:&[Value],first_id:Option<&str>)->Vec<Value>{
    let mut rows=providers.iter().enumerate().filter(|(_,provider)|provider.pointer("/availability/reason").and_then(Value::as_str)!=Some("runtime-unavailable")).map(|(index,provider)|(index,provider,provider.get("providerId").and_then(Value::as_str)==first_id,login_row_status(provider))).collect::<Vec<_>>();
    rows.sort_by(|a,b|{let ar=if a.2{0}else{rank(a.3)};let br=if b.2{0}else{rank(b.3)};ar.cmp(&br).then(a.0.cmp(&b.0))});
    rows.into_iter().map(|(_,provider,_,_)|provider.clone()).collect()
}
pub fn login_pill_provider(providers:&[Value],active_provider_id:&str)->Value{
    let rows=order_login_rows(providers,Some(active_provider_id));
    rows.iter().find(|row|login_row_status(row)!="off").or_else(||rows.first()).cloned().unwrap_or(Value::Null)
}
pub fn login_pill_name_unfolds(before:&Value,now:&Value)->bool{
    before.get("known").and_then(Value::as_bool)==Some(true)&&(before.get("shownId")!=now.get("shownId")||(before.get("signedIn").and_then(Value::as_bool)!=Some(true)&&now.get("signedIn").and_then(Value::as_bool)==Some(true)))
}
pub fn login_pill_seen_next(before:&Value,now:&Value,landing:bool)->Value{
    if landing{json!({"seen":before,"unfolds":false})}else{json!({"seen":now,"unfolds":login_pill_name_unfolds(before,now)})}
}
pub fn login_step_text(step:&str,in_browser:bool)->&'static str{
    match step{"start"=>if in_browser{"login.stepStartBrowser"}else{"login.stepStartCode"},"open"=>"login.stepOpen","wait"=>if in_browser{"login.stepWaitBrowser"}else{"login.stepWaitPhone"},"check"=>"login.stepCheck",_=>"login.stepAccount"}
}
pub fn login_case_text(case_id:&str)->Value{
    let (title,note)=match case_id{
        "code-expired"=>("login.caseCodeExpired",None),"expired-after-scan"=>("login.caseNotConfirmed",Some("login.caseCodeExpired")),"browser-unfinished"=>("login.caseUnfinished",None),"not-authorized"=>("login.caseNotAuthorized",None),"unreachable"=>("login.caseUnreachable",Some("login.noteCheckNetwork")),"no-answer"=>("login.caseNoAnswer",Some("login.noteCheckNetwork")),"refused"=>("login.caseRefused",Some("login.noteRetryLater")),"retry-later"=>("login.caseRetryLater",None),"device-limit"=>("login.caseDeviceLimit",Some("login.noteDeviceLimit")),"wrong-scan-app"=>("login.caseWrongScanApp",Some("login.noteWrongScanApp")),"local-service-stopped"=>("login.caseLocalService",None),"local-service-unavailable"=>("login.caseLocalService",None),"cannot-listen"=>("login.caseCannotListen",None),"no-browser"=>("login.caseNoBrowser",None),"browser-still-open"=>("login.caseBrowserStillOpen",Some("login.noteCloseBrowser")),"browser-closed-early"=>("login.caseBrowserClosedEarly",None),"browser-unread"=>("login.caseBrowserUnread",None),"browser-not-opened"=>("login.caseBrowserNotOpened",None),"account-not-read"=>("login.caseAccountNotRead",None),_=>("login.caseUnknown",Some("login.noteUnknown")),
    };
    let mut out=json!({"title":title});if let Some(note)=note{out["note"]=json!(note)}out
}
pub fn login_kind_text(kind:&str)->&'static str{match kind{"A"=>"login.kindUnfinished","B"=>"login.kindUnreachable","C"=>"login.kindRefused","D"=>"login.kindLocalService","E"=>"login.kindBrowser","F"=>"login.kindAccount",_=>"login.kindUnknown"}}
