use serde_json::{Value,json};

fn translated(translate:&impl Fn(&str)->String,key:&str,fallback:&str)->String{
    let value=translate(key);if value.is_empty(){fallback.to_owned()}else{value}
}
pub fn build_lyric_style_window_entries(input:&Value,window_path:&str,translate:impl Fn(&str)->String)->Vec<Value>{
    let page_label=|section:&str|{
        let key=input.pointer(&format!("/sectionKeys/{section}")).and_then(Value::as_str).unwrap_or("");
        translate(key)
    };
    let mut out=Vec::new();
    for section in input.get("sections").and_then(Value::as_array).cloned().unwrap_or_default().iter().filter_map(Value::as_str){
        out.push(json!({"sectionId":"appearance","targetId":null,"workWindowSection":section,"label":page_label(section),"path":window_path}));
    }
    for entry in input.get("styles").and_then(Value::as_array).cloned().unwrap_or_default(){
        out.push(json!({"sectionId":"appearance","targetId":null,"workWindowSection":"visualizer","label":translated(&translate,entry.get("labelKey").and_then(Value::as_str).unwrap_or(""),entry.get("labelFallback").and_then(Value::as_str).unwrap_or("")),"path":format!("{window_path} › {}",page_label("visualizer"))}));
    }
    for entry in input.get("backgrounds").and_then(Value::as_array).cloned().unwrap_or_default(){
        out.push(json!({"sectionId":"appearance","targetId":null,"workWindowSection":"background","label":translated(&translate,entry.get("labelKey").and_then(Value::as_str).unwrap_or(""),entry.get("labelFallback").and_then(Value::as_str).unwrap_or("")),"path":format!("{window_path} › {}",page_label("background"))}));
    }
    out
}
