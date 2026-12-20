use regex::Regex;
use serde_json::{Value, json};
use std::sync::OnceLock;
use url::Url;

pub const MAX_BLOCKS: usize = 600;
pub const MAX_DEPTH: usize = 4;
pub const MAX_SPAN: usize = 2048;

fn chars(text: &str) -> Vec<char> {
    text.chars().collect()
}
fn slice(chars: &[char], start: usize, end: usize) -> String {
    chars[start.min(chars.len())..end.min(chars.len())].iter().collect()
}
fn find_within(chars: &[char], needle: char, from: usize) -> Option<usize> {
    (from..chars.len()).find(|index| chars[*index] == needle).filter(|found| *found - from <= MAX_SPAN)
}
fn find_within_str(chars: &[char], needle: &[char], from: usize) -> Option<usize> {
    if needle.is_empty() {
        return Some(from);
    }
    (from..=chars.len().saturating_sub(needle.len()))
        .find(|index| chars[*index..*index + needle.len()] == *needle)
        .filter(|found| *found - from <= MAX_SPAN)
}
fn https_href(value: &str, base: Option<&str>) -> Option<String> {
    let url = match base {
        Some(base) => Url::parse(base).ok()?.join(value).ok()?,
        None => Url::parse(value).ok()?,
    };
    (url.scheme() == "https" && url.username().is_empty() && url.password().is_none()).then(|| url.to_string())
}
fn closing_bracket(chars: &[char], start: usize) -> Option<usize> {
    let mut depth = 0usize;
    let last = chars.len().min(start + MAX_SPAN);
    let mut index = start;
    while index < last {
        match chars[index] {
            '\\' => {
                index += 2;
                continue;
            }
            '[' => depth += 1,
            ']' => {
                depth = depth.saturating_sub(1);
                if depth == 0 {
                    return Some(index);
                }
            }
            _ => {}
        }
        index += 1;
    }
    None
}
fn escaped_next(char: char) -> bool {
    matches!(char, '\\' | '`' | '*' | '_' | '[' | ']' | '(' | ')' | '#' | '!' | '>' | '-')
}

