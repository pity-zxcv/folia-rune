use serde_json::{Value,json};

pub fn is_drawn_here(electron_only:bool,available:Option<bool>,is_electron:bool)->bool{(is_electron||!electron_only)&&available!=Some(false)}
pub fn settings_option(group:&Value,id:&str,label_key:&str,electron_only:Option<bool>,available:Option<bool>)->Value{
    let mut row=json!({"id":id,"labelKey":label_key,"group":group});
    if let Some(electron_only)=electron_only{row["electronOnly"]=json!(electron_only)}
    if let Some(available)=available{row["available"]=json!(available)}
    row
}
