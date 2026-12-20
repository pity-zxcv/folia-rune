use serde_json::{Value,json};

pub fn filter_login_rows(rows:&[Value],query:&str,shown_name:impl Fn(&Value)->String)->Vec<Value>{
    let wanted=query.trim().to_lowercase();
    if wanted.is_empty(){return rows.to_vec()}
    rows.iter().filter(|row|{
        format!("{}\n{}\n{}",row["shortName"].as_str().unwrap_or(""),row["displayName"].as_str().unwrap_or(""),shown_name(row)).to_lowercase().contains(&wanted)
    }).cloned().collect()
}

pub fn login_row_leads_to(status:&str)->Option<&'static str>{
    match status{"off"=>None,"signed-in"=>Some("account"),"accountless"=>Some("accountless"),_=>Some("sign-in")}
}

pub fn login_account_view(status:Option<&str>,has_user:bool)->&'static str{
    if status!=Some("signed-in"){"gone"}else if has_user{"user"}else{"nameless"}
}

pub fn login_scene(lead:Option<&str>,phase:Option<&str>,in_browser:bool,failed:bool,has_login_form:bool,setup:bool)->&'static str{
    let Some(lead)=lead else{return "none"};
    if setup{return "setup"}
    if lead=="account"||lead=="accountless"{return if lead=="account"{"account"}else{"accountless"}}
    if failed{return "failed"}
    if lead=="sign-in"&&has_login_form{return "form"}
    match phase{
        Some("choosing-method")=>"methods",
        Some("ready")=>"browser-ready",
        Some("waiting")=>if in_browser{"browser"}else{"code"},
        Some("scanned")=>"scanned",
        Some("confirmed")=>"reading",
        Some("checking")=>"checking",
        _=>"preparing",
    }
}

pub fn login_scene_headline(scene:&str,in_browser:bool)->&'static str{
    match scene{
        "none"=>"login.choosePlatform",
        "account"|"accountless"=>"name",
        "methods"=>"home.loginMethodTitle",
        "preparing"=>if in_browser{"home.loginBrowserLoading"}else{"title"},
        "browser"=>"home.loginCodeWaiting",
        "scanned"=>"home.qrScanned",
        "reading"=>"login.readingAccount",
        "checking"=>"login.checkingAccount",
        "failed"=>"case",
        _=>"title",
    }
}

fn default_case_note(case:&str)->Option<&'static str>{
    match case{
        "expired-after-scan"=>Some("login.caseCodeExpired"),
        "unreachable"|"no-answer"=>Some("login.noteCheckNetwork"),
        "refused"=>Some("login.noteRetryLater"),
        "device-limit"=>Some("login.noteDeviceLimit"),
        "wrong-scan-app"=>Some("login.noteWrongScanApp"),
        "browser-still-open"=>Some("login.noteCloseBrowser"),
        "unknown"=>Some("login.noteUnknown"),
        _=>None,
    }
}

pub fn login_failure_note_key(case_id:&str,case_notes:Option<&Value>)->Option<String>{
    case_notes.and_then(|notes|notes.get(case_id)).and_then(Value::as_str).filter(|note|!note.is_empty()).map(str::to_owned).or_else(||default_case_note(case_id).map(str::to_owned))
}

pub fn login_failure_quote(message:Option<&str>,code:Option<&str>,restart_service:bool,service_error:Option<&str>)->Value{
    if let Some(message)=message.filter(|message|!message.is_empty()){
        let mut out=serde_json::Map::new();out.insert("text".into(),json!(message));
        if let Some(code)=code.filter(|code|!code.is_empty()){out.insert("code".into(),json!(code));}
        return Value::Object(out)
    }
    if let Some(code)=code.filter(|code|!code.is_empty()){return json!({"text":code})}
    if restart_service{if let Some(error)=service_error.filter(|error|!error.is_empty()){return json!({"text":error})}}
    Value::Null
}

pub fn login_step_marks(scene:&str,in_browser:bool,checks:bool)->Value{
    let mut marks=if in_browser{vec!["browser","account"]}else{vec!["code","phone","account"]};
    if checks{marks.push("check")}
    let current=match scene{
        "preparing"|"code"|"browser"=>Some(0),
        "scanned"=>Some(1),
        "reading"=>marks.iter().position(|mark|*mark=="account"),
        "checking"=>Some(marks.len()-1),
        _=>None,
    };
    current.map_or(Value::Null,|current|json!({"marks":marks,"current":current}))
}