pub fn parse_readme_inline(text: &str, base: Option<&str>, image_origin: Option<&str>, depth: usize) -> Vec<Value> {
    let chars = chars(text);
    let mut out = Vec::new();
    let mut buffer = String::new();
    let mut index = 0usize;
    macro_rules! flush{()=>{if !buffer.is_empty(){out.push(json!({"type":"text","text":buffer}));buffer=String::new()}}}
    while index < chars.len() {
        let char = chars[index];
        if char == '\\' && index + 1 < chars.len() && escaped_next(chars[index + 1]) {
            buffer.push(chars[index + 1]);
            index += 2;
            continue;
        }
        if char == '`' {
            if let Some(end) = find_within(&chars, '`', index + 1).filter(|end| *end > index) {
                flush!();
                out.push(json!({"type":"code","text":slice(&chars,index+1,end)}));
                index = end + 1;
                continue;
            }
        }
        if depth < MAX_DEPTH && (char == '*' || char == '_') {
            let double = chars.get(index + 1) == Some(&char);
            let marker_len = if double { 2 } else { 1 };
            let end = if double {
                find_within_str(&chars, &[char, char], index + marker_len)
            } else {
                find_within(&chars, char, index + marker_len)
            };
            let starts_word =
                char == '*' || index == 0 || chars[index - 1].is_whitespace() || matches!(chars[index - 1], '(' | '[');
            if let Some(end) = end {
                if starts_word && end > index + marker_len && chars.get(index + marker_len) != Some(&' ') {
                    flush!();
                    let children =
                        parse_readme_inline(&slice(&chars, index + marker_len, end), base, image_origin, depth + 1);
                    out.push(json!({"type":if double{"strong"}else{"em"},"children":children}));
                    index = end + marker_len;
                    continue;
                }
            }
        }
        let is_image = char == '!' && chars.get(index + 1) == Some(&'[');
        if char == '[' || is_image {
            let open = if is_image { index + 1 } else { index };
            if let Some(close) =
                closing_bracket(&chars, open).filter(|close| *close > open && chars.get(*close + 1) == Some(&'('))
            {
                if let Some(end) = find_within(&chars, ')', close + 2).filter(|end| *end > close) {
                    let label = slice(&chars, open + 1, close);
                    let target_text = slice(&chars, close + 2, end);
                    let target = target_text.trim().split_whitespace().next().unwrap_or("");
                    let href = https_href(target, base);
                    flush!();
                    if is_image {
                        let allowed = href.as_ref().is_some_and(|href| {
                            image_origin.is_some_and(|origin| href.starts_with(&format!("{origin}/")))
                        });
                        if allowed {
                            out.push(json!({"type":"image","src":href,"alt":label}))
                        } else if let Some(href) = href {
                            out.push(json!({"type":"link","href":href,"children":[{"type":"text","text":if label.is_empty(){href.clone()}else{label.clone()}}]}))
                        } else if !label.is_empty() {
                            out.push(json!({"type":"text","text":label}))
                        }
                    } else if href.is_some() && depth < MAX_DEPTH {
                        out.push(json!({"type":"link","href":href.unwrap(),"children":parse_readme_inline(&label,base,image_origin,depth+1)}));
                    } else if depth < MAX_DEPTH {
                        out.extend(parse_readme_inline(&label, base, image_origin, depth + 1));
                    } else {
                        out.push(json!({"type":"text","text":label}))
                    }
                    index = end + 1;
                    continue;
                }
            }
        }
        if char == '<' {
            if let Some(end) = find_within(&chars, '>', index + 1).filter(|end| *end > index) {
                let inner = slice(&chars, index + 1, end);
                let href = if inner.starts_with("https://") && !inner.chars().any(char::is_whitespace) {
                    https_href(&inner, None)
                } else {
                    None
                };
                if let Some(href) = href {
                    flush!();
                    out.push(json!({"type":"link","href":href,"children":[{"type":"text","text":inner}]}));
                    index = end + 1;
                    continue;
                }
            }
        }
        buffer.push(char);
        index += 1;
    }
    flush!();
    out
}

fn regex(pattern: &str) -> &'static Regex {
    static RE: OnceLock<Vec<(&'static str, Regex)>> = OnceLock::new();
    let all = RE.get_or_init(|| {
        vec![
            (r"^\s{0,3}([-*+]|\d{1,9}[.)])\s+(.*)$", Regex::new(r"^\s{0,3}([-*+]|\d{1,9}[.)])\s+(.*)$").unwrap()),
            (r"^\s{0,3}(#{1,6})\s+(.*?)\s*#*\s*$", Regex::new(r"^\s{0,3}(#{1,6})\s+(.*?)\s*#*\s*$").unwrap()),
            (r"^\s{0,3}(```|~~~)", Regex::new(r"^\s{0,3}(```|~~~)").unwrap()),
        ]
    });
    &all.iter().find(|(key, _)| *key == pattern).unwrap().1
}

fn indented_prefix(line: &str, max_spaces: usize) -> Option<&str> {
    let spaces = line.chars().take_while(|char| *char == ' ').count();
    (spaces <= max_spaces).then(|| &line[spaces..])
}
fn is_rule(line: &str) -> bool {
    let Some(rest) = indented_prefix(line, 3) else { return false };
    let mut marker = None;
    let mut count = 0;
    for char in rest.chars() {
        if char.is_whitespace() {
            continue;
        }
        match marker {
            None => {
                if matches!(char, '-' | '*' | '_') {
                    marker = Some(char);
                    count = 1
                } else {
                    return false;
                }
            }
            Some(first) if char == first => count += 1,
            _ => return false,
        }
    }
    count >= 3
}
fn quote_rest(line: &str) -> Option<String> {
    let rest = indented_prefix(line, 3)?;
    rest.strip_prefix('>').map(|rest| rest.strip_prefix(' ').unwrap_or(rest).to_owned())
}
fn list_continuation(line: &str) -> bool {
    line.starts_with("  ") && line.trim_start().chars().next().is_some_and(|char| !char.is_whitespace())
}

