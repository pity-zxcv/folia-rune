use serde_json::{Value,json};

pub const KIT_FAST:f64=0.12;pub const KIT_MOVE:f64=0.22;pub const KIT_UNFOLD:f64=0.3;pub const KIT_SHOW:f64=0.48;pub const KIT_FLASH:f64=2.2;pub const KIT_TOOLTIP_DELAY:f64=0.4;pub const KIT_CONFIRM:f64=1.6;
pub const KIT_EASE_OUT:[f64;4]=[0.22,1.0,0.36,1.0];pub const KIT_EASE_STANDARD:[f64;4]=[0.4,0.0,0.2,1.0];pub const KIT_EASE_IN_OUT:[f64;4]=[0.65,0.0,0.35,1.0];
fn trim(number:f64)->String{let mut text=number.to_string();while text.contains('.')&&text.ends_with('0'){text.pop();}if text.ends_with('.'){text.pop();}text}
fn bezier(points:[f64;4])->String{format!("cubic-bezier({}, {}, {}, {})",trim(points[0]),trim(points[1]),trim(points[2]),trim(points[3]))}
fn seconds(value:f64,reduced:bool)->String{if reduced{"0s".into()}else{format!("{}s",trim(value))}}
pub fn kit_motion_tokens(reduced:bool)->Value{json!({"--st-dur-fast":seconds(KIT_FAST,reduced),"--st-dur-move":seconds(KIT_MOVE,reduced),"--st-dur-unfold":seconds(KIT_UNFOLD,reduced),"--st-dur-show":seconds(KIT_SHOW,reduced),"--st-ease-out":bezier(KIT_EASE_OUT),"--st-ease-standard":bezier(KIT_EASE_STANDARD),"--st-ease-in-out":bezier(KIT_EASE_IN_OUT)})}
pub fn kit_transition(duration:&str,reduced:bool)->Value{let base=match duration{"fast"=>KIT_FAST,"move"=>KIT_MOVE,"unfold"=>KIT_UNFOLD,_=>0.0};json!({"duration":if reduced{0.0}else{base},"ease":KIT_EASE_OUT})}

pub fn settings_nav_group_specs()->Value{json!([
{"id":"interface","labelKey":"options.settingsGroupInterface","sections":[{"id":"appearance","labelKey":"options.settingsPageAppearance","electronOnly":false},{"id":"player","labelKey":"options.settingsPagePlayer","electronOnly":false},{"id":"home","labelKey":"options.settingsPageHome","electronOnly":false},{"id":"graphics","labelKey":"options.settingsPageGraphics","electronOnly":false}]},
{"id":"music","labelKey":"options.settingsGroupMusic","sections":[{"id":"playback","labelKey":"options.settingsPagePlayback","electronOnly":false},{"id":"lyrics","labelKey":"options.settingsPageLyrics","electronOnly":false},{"id":"localLibrary","labelKey":"options.settingsPageLocalLibrary","electronOnly":false},{"id":"sources","labelKey":"options.settingsPageSources","electronOnly":true}]},
{"id":"app","labelKey":"options.settingsGroupApp","sections":[{"id":"general","labelKey":"options.settingsPageGeneral","electronOnly":false},{"id":"interaction","labelKey":"options.settingsPageInteraction","electronOnly":false},{"id":"integration","labelKey":"options.settingsPageIntegration","electronOnly":false},{"id":"ai","labelKey":"options.settingsPageAi","electronOnly":true},{"id":"storage","labelKey":"options.settingsPageStorage","electronOnly":false},{"id":"desktop","labelKey":"options.settingsPageDesktop","electronOnly":true},{"id":"remote","labelKey":"options.settingsPageRemote","electronOnly":true}]},
{"id":"advanced","labelKey":"options.settingsGroupAdvanced","sections":[{"id":"mods","labelKey":"options.settingsPageMods","electronOnly":true},{"id":"developer","labelKey":"options.settingsPageDeveloper","electronOnly":false}]}
])}
pub fn build_settings_nav_groups(is_electron:bool,translate:impl Fn(&str)->String)->Vec<Value>{
    let mut groups=Vec::new();
    for group in settings_nav_group_specs().as_array().unwrap(){
        let mut items=Vec::new();
        for section in group["sections"].as_array().unwrap(){
            if !section["electronOnly"].as_bool().unwrap()||is_electron{items.push(json!({"id":section["id"],"label":translate(section["labelKey"].as_str().unwrap())}))}
        }
        if !items.is_empty(){groups.push(json!({"id":group["id"],"label":translate(group["labelKey"].as_str().unwrap()),"items":items}))}
    }
    groups
}
pub fn flatten_settings_nav_items(groups:&[Value])->Vec<Value>{groups.iter().flat_map(|group|group["items"].as_array().cloned().unwrap_or_default()).collect()}
pub fn find_settings_nav_item(groups:&[Value],id:&str)->Value{flatten_settings_nav_items(groups).into_iter().find(|item|item["id"].as_str()==Some(id)).unwrap_or(Value::Null)}
