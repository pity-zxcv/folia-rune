use serde_json::{Value,json};

const GAP_MIN_SEC:f64=3.0;
fn num(line:&Value,key:&str)->f64{line.get(key).and_then(Value::as_f64).unwrap_or(0.0)}
fn line_end(line:&Value)->f64{line.pointer("/renderHints/renderEndTime").and_then(Value::as_f64).unwrap_or_else(||num(line,"endTime"))}
fn is_interlude(line:&Value)->bool{line.get("fullText").and_then(Value::as_str)==Some("......")}
pub fn latest_active_line_index(lines:&[Value],time:f64)->isize{
    for index in (0..lines.len()).rev(){
        let line=&lines[index];
        if time<num(line,"startTime"){continue}
        if time<=line_end(line){return index as isize}
    }
    -1
}
fn next_real(lines:&[Value],from:usize)->Value{lines.iter().skip(from).find(|line|!is_interlude(line)).cloned().unwrap_or(Value::Null)}
fn last_heard(lines:&[Value],count:usize)->Value{
    let mut last:Option<&Value>=None;
    for line in lines.iter().take(count){
        if !is_interlude(line)&&last.is_none_or(|held|line_end(line)>=line_end(held)){last=Some(line)}
    }
    last.cloned().unwrap_or(Value::Null)
}

/// Which line a remote window shows at a lyric time. Interludes are gaps, never content lines.
pub fn resolve_remote_lyric_line(lines:&[Value],time:f64)->Value{
    if lines.is_empty(){return json!({"line":null,"nextLine":null,"isSinging":false})}
    let active_index=latest_active_line_index(lines,time);
    let active=if active_index==-1{Value::Null}else{lines[active_index as usize].clone()};
    let upcoming=lines.iter().position(|line|num(line,"startTime")>time);
    let next=upcoming.map(|index|next_real(lines,index)).unwrap_or(Value::Null);
    if !active.is_null()&&!is_interlude(&active){return json!({"line":active,"nextLine":next,"isSinging":true})}
    let line=last_heard(lines,upcoming.unwrap_or(lines.len()));
    let breath=if !line.is_null()&&!next.is_null(){num(&next,"startTime")-line_end(&line)}else{f64::INFINITY};
    json!({"line":line,"nextLine":next,"isSinging":active.is_null()&&breath<GAP_MIN_SEC})
}

pub fn resolve_transition_clock(is_playing:bool,started_at_ms:f64,duration_sec:f64,now_ms:f64)->Value{
    if !is_playing||!now_ms.is_finite()||!started_at_ms.is_finite()||!duration_sec.is_finite()||duration_sec<=0.0{return Value::Null}
    let elapsed=(now_ms-started_at_ms)/1000.0;
    json!({"elapsedSec":elapsed,"durationSec":duration_sec,"timeProgress":(elapsed/duration_sec).clamp(0.0,1.0)})
}
pub fn resolve_stopped_track_handoff_progress(incoming_key:Option<&str>,current_track_key:&str,started_at_ms:Option<f64>,duration_sec:Option<f64>,now_ms:f64)->f64{
    let (Some(started),Some(duration))=(started_at_ms,duration_sec)else{return 0.0};
    if incoming_key==Some(current_track_key){return 1.0}
    if now_ms-started>=duration*1000.0{1.0}else{0.0}
}
