use serde_json::Value;

#[derive(Clone,Debug,PartialEq,Eq)]
pub enum FoliumBackStep{ClosePanel,BackFromPlayer,BackFromWall,CloseHomeTab,BackCollection,CloseSearch,Ignored,NotTaken}

/// The page-navigation half of `stepFoliumHostBack`. DOM Escape dispatch is host input as `press_escape_taken`.
pub fn step_folium_host_back(view:&str,is_panel_open:bool,home_tab_active:bool,collection_open:bool,search_open:bool,press_escape_taken:bool,already_stepping:bool)->(bool,FoliumBackStep){
    if already_stepping{return (false,FoliumBackStep::Ignored)}
    if press_escape_taken{return (true,FoliumBackStep::Ignored)}
    if view=="player"{
        return (true,if is_panel_open{FoliumBackStep::ClosePanel}else{FoliumBackStep::BackFromPlayer})
    }
    if view=="lattice"{return (true,FoliumBackStep::BackFromWall)}
    if home_tab_active{return (true,FoliumBackStep::CloseHomeTab)}
    if collection_open{return (true,FoliumBackStep::BackCollection)}
    if search_open{return (true,FoliumBackStep::CloseSearch)}
    (false,FoliumBackStep::NotTaken)
}

pub fn folium_back_step_name(step:&FoliumBackStep)->&'static str{match step{FoliumBackStep::ClosePanel=>"closePanel",FoliumBackStep::BackFromPlayer=>"player",FoliumBackStep::BackFromWall=>"wall",FoliumBackStep::CloseHomeTab=>"homeTab",FoliumBackStep::BackCollection=>"collection",FoliumBackStep::CloseSearch=>"search",FoliumBackStep::Ignored=>"ignored",FoliumBackStep::NotTaken=>"notTaken"}}
pub fn step_folium_host_back_from_state(state:&Value,press_escape_taken:bool,already_stepping:bool)->(bool,FoliumBackStep){
    step_folium_host_back(state.get("view").and_then(Value::as_str).unwrap_or("home"),state.get("isPanelOpen").and_then(Value::as_bool).unwrap_or(false),state.get("homeTabActive").and_then(Value::as_bool).unwrap_or(false),state.get("collectionOpen").and_then(Value::as_bool).unwrap_or(false),state.get("searchOpen").and_then(Value::as_bool).unwrap_or(false),press_escape_taken,already_stepping)
}
