//! Port of upstream `sources/qq/core/qqArtistAliases.ts` — lyrics@1.getArtistAliases: the other
//! names singers are registered under in QQ's own data (あいみょん is 「爱缪」 there), for the
//! lyric match's rescoring. Reads only the singer's own record: musicu `GetSingerDetail`'s
//! `ex_info.foreign_name` plus the bracketed name at the end of `basic_info.name` when it looks
//! like a name. A song's `desc`, lyric headers and album names talk about other people and are
//! never read.

use super::musicu::Client;
use crate::OmniError;
use serde_json::{Value, json};
use std::collections::HashMap;

/// One request carries at most this many singer mids (upstream measured 40 answering fine).
const SINGER_MIDS_PER_REQUEST: usize = 40;
/// What a singer mid looks like (alphanumeric); anything else is not asked.
fn is_singer_mid(id: &str) -> bool {
    !id.is_empty() && id.len() <= 32 && id.bytes().all(|byte| byte.is_ascii_alphanumeric())
}

fn same_name(a: &str, b: &str) -> bool {
    // Upstream normalizes NFKC; unicode-normalization is not a dependency here, and the
    // case-folded comparison covers the ASCII/Latin cases the aliases matter for.
    a.to_lowercase() == b.to_lowercase()
}

/// Upstream's describing-word guard: QQ also uses the trailing bracket for disambiguation notes
/// (「某人 (台湾男歌手)」), and a note is never a name. Rather miss one name than take a note.
fn looks_like_name(text: &str) -> bool {
    const MAX: usize = 40;
    const DESCRIBING: [&str; 32] = [
        "歌手", "乐队", "樂隊", "乐团", "樂團", "组合", "組合", "男", "女", "艺人", "藝人", "演员", "演員", "主唱", "成员", "成員", "原唱",
        "翻唱", "配音", "声优", "聲優", "作曲", "作词", "作詞", "制作", "製作", "音乐人", "音樂人", "歌姬", "偶像", "团体", "團體",
    ];
    text.chars().count() <= MAX && !DESCRIBING.iter().any(|word| text.contains(word))
}

/// `readQqSingerAliases`: foreign names split on the upstream separators (never commas or
/// slashes — names like "Earth, Wind & Fire" carry those), plus the bracketed trailing name.
pub(crate) fn read_singer_aliases(singer: &Value) -> Option<(String, Vec<String>)> {
    let basic = singer.get("basic_info")?;
    let mid = basic.get("singer_mid").and_then(Value::as_str).unwrap_or("");
    if mid.is_empty() {
        return None;
    }
    let written = basic.get("name").and_then(Value::as_str).unwrap_or("").trim();
    // Trailing bracket: `(name)` or `（name）` at the very end.
    let mut name = written.to_string();
    let mut bracketed: Option<String> = None;
    for (open, close) in [('(', ')'), ('（', '）')] {
        if let Some(start) = written.rfind(open)
            && written.ends_with(close)
        {
            let inner = written[start + open.len_utf8()..written.len() - close.len_utf8()].trim();
            if !inner.is_empty() && !inner.contains(['(', ')', '（', '）']) {
                bracketed = Some(inner.to_string());
                name = written[..start].trim().to_string();
                break;
            }
        }
    }
    let foreign = singer.pointer("/ex_info/foreign_name").and_then(Value::as_str).unwrap_or("");
    let mut listed: Vec<String> = foreign
        .split(['、', '；', ';'])
        .map(str::trim)
        .filter(|alias| !alias.is_empty())
        .map(str::to_string)
        .collect();
    if let Some(bracket) = bracketed
        && looks_like_name(&bracket)
    {
        listed.push(bracket);
    }
    let mut aliases: Vec<String> = Vec::new();
    for alias in listed {
        let alias = alias.trim().to_string();
        if alias.is_empty() || same_name(&alias, &name) {
            continue;
        }
        if !aliases.iter().any(|kept| same_name(kept, &alias)) {
            aliases.push(alias);
        }
    }
    Some((mid.to_string(), aliases))
}

/// `getQqArtistAliases`: the aliases of these singer mids, one musicu call per group of forty.
/// Singers the call or a sub-answer does not cover are simply absent — the host treats them as
/// having no aliases and asks again another time.
pub async fn artist_aliases(client: &Client, mids: &[String]) -> Result<HashMap<String, Vec<String>>, OmniError> {
    let mids: Vec<String> = mids.iter().filter(|mid| is_singer_mid(mid)).cloned().collect();
    if mids.is_empty() {
        return Ok(HashMap::new());
    }
    let mut out = HashMap::new();
    for group in mids.chunks(SINGER_MIDS_PER_REQUEST) {
        let param = json!({
            "singer_mids": group,
            "ex_singer": 1,
            "wiki_singer": 0,
            "group_singer": 0,
            "pic": 0,
            "photos": 0,
        });
        let answer = client
            .anonymous("music.musichallSinger.SingerInfoInter", "GetSingerDetail", param)
            .await?;
        let singers = answer.get("singer_list").and_then(Value::as_array).cloned().unwrap_or_default();
        for singer in &singers {
            if let Some((mid, aliases)) = read_singer_aliases(singer)
                && !aliases.is_empty()
            {
                out.insert(mid, aliases);
            }
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::read_singer_aliases;
    use serde_json::json;

    #[test]
    fn foreign_names_split_and_dedup() {
        let singer = json!({
            "basic_info": { "singer_mid": "abc123", "name": "爱缪" },
            "ex_info": { "foreign_name": "あいみょん、Aimyon" },
        });
        let (mid, aliases) = read_singer_aliases(&singer).unwrap();
        assert_eq!(mid, "abc123");
        assert_eq!(aliases, vec!["あいみょん".to_string(), "Aimyon".to_string()]);
    }

    #[test]
    fn bracketed_name_kept_when_it_looks_like_a_name() {
        let singer = json!({
            "basic_info": { "singer_mid": "m1", "name": "爱缪 (あいみょん)" },
            "ex_info": { "foreign_name": "" },
        });
        let (_, aliases) = read_singer_aliases(&singer).unwrap();
        assert_eq!(aliases, vec!["あいみょん".to_string()]);
    }

    #[test]
    fn bracketed_disambiguation_notes_are_not_names() {
        let singer = json!({
            "basic_info": { "singer_mid": "m2", "name": "张三 (台湾男歌手)" },
            "ex_info": { "foreign_name": "" },
        });
        let (_, aliases) = read_singer_aliases(&singer).unwrap();
        assert!(aliases.is_empty());
    }

    #[test]
    fn commas_and_slashes_never_split() {
        let singer = json!({
            "basic_info": { "singer_mid": "m3", "name": "EWF" },
            "ex_info": { "foreign_name": "Earth, Wind & Fire" },
        });
        let (_, aliases) = read_singer_aliases(&singer).unwrap();
        assert_eq!(aliases, vec!["Earth, Wind & Fire".to_string()]);
    }

    #[test]
    fn alias_matching_the_name_itself_drops() {
        let singer = json!({
            "basic_info": { "singer_mid": "m4", "name": "爱缪" },
            "ex_info": { "foreign_name": "爱缪" },
        });
        let (_, aliases) = read_singer_aliases(&singer).unwrap();
        assert!(aliases.is_empty());
    }
}
