use crate::line_rules::{CompiledRule,is_mid_song_line,rule_hits};
use serde_json::{Map,Value,json};

pub const LIBRARY_ROWS:usize=200;

fn empty_stats()->Value{json!({"songs":0,"lines":0,"midLines":0,"overHalfSongs":0,"examples":[],"midExamples":[]})}
pub fn start_library_scan(item_ids:&[&str],total:usize)->Value{
    let mut per_rule=Map::new();for id in item_ids{per_rule.insert((*id).to_owned(),empty_stats());}
    json!({"checked":0,"total":total,"complete":false,"perRule":per_rule,"removedLines":0,"removedSongs":0,"midLines":0,"songs":[]})
}
fn num(object:&Value,key:&str)->usize{object.get(key).and_then(Value::as_u64).unwrap_or(0)as usize}
fn bump(object:&mut Value,key:&str){let next=num(object,key)+1;object[key.clone()]=json!(next)}
fn hit(text:&str,title:Option<&str>,mid:bool)->Value{json!({"text":text,"title":title,"mid":mid})}
fn keep_shown(scan:&mut Value,song:Value){
    let mid=song.get("mid").and_then(Value::as_bool)==Some(true);
    let mut songs=scan.get("songs").and_then(Value::as_array).cloned().unwrap_or_default();
    let before=if mid{songs.iter().position(|shown|shown.get("mid").and_then(Value::as_bool)!=Some(true))}else{None};
    songs.insert(before.unwrap_or(songs.len()),song);
    let mut room=LIBRARY_ROWS;let mut kept=Vec::new();
    for mut shown in songs{
        if room==0{break}
        let lines=shown.get("lines").and_then(Value::as_array).cloned().unwrap_or_default();
        if lines.len()>room{shown["lines"]=json!(lines[..room].to_vec());room=0}else{room-=lines.len()}
        kept.push(shown);
    }
    scan["songs"]=json!(kept);
}
/// Adds one song to a library scan, exactly as upstream scanLibrarySong.
pub fn scan_library_song(scan:&mut Value,song:&Value,items:&[CompiledRule],on_rules:&[CompiledRule]){
    let on_rule_refs=on_rules.iter().collect::<Vec<_>>();
    scan_library_song_refs(scan,song,items,&on_rule_refs)
}

/// Reference-taking scan core used by the worker driver; it preserves upstream's ordered
/// `onRuleIds` selection without needing compiled rules to be cloneable.
pub fn scan_library_song_refs(scan:&mut Value,song:&Value,items:&[CompiledRule],on_rules:&[&CompiledRule]){
    let lines=song.get("lines").and_then(Value::as_array).cloned().unwrap_or_default();
    let total=lines.len();
    let mut counts:std::collections::HashMap<String,usize>=std::collections::HashMap::new();
    let mut song_hits=json!({"key":song.get("key").cloned().unwrap_or(Value::Null),"title":song.get("title").cloned().unwrap_or(Value::Null),"mid":false,"lines":[]});
    let title=song.get("title").and_then(Value::as_str);
    for (line_index,line) in lines.iter().enumerate(){
        let text=line.as_str().unwrap_or("");let mid=is_mid_song_line(line_index,total);
        let mut hit_ids=Vec::new();
        for item in items{
            if !rule_hits(item,text,line_index,total){continue}
            hit_ids.push(item.rule.id.clone());*counts.entry(item.rule.id.clone()).or_insert(0)+=1;
            let mut stats=scan.pointer_mut(&format!("/perRule/{}",item.rule.id)).cloned().unwrap_or_else(empty_stats);
            bump(&mut stats,"lines");
            if stats.get("examples").and_then(Value::as_array).is_some_and(|x|x.len()<4){stats["examples"].as_array_mut().unwrap().push(hit(text,title,mid))}
            if mid{bump(&mut stats,"midLines");if stats.get("midExamples").and_then(Value::as_array).is_some_and(|x|x.len()<3){stats["midExamples"].as_array_mut().unwrap().push(hit(text,title,mid))}}
            scan["perRule"][item.rule.id.clone()]=stats;
        }
        if let Some(first)=on_rules.iter().find(|rule|hit_ids.iter().any(|id|id==&rule.rule.id)){
            song_hits["lines"].as_array_mut().unwrap().push(json!({"text":text,"ruleId":first.rule.id,"mid":mid}));
            if mid{song_hits["mid"]=json!(true)}
            bump(scan,"removedLines");if mid{bump(scan,"midLines")}
        }
    }
    for (id,count) in counts{
        let mut stats=scan["perRule"][id.clone()].clone();bump(&mut stats,"songs");
        if count*2>total{bump(&mut stats,"overHalfSongs")}
        scan["perRule"][id]=stats;
    }
    if song_hits.get("lines").and_then(Value::as_array).is_some_and(|x|!x.is_empty()){keep_shown(scan,song_hits);bump(scan,"removedSongs")}
    bump(scan,"checked");
}

/// Upstream worker progress cadence (`PARTIAL_MS`).
pub const LIBRARY_SCAN_PARTIAL_MS:u64=1000;

/// Runs the upstream `lyricLibraryScan.worker.ts` scan loop with the only two host seams injected:
/// a millisecond clock and a snapshot sink. Partial snapshots are posted after a song when at
/// least one second elapsed, then the same scan is posted once more with `complete: true`. The
/// caller controls execution context/cancellation; this function intentionally does not pretend
/// that an in-progress fancy-regex call can be killed from outside.
pub fn run_library_scan_worker<C,P>(songs:&[Value],items:&[CompiledRule],on_rule_ids:&[&str],mut now_ms:C,mut post:P)->Value
where
    C:FnMut()->u64,
    P:FnMut(&Value),
{
    let on_rules=on_rule_ids.iter().flat_map(|id|items.iter().filter(move|item|item.rule.id==*id)).collect::<Vec<_>>();
    let item_ids=items.iter().map(|item|item.rule.id.as_str()).collect::<Vec<_>>();
    let mut scan=start_library_scan(&item_ids,songs.len());
    let mut posted=now_ms();
    for song in songs{
        scan_library_song_refs(&mut scan,song,items,&on_rules);
        if now_ms().saturating_sub(posted)>=LIBRARY_SCAN_PARTIAL_MS{
            post(&scan);
            posted=now_ms();
        }
    }
    scan["complete"]=json!(true);
    post(&scan);
    scan
}
