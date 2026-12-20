//! Staff/credit line recognition, ported from upstream
//! `src/utils/lyrics/staffCredits.ts` (matchers) and the pure-music notice
//! detection of `src/utils/lyrics/pureMusic.ts`. The keyword list is
//! verbatim upstream; the regexes are rebuilt with identical semantics.

use std::sync::LazyLock;

use regex::Regex;

/// Upstream STAFF_ROLE_KEYWORDS, verbatim.
const STAFF_ROLE_KEYWORDS: &[&str] = &[
    "作词",
    "作曲",
    "词",
    "曲",
    "编曲",
    "制作人",
    "演唱",
    "吉他",
    "贝斯",
    "混音",
    "母带",
    "录音",
    "监制",
    "出品",
    "策划",
    "统筹",
    "设计",
    "宣传",
    "运营",
    "总监",
    "鸣谢",
    "工作室",
    "版权",
    "发行",
    "艺人统筹",
    "制作总监",
    "总顾问",
    "出品人",
    "总监制",
    "战略",
    "视觉",
    "资产管理",
    "总策划",
    "音乐总监",
    "制作统筹",
    "音乐版权",
    "创意顾问",
    "平面设计",
    "宣传物料",
    "黑胶设计",
    "项目总统筹",
    "艺人协力",
    "项目协力",
    "策略行销",
    "视觉统筹",
    "媒介",
    "宣传营销",
    "联合出品",
    "协办单位",
    "宣发合作伙伴",
    "独家短视频平台",
    "主题歌音乐专辑工作团队",
    "工作室负责人",
    "协作",
    "平面摄影师",
    "海报设计团队",
    "企划",
    "和声编写",
    "画师",
    "场景画师",
    "PV底图",
    "美工",
    "题字",
    "视频",
    "人声后期",
    "PV",
    "封面",
    "单曲封面",
    "单曲封面及标准字设计",
    "单曲封面摄影",
    "歌词字幕",
    "歌手",
    "原唱",
    "和声",
    "弦乐",
    "键盘",
    "鼓",
    "制作",
    "Producer",
    "Composer",
    "Lyricist",
    "Arranger",
    "Vocal",
    "Guitar",
    "Bass",
    "Mixing",
    "Mastering",
    "Recording",
    "Arrangement",
    "Lyrics",
    "Music",
];

fn keyword_group() -> String {
    let escaped: Vec<String> = STAFF_ROLE_KEYWORDS.iter().map(|kw| regex::escape(kw)).collect();
    format!("(?:{})", escaped.join("|"))
}

static BUILT_IN_STAFF_REGEX: LazyLock<Regex> = LazyLock::new(|| {
    let group = keyword_group();
    // Upstream BUILT_IN_STAFF_PATTERN: optional opening bracket, keyword chain
    // separated by /、&+,，·・和, optional latin alias, optional closing
    // bracket, colon, content. Case insensitive.
    let pattern = format!(
        r"^\s*[\[（(【]?\s*{group}(?:\s*[/、&+,，·・和]?\s*{group})*(?:\s*[A-Za-z][A-Za-z0-9 .&'/-]*)?\s*[\]）)】]?\s*[:：]\s*\S"
    );
    regex::RegexBuilder::new(&pattern).case_insensitive(true).build().unwrap()
});

static STAFF_BY_PREFIX: LazyLock<Regex> = LazyLock::new(|| {
    regex::RegexBuilder::new(r"^\s*(?:produced|written|composed|arranged|mixed|mastered|recorded|performed)\s+by\s+\S")
        .case_insensitive(true)
        .build()
        .unwrap()
});

static SPACED_STAFF_REGEX: LazyLock<Regex> = LazyLock::new(|| {
    let group = keyword_group();
    let pattern = format!(r"^\s*{group}(?:\s*[/、&+,，·・和]\s*{group})*\s+\S");
    regex::RegexBuilder::new(&pattern).case_insensitive(true).build().unwrap()
});

static COLON_SHAPED_REGEX: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^[^:：，。！？；…!?]{1,60}[:：]\s*\S").unwrap());

static FILLER_REGEX: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^[^\p{L}\p{N}]+$").unwrap());

static HEADER_LINE_REGEX: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\s[-–—]\s").unwrap());

fn trimmed(text: &str) -> &str {
    text.trim()
}

/// Upstream createStaffCreditMatcher with the built-in wordlist (no custom
/// pattern): the keyword regex or the `… by X` prefix form.
pub fn is_staff_credit_line(text: &str) -> bool {
    let text = trimmed(text);
    !text.is_empty() && (BUILT_IN_STAFF_REGEX.is_match(text) || STAFF_BY_PREFIX.is_match(text))
}

/// Upstream isSpacedStaffLine: colon-less credit shape, keywords as the first
/// whitespace-delimited span followed by content.
pub fn is_spaced_staff_line(text: &str) -> bool {
    SPACED_STAFF_REGEX.is_match(trimmed(text))
}

