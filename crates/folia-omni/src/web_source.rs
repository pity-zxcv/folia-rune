use serde_json::{Map,Value,json};

pub fn folium_mod_text_namespace(mod_id:&str)->String{format!("folium-mod/{mod_id}")}
pub fn web_no_main_error(mod_id:&str,name:&str)->String{format!("[web] {mod_id}: no main entry on the web for {name}")}

/// The built-in source `ModRuntimeInfo` the web helper synthesizes from a source package manifest.
pub fn web_source_runtime_info(manifest:&Value)->Value{
    let mut out=Map::new();
    for key in ["id","name","version"]{out.insert(key.into(),manifest.get(key).cloned().unwrap_or(Value::Null));}
    out.insert("author".into(),Value::Null);
    out.insert("description".into(),Value::Null);
    out.insert("permissions".into(),json!([]));
    out.insert("status".into(),json!("loaded"));
    out.insert("error".into(),Value::Null);
    out.insert("enabled".into(),json!(true));
    out.insert("trustStale".into(),json!(false));
    out.insert("signature".into(),json!({"status":"builtin","reason":null,"keyId":null,"keyLabel":null,"signedAt":null}));
    out.insert("devSource".into(),json!(false));
    out.insert("experimental".into(),json!([]));
    out.insert("embedOrigins".into(),json!([]));
    out.insert("folia".into(),Value::Null);
    out.insert("hasMain".into(),json!(false));
    out.insert("clientUrl".into(),Value::Null);
    out.insert("folium".into(),json!(2));
    out.insert("tier".into(),json!("builtin"));
    out.insert("kind".into(),json!("source"));
    out.insert("contexts".into(),Value::Null);
    out.insert("locales".into(),json!("locales"));
    let sources=manifest.get("sources").and_then(Value::as_array).cloned().unwrap_or_default().iter().map(|source|json!({
        "id":source.get("id").cloned().unwrap_or(Value::Null),
        "localId":source.get("id").cloned().unwrap_or(Value::Null),
        "name":source.get("name").cloned().unwrap_or(Value::Null),
        "state":"enabled",
        "keepForMatching":source.get("keepForMatching").and_then(Value::as_bool)==Some(true),
        "takeover":false,
        "requires":source.get("requires").cloned().unwrap_or_else(||json!([])),
    })).collect::<Vec<_>>();
    out.insert("sources".into(),json!(sources));
    Value::Object(out)
}

/// Exact `host`/`*.domain` matching of the web proxy cover list. Hostnames are lowercase URL hostnames.
pub fn web_cover_host_matches(hosts:&[String],hostname:&str)->bool{
    let hostname=hostname.to_ascii_lowercase();
    hosts.iter().any(|host|{
        let host=host.to_ascii_lowercase();
        if let Some(suffix)=host.strip_prefix("*."){hostname.ends_with(&format!(".{suffix}"))}else{hostname==host}
    })
}

pub fn web_cover_rule_fields(provider:&str)->Value{
    json!({"provider":provider,"sized":null,"identity":null,"original":null,"requestedSize":null})
}

///  of the platform entry points: Vite's value is ignored in test mode, then an empty value falls back to process env.
pub fn web_api_base(mode:&str,vite_value:Option<&str>,process_value:Option<&str>)->String{
    let first=if mode!="test"{vite_value.unwrap_or("")}else{""};
    if first.is_empty(){process_value.unwrap_or("").to_string()}else{first.to_string()}
}

pub const KUGOU_WEB_MD5_ABC:&str="900150983cd24fb0d6963f7d28e17f72";
