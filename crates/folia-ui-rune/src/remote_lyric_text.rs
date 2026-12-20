use serde_json::{Value,json};
use std::collections::HashMap;

pub const REMOTE_LYRIC_BLOCK_MAX_HEIGHT:f64=77.0;
pub const REMOTE_LYRIC_IDLE_MAX_HEIGHT:f64=110.0;
const LARGE_LINE_HEIGHT:f64=26.0;
const SMALL_LINE_HEIGHT:f64=22.0;
const ROMANIZATION_HEIGHT:f64=16.0;
const SECOND_LINE_GAP:f64=4.0;
const SECOND_LINE_HEIGHT:f64=19.0;
const UPCOMING_GAP:f64=6.0;
const UPCOMING_MAIN_HEIGHT:f64=20.0;
const UPCOMING_SUB_HEIGHT:f64=16.0;

fn clean(value:Option<&Value>)->Option<String>{value.and_then(Value::as_str).map(str::trim).filter(|text|!text.is_empty()).map(str::to_string)}
fn texts(line:&Value)->(Option<String>,Option<String>,Option<String>){
    let original=clean(line.get("fullText"));
    let translation=clean(line.get("translation")).filter(|text|Some(text)!=original.as_ref());
    let romanization=clean(line.get("romanization")).filter(|text|Some(text)!=original.as_ref());
    (original,translation,romanization)
}
fn second(text:Option<String>,kind:&str)->Value{text.map(|text|json!({"text":text,"kind":kind})).unwrap_or(Value::Null)}

pub fn resolve_remote_lyric_texts(mode:&str,line:Option<&Value>,next_line:Option<&Value>,next_fallback:bool)->Value{
    let Some(line)=line else{return json!({"romanization":null,"second":null})};
    let (_,translation,romanization)=texts(line);
    let next_text=if next_fallback{clean(next_line.and_then(|line|line.get("fullText")))}else{None};
    let next=second(next_text,"next");
    if mode=="translation"{return json!({"romanization":null,"second":if translation.is_some(){second(translation,"translation")}else{next}})}
    if mode=="romanization"{return json!({"romanization":null,"second":if romanization.is_some(){second(romanization,"romanization")}else{next}})}
    if mode=="both"{
        if translation.is_none()&&romanization.is_none(){return json!({"romanization":null,"second":next})}
        return json!({"romanization":if romanization==translation{Value::Null}else{romanization.map(Value::from).unwrap_or(Value::Null)},"second":second(translation,"translation")})
    }
    json!({"romanization":null,"second":next})
}
fn row_value(texts:(Option<String>,Option<String>,Option<String>),row:&str)->Option<String>{match row{"original"=>texts.0,"translation"=>texts.1,"romanization"=>texts.2,_=>None}}
fn pick_auto_upcoming_sub(mode:&str,texts:(Option<String>,Option<String>,Option<String>),main:&str)->Option<String>{
    let unless=|text:Option<String>|text.filter(|text|text!=main);
    match mode{"translation"=>unless(texts.1),"romanization"=>unless(texts.2),"both"=>unless(texts.1.clone()).or_else(||unless(texts.2)),_=>None}
}

/// Row projection of the remote lyric layout. `layout` is `{pairs, rows:[main,sub,nextMain,nextSub]}`.
pub fn resolve_remote_lyric_rows(layout:&Value,mode:&str,line:Option<&Value>,next_line:Option<&Value>)->Value{
    let Some(line)=line else{return json!({"hero":null,"romanization":null,"second":null,"upcoming":null})};
    let rows=layout.get("rows").and_then(Value::as_array);let row=|index:usize,default:&str|rows.and_then(|rows|rows.get(index)).and_then(Value::as_str).unwrap_or(default).to_string();
    let (main_row,sub_row,next_main,next_sub)=(row(0,"original"),row(1,"auto"),row(2,"original"),row(3,"none"));
    let two=layout.get("pairs").and_then(Value::as_u64)==Some(2);
    let line_texts=texts(line);let hero_text=if main_row=="original"{None}else{row_value(line_texts.clone(),&main_row)};
    let hero=hero_text.clone().map(|text|json!({"text":text,"kind":main_row.clone()})).unwrap_or(Value::Null);
    let shown_main=hero.get("text").and_then(Value::as_str).map(str::to_string).or(line_texts.0.clone());
    let next_text=if two{None}else{clean(next_line.and_then(|line|line.get("fullText")))};
    let next=second(next_text,"next");
    let mut romanization=Value::Null;let mut second_row=Value::Null;
    if sub_row=="none"{}
    else if sub_row=="auto"{
        let under=resolve_remote_lyric_texts(mode,Some(line),next_line,!two);
        romanization=under.get("romanization").cloned().unwrap_or(Value::Null);
        second_row=under.get("second").cloned().unwrap_or(Value::Null);
        if romanization.as_str()==shown_main.as_deref(){romanization=Value::Null}
        if second_row.get("kind").and_then(Value::as_str).is_some_and(|kind|kind!="next")&&second_row.get("text").and_then(Value::as_str)==shown_main.as_deref(){second_row=Value::Null}
        if romanization.is_null()&&second_row.is_null(){second_row=next.clone()}
    }else{
        let text=row_value(line_texts.clone(),&sub_row);
        second_row=if text.is_some()&&text.as_deref()!=shown_main.as_deref(){second(text,&sub_row)}else{next.clone()};
    }
    let mut upcoming=Value::Null;
    if two{if let Some(next_line)=next_line{
        let nt=texts(next_line);let main=row_value(nt.clone(),&next_main).or(nt.0.clone());
        if let Some(main)=main{
            let sub=if next_sub=="none"{None}else if next_sub=="auto"{pick_auto_upcoming_sub(mode,nt.clone(),&main)}else{row_value(nt,&next_sub)};
            upcoming=json!({"main":main,"sub":sub.filter(|sub|Some(sub)!=Some(&main)).map(Value::from).unwrap_or(Value::Null)})
        }
    }}
    json!({"hero":hero,"romanization":romanization,"second":second_row,"upcoming":upcoming})
}

