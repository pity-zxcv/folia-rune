use serde_json::{Value,json};

const MICRO_LINE_DURATION_THRESHOLD:f64=0.10;
const SHORT_LINE_DURATION_THRESHOLD:f64=0.18;
const MICRO_LINE_RENDER_FLOOR:f64=0.067;
pub const MIN_FONT_WEIGHT:f64=100.0;
pub const MAX_FONT_WEIGHT:f64=900.0;
pub const FONT_WEIGHT_STEP:f64=10.0;

fn finite(line:&Value,key:&str)->f64{line.get(key).and_then(Value::as_f64).unwrap_or(0.0)}
fn clamp(value:f64,min:f64,max:f64)->f64{value.max(min).min(max)}
fn transition_timing(raw_duration:f64,transition:&str,reveal:&str)->(f64,f64,f64){
    if transition=="none"{return (0.0,0.0,0.0)}
    if transition=="fast"{return (clamp(raw_duration*0.45,0.045,0.06),clamp(raw_duration*0.22,0.03,0.04),if reveal=="instant"{0.0}else{0.03})}
    let duration=raw_duration.max(0.12);
    ((duration*0.34).clamp(0.22,0.42),(duration*0.18).clamp(0.18,0.32),if reveal=="instant"{0.0}else{0.06})
}
fn timing(raw:f64)->(&'static str,&'static str,&'static str){
    if raw<MICRO_LINE_DURATION_THRESHOLD{("micro","none","instant")}else if raw<SHORT_LINE_DURATION_THRESHOLD{("short","fast","fast")}else{("normal","normal","normal")}
}

pub fn build_line_render_hints(line:&Value)->Value{
    let start=finite(line,"startTime");let end=finite(line,"endTime");let raw=(end-start).max(0.0);let (timing_class,transition,reveal)=timing(raw);
    let (enter,exit,pass)=transition_timing(raw,transition,reveal);
    let render_end=if transition=="none"{end.max(start+MICRO_LINE_RENDER_FLOOR)}else{
        let last=line.get("words").and_then(Value::as_array).and_then(|words|words.last()).and_then(|word|word.get("endTime")).and_then(Value::as_f64).unwrap_or(end);
        let pass_start=last.max(start)+pass;
        let exit_start=if transition=="fast"{(start+enter+0.01).max(pass_start).max(end-exit)}else{pass_start.max(end-exit)};
        end.max(exit_start+exit)
    };
    json!({"rawDuration":raw,"timingClass":timing_class,"renderEndTime":render_end,"lineTransitionMode":transition,"wordRevealMode":reveal})
}
pub fn get_line_render_end_time(line:&Value)->Value{
    if line.is_null(){return Value::Null}
    line.pointer("/renderHints/renderEndTime").cloned().or_else(||line.get("endTime").cloned()).map(|existing|if line.get("renderHints").is_some(){existing}else{json!(build_line_render_hints(line)["renderEndTime"])}).unwrap_or(Value::Null)
}

pub fn folium_get_recent_completed_line(lines:&[Value],line_index:isize,time:f64)->Value{
    if line_index!=-1||lines.is_empty(){return Value::Null}
    for line in lines.iter().rev(){
        if time>get_line_render_end_time(line).as_f64().unwrap_or(f64::NEG_INFINITY){return line.clone()}
    }
    Value::Null
}
pub fn folium_get_upcoming_line(lines:&[Value],line_index:isize,time:f64)->Value{
    if line_index>=0&&(line_index as usize)<lines.len(){
        return lines.get(line_index as usize+1).cloned().unwrap_or(Value::Null)
    }
    for line in lines{
        if finite(line,"startTime")>time{return line.clone()}
    }
    Value::Null
}
pub fn folium_get_upcoming_lines(lines:&[Value],line_index:isize,count:usize)->Value{
    if line_index<0{return json!([])}
    json!(lines.iter().skip(line_index as usize+1).take(count).cloned().collect::<Vec<_>>())
}

fn utf16_len(text:&str)->usize{text.encode_utf16().count()}
fn wordlike(text:&str)->bool{!text.chars().all(|ch|ch.is_whitespace()||ch.is_ascii_punctuation())}
fn segments_from_boundaries(boundaries:&[String])->Value{
    let mut cursor=0;let mut rows=Vec::new();
    for segment in boundaries{
        rows.push(json!({"segment":segment,"index":cursor,"isWordLike":wordlike(segment)}));cursor+=utf16_len(segment);
    }
    json!(rows)
}
fn valid_segmentation(text:&str,boundaries:Option<&Vec<String>>)->bool{boundaries.is_some_and(|parts|!parts.is_empty()&&parts.concat()==text)}
fn split_edge_whitespace(boundaries:&[String])->Vec<String>{
    let mut out=Vec::new();
    for boundary in boundaries{
        let lead=boundary.len()-boundary.trim_start().len();let trail=boundary.len()-boundary.trim_end().len();
        let core_start=lead;let core_end=boundary.len()-trail;
        if core_start<core_end{
            if lead>0{out.push(boundary[..core_start].into())}
            out.push(boundary[core_start..core_end].into());
            if trail>0{out.push(boundary[core_end..].into())}
        }else{out.push(boundary.clone())}
    }
    out
}
fn line_strings(line:&Value,key:&str)->Option<Vec<String>>{line.get(key).and_then(Value::as_array).map(|parts|parts.iter().filter_map(Value::as_str).map(str::to_string).collect())}
pub fn folium_segment_words(line:&Value)->Value{
    let text=line.get("fullText").and_then(Value::as_str).unwrap_or_default();
    if let Some(parts)=line_strings(line,"wordSegments").filter(|parts|valid_segmentation(text,Some(parts))){return segments_from_boundaries(&split_edge_whitespace(&parts))}
    let boundaries=folia_lyrics::segment_with_icu_folia(text);
    if boundaries.is_empty(){json!([])}else{segments_from_boundaries(&boundaries)}
}

