use serde_json::{Value,json};

pub const PONDER_MOTION:Value=Value::Null;
pub const PONDER_RISE_PX:f64=6.0;
pub const PONDER_QUICK_MS:f64=120.0;
pub const PONDER_BASE_MS:f64=200.0;
pub const PONDER_ENTER_MS:f64=280.0;
pub const PONDER_MOVE_MS:f64=420.0;
pub const PONDER_EASE_ARRIVE:[f64;4]=[0.22,1.0,0.36,1.0];
pub const PONDER_EASE_TRAVEL:[f64;4]=[0.65,0.0,0.35,1.0];

fn motion_ms(duration:&str)->f64{match duration{"quick"=>PONDER_QUICK_MS,"base"=>PONDER_BASE_MS,"enter"=>PONDER_ENTER_MS,"move"=>PONDER_MOVE_MS,_=>0.0}}
pub fn ponder_ms(duration:&str,calm:bool)->f64{if !calm{motion_ms(duration)}else if duration=="move"{0.0}else{PONDER_QUICK_MS}}
fn bezier(points:[f64;4])->String{format!("cubic-bezier({}, {}, {}, {})",trim(points[0]),trim(points[1]),trim(points[2]),trim(points[3]))}
fn trim(number:f64)->String{let mut text=number.to_string();while text.contains('.')&&text.ends_with('0'){text.pop();}if text.ends_with('.'){text.pop();}text}

pub fn ponder_motion_tokens(calm:bool)->Value{json!({
    "--pd-dur-quick":format!("{}ms",trim(ponder_ms("quick",calm))),
    "--pd-dur-base":format!("{}ms",trim(ponder_ms("base",calm))),
    "--pd-dur-enter":format!("{}ms",trim(ponder_ms("enter",calm))),
    "--pd-dur-move":format!("{}ms",trim(ponder_ms("move",calm))),
    "--pd-ease-arrive":if calm{"linear".to_string()}else{bezier(PONDER_EASE_ARRIVE)},
    "--pd-ease-travel":if calm{"linear".to_string()}else{bezier(PONDER_EASE_TRAVEL)},
    "--pd-rise":if calm{"0px".to_string()}else{format!("{}px",trim(PONDER_RISE_PX))},
})}
pub fn ponder_transition(duration:&str,calm:bool,ease:&str)->Value{json!({
    "duration":ponder_ms(duration,calm)/1000.0,
    "ease":if calm{json!("linear")}else{json!(if ease=="travel"{PONDER_EASE_TRAVEL}else{PONDER_EASE_ARRIVE})}
})}
pub fn ponder_swap_motion(calm:bool)->Value{json!({
    "initial":{"opacity":0,"y":if calm{0}else{PONDER_RISE_PX as i64}},
    "animate":{"opacity":1,"y":0,"transition":ponder_transition("enter",calm,"arrive")},
    "exit":{"opacity":0,"y":if calm{0}else{-4},"transition":ponder_transition("quick",calm,"arrive")},
})}
pub fn ponder_layer_motion(calm:bool)->Value{
    let enter=ponder_transition("enter",calm,"arrive");let leave=ponder_transition("base",calm,"arrive");
    let panel_initial=if calm{json!({"opacity":0})}else{json!({"opacity":0,"y":18,"scale":0.985})};
    let panel_animate=if calm{json!({"opacity":1})}else{json!({"opacity":1,"y":0,"scale":1})};
    let panel_exit=if calm{json!({"opacity":0})}else{json!({"opacity":0,"y":12,"scale":0.99})};
    json!({"backdrop":{"initial":{"opacity":0},"animate":{"opacity":1,"transition":enter.clone()},"exit":{"opacity":0,"transition":leave.clone()}},
           "panel":{"initial":panel_initial,"animate":merge(panel_animate,json!({"transition":enter.clone()})),"exit":merge(panel_exit,json!({"transition":leave.clone()}))}})
}
fn merge(mut a:Value,b:Value)->Value{for(k,v)in b.as_object().unwrap(){a[k.clone()]=v.clone()}a}
pub fn ponder_layer_tokens(is_daylight:bool,theme_primary:Option<&str>)->Value{json!({
    "--pd-ink":format!("var(--text-primary, {})",theme_primary.unwrap_or(if is_daylight{"#18181b"}else{"#f4f4f5"})),
    "--pd-veil":if is_daylight{"rgba(243, 243, 244, 0.94)"}else{"rgba(11, 11, 13, 0.94)"},
    "--pd-scrim":if is_daylight{"rgba(24, 18, 12, 0.34)"}else{"rgba(0, 0, 0, 0.5)"},
})}
