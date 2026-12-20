use serde_json::Value;

#[derive(Clone,Debug,PartialEq,Eq)]
pub struct ExecutePaletteCommand{pub id:String,pub execute_shortcut:Option<String>,pub scope:Option<String>,pub scope_owner:Option<String>}

pub type ExecuteShortcutIndex=Vec<(String,ExecutePaletteCommand)>;

pub enum ExecuteShortcutResolution{Exact(ExecutePaletteCommand),Prefix(Vec<ExecutePaletteCommand>),None}

pub fn normalize_execute_shortcut(value:&str)->String{value.trim().to_lowercase()}

fn scope_view(scope:Option<&str>)->Option<&'static str>{
    match scope{Some("player-surface")=>Some("player"),Some("lattice")=>Some("lattice"),Some("suite-chrome")=>Some("home"),_=>None}
}
fn scopes_are_disjoint(first:&ExecutePaletteCommand,second:&ExecutePaletteCommand)->bool{
    let first_view=scope_view(first.scope.as_deref());
    let second_view=scope_view(second.scope.as_deref());
    if first_view.is_some()&&second_view.is_some()&&first_view!=second_view{return true}
    first.scope.as_deref()==Some("suite-chrome")&&second.scope.as_deref()==Some("suite-chrome")&&first.scope_owner!=second.scope_owner
}

pub fn assert_execute_shortcuts_are_prefix_free(commands:&[ExecutePaletteCommand])->Result<(),String>{
    let mut claims=Vec::new();
    for command in commands{
        if let Some(raw)=&command.execute_shortcut{
            let shortcut=normalize_execute_shortcut(raw);
            if shortcut.is_empty(){return Err(format!("[CommandPalette] Command \"{}\" declares an empty executeShortcut",command.id))}
            claims.push((command,shortcut));
        }
    }
    for first_index in 0..claims.len(){
        for second_index in first_index+1..claims.len(){
            let (first_command,first)=&claims[first_index];let (second_command,second)=&claims[second_index];
            if scopes_are_disjoint(first_command,second_command){continue}
            if first==second{return Err(format!("[CommandPalette] Commands \"{}\" and \"{}\" both use execute shortcut \"{}\"",first_command.id,second_command.id,first))}
            if second.starts_with(first.as_str()){return Err(format!("[CommandPalette] Execute shortcut \"{}\" ({}) is a prefix of \"{}\" ({})",first,first_command.id,second,second_command.id))}
            if first.starts_with(second.as_str()){return Err(format!("[CommandPalette] Execute shortcut \"{}\" ({}) is a prefix of \"{}\" ({})",second,second_command.id,first,first_command.id))}
        }
    }
    Ok(())
}

pub fn build_execute_shortcut_index(commands:&[ExecutePaletteCommand])->ExecuteShortcutIndex{
    let mut index=Vec::new();
    for command in commands{
        if let Some(raw)=&command.execute_shortcut{
            let shortcut=normalize_execute_shortcut(raw);
            if let Some((_,existing))=index.iter_mut().find(|(key,_)|*key==shortcut){*existing=command.clone()}
            else{index.push((shortcut,command.clone()))}
        }
    }
    index
}

pub fn resolve_execute_shortcut(index:&ExecuteShortcutIndex,buffer:&str)->ExecuteShortcutResolution{
    let normalized=normalize_execute_shortcut(buffer);
    if normalized.is_empty(){return ExecuteShortcutResolution::Prefix(index.iter().map(|(_,command)|command.clone()).collect())}
    if let Some((_,command))=index.iter().find(|(shortcut,_)|shortcut==&normalized){return ExecuteShortcutResolution::Exact(command.clone())}
    let candidates=index.iter().filter(|(shortcut,_)|shortcut.starts_with(&normalized)).map(|(_,command)|command.clone()).collect::<Vec<_>>();
    if candidates.is_empty(){ExecuteShortcutResolution::None}else{ExecuteShortcutResolution::Prefix(candidates)}
}

pub fn execute_mode_surface_props(is_daylight:bool,theme:&Value,buffer:&str,resolution:&ExecuteShortcutResolution)->Value{
    let (is_invalid,candidates)=match resolution{
        ExecuteShortcutResolution::Exact(_)=>(false,Vec::new()),
        ExecuteShortcutResolution::Prefix(candidates)=>(false,candidates.iter().map(|command|serde_json::json!(command.id)).collect()),
        ExecuteShortcutResolution::None=>(true,Vec::new()),
    };
    serde_json::json!({"isDaylight":is_daylight,"theme":theme,"buffer":buffer,"isInvalid":is_invalid,"candidates":candidates})
}

#[derive(Clone,Debug,PartialEq,Eq)]
pub enum ExecuteSurfaceAction{Execute(String),Noop,Rejected,ClearAndConsume,PassThrough}

pub fn execute_surface_query_action(resolution:&ExecuteShortcutResolution)->ExecuteSurfaceAction{
    match resolution{ExecuteShortcutResolution::Exact(command)=>ExecuteSurfaceAction::Execute(command.id.clone()),_=>ExecuteSurfaceAction::Noop}
}
pub fn execute_surface_submit_action(resolution:&ExecuteShortcutResolution)->ExecuteSurfaceAction{
    match resolution{ExecuteShortcutResolution::Exact(command)=>ExecuteSurfaceAction::Execute(command.id.clone()),_=>ExecuteSurfaceAction::Rejected}
}
pub fn execute_surface_escape_action(query:&str)->ExecuteSurfaceAction{
    if query.is_empty(){ExecuteSurfaceAction::PassThrough}else{ExecuteSurfaceAction::ClearAndConsume}
}
