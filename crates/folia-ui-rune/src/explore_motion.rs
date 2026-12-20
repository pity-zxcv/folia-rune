use serde_json::{Map,Value,json};

const STEP:f64=0.034;
const MAX_STEPS:f64=9.0;
const TURN_AWAY:f64=0.16;
const TURN_AWAY_STEP:f64=0.016;
const EDGE_ON:f64=90.0;
const DEPTH:u64=1800;
const UNCOVER:f64=0.7;

fn num(value:f64)->Value{if value.fract()==0.0{json!(value as i64)}else{json!(value)}}
pub fn explore_settle()->Value{json!({"type":"spring","stiffness":320,"damping":31,"mass":1})}
pub fn explore_soft()->Value{json!({"type":"spring","stiffness":210,"damping":27,"mass":1})}
fn fade(delay:f64)->Value{json!({"duration":0.14,"ease":"linear","delay":num(delay)})}
fn wait(order:f64,base:f64)->f64{base+order.min(MAX_STEPS)*STEP}
fn field(obj:&Value,key:&str,default:bool)->bool{obj.get(key).and_then(Value::as_bool).unwrap_or(default)}
fn order(obj:&Value)->f64{obj.get("order").and_then(Value::as_f64).unwrap_or(0.0)}
fn base(obj:&Value)->f64{obj.get("base").and_then(Value::as_f64).unwrap_or(0.0)}
fn calm(obj:&Value)->bool{field(obj,"calm",false)}
fn there(obj:&Value)->bool{field(obj,"there",false)}
fn turns(obj:&Value)->bool{field(obj,"turns",false)}
fn rests(obj:&Value)->bool{calm(obj)||there(obj)||turns(obj)}
fn arriving(arrival:&Value,spring:Value)->Value{
    if calm(arrival){return fade(base(arrival))}
    let delay=wait(order(arrival),base(arrival));
    let mut out=spring.as_object().cloned().unwrap_or_default();
    out.insert("delay".into(),num(delay));
    out.insert("opacity".into(),json!({"duration":0.18,"ease":"easeOut","delay":num(delay)}));
    Value::Object(out)
}
fn about(axis:&str,degrees:f64)->(&'static str,Value){(if axis=="x"{"rotateX"}else{"rotateY"},num(degrees))}
fn entry(axis:&str,spring:Value,rise:f64,arrival:&Value)->Value{
    let (key,zero)=about(axis,0.0);let (_,edge)=about(axis,EDGE_ON);let (_,negative)=about(axis,-EDGE_ON);
    let mut away=Map::new();
    if there(arrival){away.insert("opacity".into(),json!(1));away.insert("y".into(),json!(0));away.insert(key.into(),zero);}
    else if calm(arrival){away.insert("opacity".into(),json!(0));}
    else if turns(arrival){away.insert("opacity".into(),json!(0));away.insert(key.into(),negative);}
    else{away.insert("opacity".into(),json!(0));away.insert("y".into(),num(rise));}
    let mut here=Map::new();
    here.insert("opacity".into(),json!(1));here.insert("y".into(),json!(0));here.insert(key.into(),about(axis,0.0).1);here.insert("transition".into(),arriving(arrival,spring));
    let mut gone=Map::new();
    if calm(arrival){gone.insert("opacity".into(),json!(0));gone.insert("transition".into(),fade(0.0));}
    else{gone.insert("opacity".into(),json!(0));gone.insert(key.into(),edge);gone.insert("transition".into(),json!({"duration":0.16,"ease":[0.4,0,1,1]}));}
    json!({"away":Value::Object(away),"here":Value::Object(here),"gone":Value::Object(gone)})
}
pub fn explore_tile(arrival:&Value)->Value{entry("y",explore_settle(),0.0,arrival)}
pub fn explore_line(arrival:&Value)->Value{entry("x",explore_settle(),14.0,arrival)}
pub fn explore_large(arrival:&Value)->Value{entry("y",explore_soft(),0.0,arrival)}
pub fn explore_band(arrival:&Value)->Value{entry("x",explore_soft(),0.0,arrival)}

pub fn explore_body_gone(delay:f64)->Value{json!({"transition":{"delayChildren":format!("fn(place)=>{} + min(place,{}) * {}",num(delay),MAX_STEPS as i64,TURN_AWAY_STEP)}})}
pub fn explore_from_afar(moved:&str)->String{if !moved.is_empty()&&moved!="none"{format!("perspective({DEPTH}px) {moved}")}else{"none".into()}}

pub fn explore_picture(arrival:&Value)->Value{
    let away=if rests(arrival){json!({})}else{json!({"clipPath":"inset(0% 100% 0% 0%)","scale":1.25,"filter":"grayscale(1)"})};
    let here=if rests(arrival){json!({})}else{
        let delay=wait(order(arrival),base(arrival));
        json!({"clipPath":"inset(0% 0% 0% 0%)","scale":1,"filter":"grayscale(0)","transition":{"duration":UNCOVER,"ease":[0.2,0.7,0.2,1],"delay":num(delay),"filter":{"duration":UNCOVER+0.3,"ease":"easeOut","delay":num(delay)}},"transitionEnd":{"clipPath":"none","filter":"none"}})
    };
    json!({"away":away,"here":here})
}
pub fn explore_caption(arrival:&Value)->Value{
    json!({
        "away":if rests(arrival){json!({})}else{json!({"opacity":0,"y":8})},
        "here":if rests(arrival){json!({})}else{json!({"opacity":1,"y":0,"transition":{"duration":0.45,"ease":[0.2,0.7,0.2,1],"delay":num(wait(order(arrival),base(arrival))+0.18)}})}
    })
}
pub fn explore_title(arrival:&Value)->Value{
    json!({
        "away":if calm(arrival){json!({})}else{json!({"y":"110%"})},
        "here":if calm(arrival){json!({})}else{json!({"y":"0%","transition":{"duration":0.6,"ease":[0.2,0.7,0.2,1],"delay":num(wait(order(arrival),base(arrival)))}})}
    })
}
pub fn explore_rule(arrival:&Value)->Value{
    json!({
        "away":if calm(arrival){json!({})}else{json!({"scaleX":0})},
        "here":if calm(arrival){json!({})}else{json!({"scaleX":1,"transition":{"duration":0.8,"ease":[0.2,0.7,0.2,1],"delay":num(wait(order(arrival),base(arrival))+0.1)}})}
    })
}
fn opens(arrival:&Value)->bool{field(arrival,"late",false)&&!field(arrival,"last",false)}
pub fn explore_section(arrival:&Value)->Value{
    let opening=opens(arrival);
    let away=if opening{json!({"opacity":0,"height":0,"overflow":"clip"})}else{json!({"opacity":0})};
    let here=if opening{
        json!({"opacity":1,"height":"auto","transition":if calm(arrival){json!({"duration":0})}else{let mut transition=explore_soft().as_object().unwrap().clone();transition.insert("opacity".into(),json!({"duration":0.3,"delay":0.12}));Value::Object(transition)},"transitionEnd":{"overflow":"visible"}})
    }else{json!({"opacity":1,"transition":if calm(arrival){fade(base(arrival))}else{json!({"duration":0.3,"ease":"easeOut","delay":num(wait(order(arrival),base(arrival)))})}})};
    let gone=json!({"opacity":0,"height":0,"overflow":"clip","transition":if calm(arrival){json!({"duration":0})}else{let mut transition=explore_soft().as_object().unwrap().clone();transition.insert("opacity".into(),json!({"duration":TURN_AWAY}));Value::Object(transition)}});
    json!({"away":away,"here":here,"gone":gone})
}
pub fn explore_section_base(order:u32,calm:bool)->f64{if calm{0.0}else{order.min(6)as f64*0.06}}
pub fn explore_section_leave(order:u32,calm:bool)->f64{if calm{0.0}else{order.min(6)as f64*0.05}}
pub fn explore_tilt_values(pointer_x:f64,pointer_y:f64,left:f64,top:f64,width:f64,height:f64,most_degrees:f64)->(f64,f64,f64,f64){
    let within=|value:f64|value.clamp(-1.0,1.0);
    let across=within((pointer_x-(left+width/2.0))/(width/2.0).max(1.0));
    let down=within((pointer_y-(top+height/2.0))/(height/2.0).max(1.0));
    (across*most_degrees,-down*most_degrees,across,down)
}