/// Upstream isColonShaped: a field-name–colon–content shape, the field at
/// most 60 chars and free of sentence punctuation.
pub fn is_colon_shaped(text: &str) -> bool {
    COLON_SHAPED_REGEX.is_match(trimmed(text))
}

/// Upstream isFillerLine: empty or at most 8 chars of pure symbols/punctuation.
pub fn is_filler_line(text: &str) -> bool {
    let text = trimmed(text);
    text.is_empty() || (text.chars().count() <= 8 && FILLER_REGEX.is_match(text))
}

/// Upstream HEADER_LINE_PATTERN `/\s[-–—]\s/` — the "title - artist" shape.
pub fn is_header_line(text: &str) -> bool {
    HEADER_LINE_REGEX.is_match(text)
}

// ---- pure music notice detection (upstream pureMusic.ts) ----

static LRC_TAG_PATTERN: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\[[^\]]*]").unwrap());
static WORD_TIMING_TAG_PATTERN: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"<[\d:.,\s]*>|\(\d+,\d+,\d+\)").unwrap());
static JSON_LINE_PATTERN: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^\s*\{.*}\s*$").unwrap());
static NOTICE_IGNORED_CHARS: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"[\s\p{P}\p{S}]+").unwrap());
static PURE_MUSIC_NOTICE_LINE: LazyLock<Regex> = LazyLock::new(|| {
    // Upstream: optional 此/本 + optional 首 + optional 歌曲-family noun +
    // optional 为/是, optional 没有/无 + 填词/歌词 + 的, then the anchored
    // 纯音乐(敬)请(您/你)欣赏 body, traditional variants included.
    let prefix = r"(?:[此本](?:首)?(?:歌曲|曲目|作品|乐曲|曲)?[为是]?)?(?:(?:没有|无)(?:填词|歌词)的)?";
    Regex::new(&format!("^{prefix}[纯純]音[乐樂]敬?[请請][您你]?欣[赏賞]$")).unwrap()
});

/// Upstream splitCleanLyricLines: BOM dropped, every bracket tag and word
/// timing tag removed, blank and whole-line-JSON lines dropped.
fn split_clean_lyric_lines(text: &str) -> Vec<String> {
    text.replace('\u{feff}', "")
        .split('\n')
        .map(|line| {
            let line = line.strip_suffix('\r').unwrap_or(line);
            let no_tags = LRC_TAG_PATTERN.replace_all(line, "");
            let no_tags = WORD_TIMING_TAG_PATTERN.replace_all(&no_tags, "");
            no_tags.trim().to_owned()
        })
        .filter(|line| !line.is_empty() && !JSON_LINE_PATTERN.is_match(line))
        .collect()
}

fn is_pure_music_notice_line(line: &str) -> bool {
    let stripped = NOTICE_IGNORED_CHARS.replace_all(line, "");
    PURE_MUSIC_NOTICE_LINE.is_match(&stripped)
}

/// Companion lines allowed next to the notice: staff credits, colon-shaped
/// metadata, spaced credits, fillers, "title - artist" headers.
fn is_notice_companion_line(line: &str) -> bool {
    is_staff_credit_line(line)
        || is_colon_shaped(line)
        || is_spaced_staff_line(line)
        || is_filler_line(line)
        || is_header_line(line)
}

/// Upstream isPureMusicLyricText: at least one whole-line pure-music notice,
/// and everything else only companions. Any real lyric line fails it; empty
/// text is NOT pure music.
pub fn is_pure_music_lyric_text(text: &str) -> bool {
    let mut has_notice = false;
    for line in split_clean_lyric_lines(text) {
        if is_pure_music_notice_line(&line) {
            has_notice = true;
            continue;
        }
        if !is_notice_companion_line(&line) {
            return false;
        }
    }
    has_notice
}

/// Upstream isPureMusicLyricLines: the same rule over parsed lines.
pub fn is_pure_music_lyric_lines(lines: &[folia_core::Line]) -> bool {
    !lines.is_empty()
        && is_pure_music_lyric_text(&lines.iter().map(|line| line.text.as_str()).collect::<Vec<_>>().join("\n"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn notice_variants() {
        assert!(is_pure_music_lyric_text("纯音乐，请欣赏"));
        assert!(is_pure_music_lyric_text("此歌曲为没有填词的纯音乐，请您欣赏"));
        assert!(is_pure_music_lyric_text("本曲目是纯音乐请欣赏"));
        assert!(is_pure_music_lyric_text("純音樂，請欣賞"));
        assert!(!is_pure_music_lyric_text(""));
        assert!(!is_pure_music_lyric_text("纯音乐，请欣赏\nreal lyric line here"));
        assert!(!is_pure_music_lyric_text("这首歌不是纯音乐\nmore text"));
    }
}