pub fn folium_is_pure_music_text(text:Option<&str>)->bool{text.is_some_and(folia_lyrics::is_pure_music_lyric_text)}

pub fn normalize_font_weight(weight:f64)->Option<f64>{
    if !weight.is_finite(){return None}
    let clamped=clamp(weight,MIN_FONT_WEIGHT,MAX_FONT_WEIGHT);
    Some((clamped/FONT_WEIGHT_STEP).round()*FONT_WEIGHT_STEP)
}
pub fn resolve_theme_font_weight(theme:&Value,fallback:f64)->f64{theme.get("fontWeight").and_then(Value::as_f64).and_then(normalize_font_weight).unwrap_or(fallback)}

const SUGAR:&str="\"獅尾四季春加糖SC\"";
pub fn builtin_font_stack(style:&str)->String{
    match style{
        "serif"=>format!("{SUGAR}, \"Iowan Old Style\", \"Noto Serif CJK SC\", \"Noto Serif JP\", \"Source Han Serif SC\", \"Songti SC\", \"STSong\", \"Georgia\", serif"),
        "mono"=>"\"IBM Plex Mono\", \"Sarasa Mono SC\", \"Noto Sans Mono CJK SC\", \"Noto Sans Mono\", \"SFMono-Regular\", Consolas, monospace".into(),
        _=>"\"Inter\", \"Noto Sans CJK SC\", \"Noto Sans JP\", \"Source Han Sans SC\", \"PingFang SC\", \"Hiragino Sans GB\", \"Microsoft YaHei\", \"Helvetica Neue\", Arial, sans-serif".into(),
    }
}
fn translation_builtin(style:&str)->String{
    match style{
        "serif"=>format!("{SUGAR}, \"Folia Noto Serif SC\", \"Iowan Old Style\", Georgia, \"Times New Roman\", \"Noto Serif CJK SC\", \"Source Han Serif SC\", \"Songti SC\", \"STSong\", \"SimSun\", \"Noto Serif JP\", \"Source Han Serif JP\", \"Yu Mincho\", \"MS PMincho\", serif"),
        "mono"=>"Consolas, \"IBM Plex Mono\", \"SFMono-Regular\", Menlo, Monaco, \"Sarasa Mono SC\", \"Noto Sans Mono CJK SC\", \"SimHei\", \"DengXian\", \"Microsoft YaHei UI\", \"Microsoft YaHei\", \"Noto Sans Mono CJK JP\", \"MS Gothic\", monospace".into(),
        _=>"system-ui, -apple-system, BlinkMacSystemFont, \"Segoe UI\", \"Inter\", \"Helvetica Neue\", Arial, \"Noto Sans CJK SC\", \"Source Han Sans SC\", \"PingFang SC\", \"Hiragino Sans GB\", \"Microsoft YaHei\", \"Noto Sans JP\", \"Source Han Sans JP\", \"Hiragino Sans\", \"Yu Gothic\", Meiryo, sans-serif".into(),
    }
}
fn normalize_family(name:&str)->String{name.trim().trim_matches(|ch|ch=='\''||ch=='\"').trim().to_string()}
fn custom_stack(theme:&Value)->Vec<String>{
    let mut names=Vec::new();
    if let Some(first)=theme.get("fontFamily").and_then(Value::as_str){names.push(first.to_string())}
    if let Some(more)=theme.get("fontFamilyStack").and_then(Value::as_array){names.extend(more.iter().filter_map(Value::as_str).map(str::to_string))}
    let mut seen=Vec::new();let mut out=Vec::new();
    for name in names{
        let normalized=normalize_family(&name);if normalized.is_empty(){continue}
        let key=normalized.to_lowercase();if seen.contains(&key){continue}
        seen.push(key);
        if ["serif","sans-serif","monospace","cursive","fantasy","system-ui","ui-serif","ui-sans-serif","ui-monospace","ui-rounded","emoji","math","fangsong"].contains(&normalized.to_lowercase().as_str()){out.push(normalized)}else{out.push(format!("\"{}\"",normalized.replace(['\\','"'],"\\$0")))}
    }
    out
}
pub fn resolve_theme_font_stack(theme:&Value)->String{
    let style=theme.get("fontStyle").and_then(Value::as_str).unwrap_or("sans");let fallback=builtin_font_stack(style);let custom=custom_stack(theme);
    if custom.is_empty(){fallback}else{format!("{}, {}",custom.join(", "),fallback)}
}
pub fn resolve_theme_translation_font_stack(theme:&Value)->String{
    let style=theme.get("fontStyle").and_then(Value::as_str).unwrap_or("sans");let fallback=translation_builtin(style);let custom=custom_stack(theme);
    if custom.is_empty(){fallback}else{format!("{}, {}",custom.join(", "),fallback)}
}
