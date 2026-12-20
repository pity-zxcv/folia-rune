use base64::{Engine as _,engine::general_purpose::STANDARD};
use serde_json::{Map,Value,json};

pub fn net_unavailable(context:&str)->Value{json!({"name":"Error","message":format!("net-unavailable-in-{context}-context")})}
pub fn net_failure(error:Option<&str>)->Value{json!({"name":"Error","message":error.unwrap_or("net-fetch-failed")})}

/// Request-init rewrite of `folium.net.fetch`: source mods may ask for bytes and sessions; ordinary mods cannot.
pub fn prepare_fetch_init(init:&Value,is_source:bool)->Value{
    let Some(object)=init.as_object()else{return json!({})};
    let mut out=Map::new();
    for (key,value) in object{
        if key!="responseType"&&key!="session"{out.insert(key.clone(),value.clone());}
    }
    if is_source{
        if init.get("responseType").and_then(Value::as_str)==Some("arrayBuffer"){out.insert("responseType".into(),json!("base64"));}
        if let Some(session)=init.get("session").and_then(Value::as_str){out.insert("session".into(),json!(session));}
    }
    Value::Object(out)
}

#[derive(Clone,Debug,PartialEq)]
pub struct FoliumFetchResponseModel{
    pub ok:bool,
    pub status:u64,
    pub status_text:String,
    pub headers:Value,
    pub bytes:Option<Vec<u8>>,
}

fn raw_bytes(raw:&Value)->Vec<u8>{
    if let Some(text)=raw.get("bodyBase64").and_then(Value::as_str){
        STANDARD.decode(text).unwrap_or_default()
    }else{
        raw.get("body").and_then(Value::as_str).unwrap_or("").as_bytes().to_vec()
    }
}

pub fn fetch_response_text(raw:&Value)->String{
    if raw.get("bodyBase64").and_then(Value::as_str).is_some(){
        String::from_utf8_lossy(&raw_bytes(raw)).into_owned()
    }else{
        raw.get("body").and_then(Value::as_str).unwrap_or("").into()
    }
}

pub fn fetch_response_json(raw:&Value)->Result<Value,serde_json::Error>{serde_json::from_str(&fetch_response_text(raw))}

/// Response shape of a source mod; ordinary mods receive no `arrayBuffer` member at all.
pub fn build_fetch_response(raw:&Value,bytes:bool)->FoliumFetchResponseModel{
    let status=raw.get("status").and_then(Value::as_u64).unwrap_or(0);
    FoliumFetchResponseModel{
        ok:(200..300).contains(&status),
        status,
        status_text:raw.get("statusText").and_then(Value::as_str).unwrap_or("").into(),
        headers:raw.get("headers").cloned().unwrap_or_else(||json!({})),
        bytes:bytes.then(||raw_bytes(raw)),
    }
}
