use serde_json::{Value,json};
pub fn settings_panel(surface_kind:&str,label_key:&str,top:f64,width:f64,height:f64)->Value{json!({"kind":"synthetic","rect":{"left":0.5,"top":top,"width":width,"height":height,"anchorX":"center"},"role":"surface","surfaceKind":surface_kind,"labelKey":label_key})}
pub fn settings_region(rect:&Value,label_key:&str)->Value{json!({"kind":"relative","from":"panel","rect":rect,"role":"region","labelKey":label_key})}
