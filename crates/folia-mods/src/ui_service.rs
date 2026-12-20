use serde_json::{Value,json};
use url::Url;

fn error(message:String)->Value{json!({"name":"Error","message":message})}

pub const DEFAULT_EMBED_ALLOW:[&str;4]=["autoplay","encrypted-media","picture-in-picture","fullscreen"];
pub const EMBED_SANDBOX:&str="allow-scripts allow-same-origin allow-presentation allow-forms";
pub const EMBED_REFERRER_POLICY:&str="strict-origin-when-cross-origin";

#[derive(Clone,Debug,Eq,PartialEq)]
pub struct EmbedSpec{pub src:String,pub title:String,pub allow:String}

/// All pre-DOM checks of `ui.embed`, in upstream order: permission, URL syntax, declared https origin, container.
pub fn validate_embed(permissions:&[String],origins:&[String],url_text:&str,title:Option<&str>,allow:Option<&[String]>,container_valid:bool)->Result<EmbedSpec,Value>{
    if !permissions.iter().any(|permission|permission=="net.embed"){return Err(error("permission-denied:net.embed".into()))}
    let Ok(parsed)=Url::parse(url_text)else{return Err(error(format!("embed-invalid-url:{url_text}")))};
    let origin=parsed.origin().ascii_serialization();
    if parsed.scheme()!="https"||!origins.iter().any(|declared|declared==&origin){
        return Err(error(format!("embed-origin-not-declared:{origin} (add it to \"embedOrigins\" in mod.json)")))
    }
    if !container_valid{return Err(error("embed requires a container element".into()))}
    Ok(EmbedSpec{
        src:parsed.to_string(),
        title:title.map(str::to_string).unwrap_or_else(||parsed.host_str().unwrap_or("").into()),
        allow:allow.map(|items|items.join("; ")).unwrap_or_else(||DEFAULT_EMBED_ALLOW.join("; ")),
    })
}

pub fn player_panel_tab(mod_id:&str,tab_id:Option<&str>)->Option<String>{tab_id.map(|tab|format!("folium:{mod_id}:{tab}"))}
pub fn validate_navigate(view:&str)->Result<(),Value>{
    if view=="home"||view=="player"{Ok(())}else{Err(error(format!("ui.navigate: unknown view \"{view}\"")))}
}
pub fn validate_home_tab(tab_registered:bool,tab_id:&str)->Result<String,Value>{
    if tab_registered{Ok(tab_id.into())}else{Err(error(format!("home-tab-not-registered:{tab_id}")))}
}
pub fn ui_unavailable(context:&str)->Value{error(format!("ui-unavailable-in-{context}-context"))}