pub fn parse_readme(source: &str, base: Option<&str>, image_origin: Option<&str>) -> Vec<Value> {
    let lines: Vec<String> = source.replace("\r\n", "\n").replace('\r', "\n").split('\n').map(str::to_owned).collect();
    let mut blocks = Vec::new();
    let mut paragraph = Vec::<String>::new();
    let mut list: Option<(bool, Vec<String>)> = None;
    let mut quote = Vec::<String>::new();
    macro_rules! inline {
        ($text:expr) => {
            parse_readme_inline(&$text, base, image_origin, 0)
        };
    }
    macro_rules! flush_paragraph{()=>{if !paragraph.is_empty(){blocks.push(json!({"type":"paragraph","children":inline!(paragraph.join(" "))}))}paragraph.clear()}}
    macro_rules! flush_list{()=>{if let Some((ordered,items))=list.take(){blocks.push(json!({"type":"list","ordered":ordered,"items":items.iter().map(|item|inline!(item.clone())).collect::<Vec<_>>()}))}}}
    macro_rules! flush_quote{()=>{if !quote.is_empty(){blocks.push(json!({"type":"quote","children":inline!(quote.join(" "))}))}quote.clear()}}
    macro_rules! flush_all {
        () => {
            flush_paragraph!();
            flush_list!();
            flush_quote!()
        };
    }
    let mut index = 0usize;
    while index < lines.len() && blocks.len() < MAX_BLOCKS {
        let line = &lines[index];
        if let Some(fence) = regex(r"^\s{0,3}(```|~~~)").captures(line) {
            flush_all!();
            let marker = fence.get(1).unwrap().as_str();
            let mut code = Vec::new();
            index += 1;
            while index < lines.len() && !lines[index].trim_start().starts_with(marker) {
                code.push(lines[index].clone());
                index += 1
            }
            blocks.push(json!({"type":"code","text":code.join("\n")}));
            index += 1;
            continue;
        }
        if line.trim().is_empty() {
            flush_all!();
            index += 1;
            continue;
        }
        if let Some(heading) = regex(r"^\s{0,3}(#{1,6})\s+(.*?)\s*#*\s*$").captures(line) {
            flush_all!();
            blocks.push(json!({"type":"heading","level":heading.get(1).unwrap().as_str().len().min(4),"children":inline!(heading.get(2).unwrap().as_str().to_owned())}));
            index += 1;
            continue;
        }
        if is_rule(line) {
            flush_all!();
            blocks.push(json!({"type":"rule"}));
            index += 1;
            continue;
        }
        if let Some(stripped) = quote_rest(line) {
            flush_paragraph!();
            flush_list!();
            quote.push(stripped);
            index += 1;
            continue;
        }
        if let Some(item) = regex(r"^\s{0,3}([-*+]|\d{1,9}[.)])\s+(.*)$").captures(line) {
            flush_paragraph!();
            flush_quote!();
            let ordered = item.get(1).unwrap().as_str().chars().next().is_some_and(|char| char.is_ascii_digit());
            if list.as_ref().is_none_or(|(was, _)| *was != ordered) {
                flush_list!();
                list = Some((ordered, vec![]))
            }
            list.as_mut().unwrap().1.push(item.get(2).unwrap().as_str().into());
            index += 1;
            continue;
        }
        if list.is_some() && list_continuation(line) {
            if let Some((_, items)) = list.as_mut() {
                if let Some(last) = items.last_mut() {
                    last.push(' ');
                    last.push_str(line.trim())
                }
            }
            index += 1;
            continue;
        }
        flush_list!();
        flush_quote!();
        paragraph.push(line.trim().into());
        index += 1;
    }
    flush_all!();
    blocks
}
