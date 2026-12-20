use serde_json::Value;

pub fn folium_locale_file_url(locales:Option<&str>,client_url:Option<&str>,language:&str)->Option<String> {
    let mut folder=locales.unwrap_or("");
    if let Some(rest)=folder.strip_prefix('.'){folder=rest}
    let folder=folder.trim_start_matches('/').trim_end_matches('/');
    if folder.is_empty(){return None}
    let client=client_url?;
    if !client.starts_with("folia-mod://"){return None}
    let rest=&client["folia-mod://".len()..];
    let slash=rest.find('/')?;
    let origin=&client[.."folia-mod://".len()+slash+1];
    Some(format!("{}{}/{}.json",origin,folder,language))
}

pub struct FoliumLocaleLoad {
    pub requested:Vec<String>,
    pub added:Vec<(String,String,Value)>,
    pub unload_languages:Vec<String>,
}

/// Synchronous model of the deterministic part of locale loading. Async fetch/i18n storage is a host boundary.
pub fn load_folium_mod_locales_with(
    mod_id:&str,
    locales:Option<&str>,
    client_url:Option<&str>,
    languages:&[String],
    mut fetch:impl FnMut(&str)->Option<Value>,
)->FoliumLocaleLoad {
    let namespace=crate::folium_mod_text_namespace(mod_id);
    let mut out=FoliumLocaleLoad{requested:Vec::new(),added:Vec::new(),unload_languages:Vec::new()};
    for language in languages.iter().filter(|language|language.as_str()!="cimode") {
        let Some(url)=folium_locale_file_url(locales,client_url,language) else{continue};
        out.requested.push(url.clone());
        let Some(resources)=fetch(&url) else{continue};
        if resources.is_object() {
            out.added.push((language.clone(),namespace.clone(),resources));
            out.unload_languages.push(language.clone());
        }
    }
    out
}
