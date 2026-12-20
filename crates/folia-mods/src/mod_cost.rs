use serde_json::Value;
use serde_json::json;

pub const SLOW_START_MS:f64=1500.0;
pub const SLOW_RUNNING_MS:f64=240.0;
pub const SLOW_MAIN_CALL_MS:f64=100.0;

fn finite(value:&Value)->Option<f64>{value.as_f64().filter(|number|number.is_finite())}
fn round_fixed(value:f64,digits:usize)->f64{format!("{:.*}",digits,value).parse().unwrap_or(value)}

pub fn describe_mod_cost(start:Option<&Value>,stats:Option<&Value>,issues:&[Value],main:Option<&Value>)->Value {
    let running_ms=stats.and_then(|stats|{
        let seconds=finite(stats.get("listenerSeconds")?)?;
        let ms=finite(stats.get("listenerMs")?)?;
        (seconds>0.0).then(||round_fixed(ms/seconds,1))
    });
    let failures=issues.iter().fold(0.0,|sum,issue|sum+finite(&issue["count"]).unwrap_or(0.0));
    let start_out=start.and_then(|start|{
        if start.get("state").and_then(Value::as_str)==Some("started") {
            Some(json!({"state":"started","ms":finite(&start["ms"]).unwrap_or(0.0).round()}))
        } else { Some(start.clone()) }
    });
    let main_out=main.and_then(|main|Some(json!({"totalMs":round_fixed(finite(&main["totalMs"])?,1),"longestMs":round_fixed(finite(&main["longestMs"])?,1)})));
    let slow_start=start.is_some_and(|start|match start.get("state").and_then(Value::as_str){
        Some("started")=>finite(&start["ms"]).unwrap_or(0.0)>=SLOW_START_MS,
        Some("starting")=>start.get("late").and_then(Value::as_bool)==Some(true),
        _=>false,
    });
    let mut out=serde_json::Map::new();
    if start.is_some(){out.insert("start".into(),start_out.unwrap_or(Value::Null));}
    out.insert("runningMs".into(),running_ms.map(Value::from).unwrap_or(Value::Null));
    out.insert("failures".into(),json!(failures));
    out.insert("failurePlaces".into(),json!(issues.len()));
    out.insert("main".into(),main_out.unwrap_or(Value::Null));
    out.insert("slowStart".into(),json!(slow_start));
    out.insert("slowRunning".into(),json!(running_ms.is_some_and(|value|value>=SLOW_RUNNING_MS)));
    out.insert("slowMain".into(),json!(main.is_some_and(|main|finite(&main["longestMs"]).unwrap_or(0.0)>=SLOW_MAIN_CALL_MS)));
    Value::Object(out)
}

pub fn is_mod_slow(cost:Option<&Value>)->bool {
    cost.is_some_and(|cost|cost.get("slowStart").and_then(Value::as_bool)==Some(true)||cost.get("slowRunning").and_then(Value::as_bool)==Some(true)||cost.get("slowMain").and_then(Value::as_bool)==Some(true))
}