pub fn resolve_remote_lyric_fit(main_lines_at_large:usize,has_romanization:bool,has_second:bool,second_on_one_line:bool)->Value{
    let one=main_lines_at_large<=1;
    let show=has_romanization&&(one||!has_second);
    let second_lines=if !has_second{0}else if one&&!show&&!second_on_one_line{2}else{1};
    json!({"size":if main_lines_at_large>2{"small"}else{"large"},"mainLines":if one{1}else{2},"showRomanization":show,"secondMaxLines":second_lines})
}
pub fn resolve_remote_lyric_block_height(fit:&Value)->f64{
    fit.get("mainLines").and_then(Value::as_f64).unwrap_or(0.0)*if fit.get("size").and_then(Value::as_str)==Some("small"){SMALL_LINE_HEIGHT}else{LARGE_LINE_HEIGHT}
        +if fit.get("showRomanization").and_then(Value::as_bool)==Some(true){ROMANIZATION_HEIGHT}else{0.0}
        +if fit.get("secondMaxLines").and_then(Value::as_f64).unwrap_or(0.0)>0.0{SECOND_LINE_GAP+fit.get("secondMaxLines").and_then(Value::as_f64).unwrap_or(0.0)*SECOND_LINE_HEIGHT}else{0.0}
}
pub fn resolve_remote_upcoming_fit(fit:&Value,has_sub:bool)->Value{
    let room=REMOTE_LYRIC_IDLE_MAX_HEIGHT-resolve_remote_lyric_block_height(fit)-UPCOMING_GAP;
    let main=room>=UPCOMING_MAIN_HEIGHT;
    json!({"main":main,"sub":main&&has_sub&&room>=UPCOMING_MAIN_HEIGHT+UPCOMING_SUB_HEIGHT})
}
pub fn resolve_remote_upcoming_height(rows:&Value)->f64{
    if rows.get("main").and_then(Value::as_bool)==Some(true){UPCOMING_GAP+UPCOMING_MAIN_HEIGHT+if rows.get("sub").and_then(Value::as_bool)==Some(true){UPCOMING_SUB_HEIGHT}else{0.0}}else{0.0}
}

fn value_line(line:&Value)->folia_core::Line{
    folia_core::Line{
        words:line.get("words").and_then(Value::as_array).map(|words|words.iter().map(|word|folia_core::Word{text:word.get("text").and_then(Value::as_str).unwrap_or_default().into(),start:word.get("startTime").and_then(Value::as_f64).unwrap_or(0.0),end:word.get("endTime").and_then(Value::as_f64).unwrap_or(0.0),syllables:None}).collect()).unwrap_or_default(),
        start:line.get("startTime").and_then(Value::as_f64).unwrap_or(0.0),end:line.get("endTime").and_then(Value::as_f64).unwrap_or(0.0),text:line.get("fullText").and_then(Value::as_str).unwrap_or_default().into(),..Default::default()
    }
}
#[derive(Clone)]struct Piece{text:String,timed:bool,start:f64,end:f64,word_index:Option<usize>,length:usize}
/// Timed pieces of a word-timed line, exactly the remote window's fill segments.
pub fn build_remote_lyric_segments(line:&Value)->Value{
    let line=value_line(line);if line.words.is_empty(){return json!([])}
    let graphemes=folia_lyrics::grapheme_timeline_indexed(&line);let chars=folia_lyrics::graphemes(&line.text);
    let mut pieces:Vec<Piece>=Vec::new();let mut current:Option<Piece>=None;
    for (grapheme,range) in graphemes.iter().zip(chars.iter()){
        let ch=&line.text[range.clone()];
        let word=if ch.chars().all(char::is_whitespace)||grapheme.word_index.is_none(){None}else{grapheme.word_index.and_then(|index|line.words.get(index))};
        let index=word.and_then(|_|grapheme.word_index);
        if current.as_ref().is_none_or(|piece|piece.word_index!=index){
            if let Some(piece)=current.take(){if !piece.text.is_empty(){pieces.push(piece)}}
            current=Some(if let Some(word)=word{Piece{text:String::new(),timed:true,start:word.start,end:word.end,word_index:index,length:0}}else{Piece{text:String::new(),timed:false,start:grapheme.timing.start,end:grapheme.timing.start,word_index:None,length:0}});
        }
        if let Some(piece)=current.as_mut(){piece.text.push_str(ch);piece.length+=1}
    }
    if let Some(piece)=current{if !piece.text.is_empty(){pieces.push(piece)}}
    let mut by_word:HashMap<usize,Vec<usize>>=HashMap::new();
    for (piece_index,piece) in pieces.iter().enumerate(){if let Some(index)=piece.word_index{by_word.entry(index).or_default().push(piece_index)}}
    for (word_index,indices) in by_word{
        if indices.len()<2{continue}
        let Some(word)=line.words.get(word_index)else{continue};let total:usize=indices.iter().map(|index|pieces[*index].length).sum();if total==0{continue}
        let mut start=word.start;
        for (position,index) in indices.iter().enumerate(){
            pieces[*index].start=start;
            start=if position+1==indices.len(){word.end}else{start+(word.end-word.start)*(pieces[*index].length as f64/total as f64)};
            pieces[*index].end=start;
        }
    }
    json!(pieces.into_iter().map(|piece|json!({"text":piece.text,"timed":piece.timed,"startTime":piece.start,"endTime":piece.end})).collect::<Vec<_>>())
}
