// The character's little doings between the music's, picked by weight with cool-downs,
// and the props a lyric's keyword brings.

use icu_properties::{CodePointMapData, props::GeneralCategory};
use unicode_script::{Script, UnicodeScript};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum TrickId {
    Stretch,
    Yawn,
    SwingLegs,
    LookAround,
    Scratch,
    RubEyes,
    Doze,
    Read,
    Drink,
    Hum,
    Bubbles,
    Yoyo,
    Juggle,
    PaperPlane,
    Butterfly,
    KickStone,
    Tinker,
    Spin,
    Umbrella,
    Stargaze,
    SmellFlower,
    PetCat,
    CatchSnow,
    MoonGaze,
    Kite,
    HeartHands,
    Sunglasses,
    BirdOnHead,
    Fireflies,
    Fish,
    WaveBye,
}

impl TrickId {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Stretch => "stretch",
            Self::Yawn => "yawn",
            Self::SwingLegs => "swingLegs",
            Self::LookAround => "lookAround",
            Self::Scratch => "scratch",
            Self::RubEyes => "rubEyes",
            Self::Doze => "doze",
            Self::Read => "read",
            Self::Drink => "drink",
            Self::Hum => "hum",
            Self::Bubbles => "bubbles",
            Self::Yoyo => "yoyo",
            Self::Juggle => "juggle",
            Self::PaperPlane => "paperPlane",
            Self::Butterfly => "butterfly",
            Self::KickStone => "kickStone",
            Self::Tinker => "tinker",
            Self::Spin => "spin",
            Self::Umbrella => "umbrella",
            Self::Stargaze => "stargaze",
            Self::SmellFlower => "smellFlower",
            Self::PetCat => "petCat",
            Self::CatchSnow => "catchSnow",
            Self::MoonGaze => "moonGaze",
            Self::Kite => "kite",
            Self::HeartHands => "heartHands",
            Self::Sunglasses => "sunglasses",
            Self::BirdOnHead => "birdOnHead",
            Self::Fireflies => "fireflies",
            Self::Fish => "fish",
            Self::WaveBye => "waveBye",
        }
    }
}

pub const TRICK_IDS: &[TrickId] = &[
    TrickId::Stretch,
    TrickId::Yawn,
    TrickId::SwingLegs,
    TrickId::LookAround,
    TrickId::Scratch,
    TrickId::RubEyes,
    TrickId::Doze,
    TrickId::Read,
    TrickId::Drink,
    TrickId::Hum,
    TrickId::Bubbles,
    TrickId::Yoyo,
    TrickId::Juggle,
    TrickId::PaperPlane,
    TrickId::Butterfly,
    TrickId::KickStone,
    TrickId::Tinker,
    TrickId::Spin,
    TrickId::Umbrella,
    TrickId::Stargaze,
    TrickId::SmellFlower,
    TrickId::PetCat,
    TrickId::CatchSnow,
    TrickId::MoonGaze,
    TrickId::Kite,
    TrickId::HeartHands,
    TrickId::Sunglasses,
    TrickId::BirdOnHead,
    TrickId::Fireflies,
    TrickId::Fish,
    TrickId::WaveBye,
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Need {
    Feet,
    Free,
    Head,
}

#[derive(Clone, Copy, Debug)]
pub struct TrickDef {
    pub need: Need,
    pub seconds: [f64; 2],
    pub cooldown: f64,
    pub weight: f64,
    pub calm: bool,
}

use TrickId as T;

pub fn trick_def(id: TrickId) -> TrickDef {
    match id {
        T::Stretch => TrickDef { need: Need::Feet, seconds: [2.4, 3.4], cooldown: 40.0, weight: 1.0, calm: true },
        T::Yawn => TrickDef { need: Need::Head, seconds: [2.0, 2.8], cooldown: 45.0, weight: 1.0, calm: true },
        T::SwingLegs => TrickDef { need: Need::Free, seconds: [5.0, 8.0], cooldown: 50.0, weight: 1.0, calm: true },
        T::LookAround => TrickDef { need: Need::Head, seconds: [3.0, 5.0], cooldown: 25.0, weight: 1.2, calm: true },
        T::Scratch => TrickDef { need: Need::Free, seconds: [2.0, 3.0], cooldown: 30.0, weight: 1.0, calm: false },
        T::RubEyes => TrickDef { need: Need::Free, seconds: [1.8, 2.6], cooldown: 40.0, weight: 0.8, calm: false },
        T::Doze => TrickDef { need: Need::Head, seconds: [5.0, 8.0], cooldown: 60.0, weight: 0.8, calm: true },
        T::Read => TrickDef { need: Need::Free, seconds: [6.0, 9.0], cooldown: 50.0, weight: 1.0, calm: true },
        T::Drink => TrickDef { need: Need::Free, seconds: [4.0, 6.0], cooldown: 40.0, weight: 1.0, calm: true },
        T::Hum => TrickDef { need: Need::Head, seconds: [4.0, 6.0], cooldown: 30.0, weight: 1.0, calm: false },
        T::Bubbles => TrickDef { need: Need::Head, seconds: [4.0, 6.0], cooldown: 35.0, weight: 0.8, calm: false },
        T::Yoyo => TrickDef { need: Need::Feet, seconds: [4.0, 6.0], cooldown: 40.0, weight: 0.8, calm: false },
        T::Juggle => TrickDef { need: Need::Feet, seconds: [4.0, 6.0], cooldown: 40.0, weight: 0.8, calm: false },
        T::PaperPlane => TrickDef { need: Need::Feet, seconds: [4.5, 5.2], cooldown: 50.0, weight: 0.8, calm: false },
        T::Butterfly => TrickDef { need: Need::Feet, seconds: [5.0, 7.0], cooldown: 50.0, weight: 0.8, calm: false },
        T::KickStone => TrickDef { need: Need::Feet, seconds: [3.0, 3.6], cooldown: 35.0, weight: 0.8, calm: false },
        T::Tinker => TrickDef { need: Need::Feet, seconds: [3.0, 4.5], cooldown: 40.0, weight: 0.9, calm: false },
        T::Spin => TrickDef { need: Need::Feet, seconds: [1.6, 2.4], cooldown: 30.0, weight: 0.7, calm: false },
        T::Umbrella => TrickDef { need: Need::Free, seconds: [5.0, 7.0], cooldown: 60.0, weight: 0.0, calm: true },
        T::Stargaze => TrickDef { need: Need::Head, seconds: [4.0, 6.0], cooldown: 60.0, weight: 0.0, calm: true },
        T::SmellFlower => TrickDef { need: Need::Free, seconds: [3.0, 4.0], cooldown: 60.0, weight: 0.0, calm: true },
        T::PetCat => TrickDef { need: Need::Free, seconds: [5.0, 7.0], cooldown: 60.0, weight: 0.0, calm: false },
        T::CatchSnow => TrickDef { need: Need::Free, seconds: [4.0, 6.0], cooldown: 60.0, weight: 0.0, calm: false },
        T::MoonGaze => TrickDef { need: Need::Head, seconds: [4.0, 6.0], cooldown: 60.0, weight: 0.0, calm: true },
        T::Kite => TrickDef { need: Need::Feet, seconds: [6.0, 8.0], cooldown: 60.0, weight: 0.0, calm: false },
        T::HeartHands => TrickDef { need: Need::Free, seconds: [2.5, 3.5], cooldown: 60.0, weight: 0.0, calm: false },
        T::Sunglasses => TrickDef { need: Need::Head, seconds: [4.0, 6.0], cooldown: 60.0, weight: 0.0, calm: true },
        T::BirdOnHead => TrickDef { need: Need::Head, seconds: [5.0, 7.0], cooldown: 60.0, weight: 0.0, calm: false },
        T::Fireflies => TrickDef { need: Need::Head, seconds: [5.0, 7.0], cooldown: 60.0, weight: 0.0, calm: false },
        T::Fish => TrickDef { need: Need::Free, seconds: [3.5, 4.5], cooldown: 60.0, weight: 0.0, calm: false },
        T::WaveBye => TrickDef { need: Need::Free, seconds: [2.5, 3.5], cooldown: 60.0, weight: 0.0, calm: false },
    }
}

fn preference(character: &str, id: TrickId) -> Option<f64> {
    Some(match (character, id) {
        ("claude", T::Read) => 3.0,
        ("claude", T::Scratch) => 3.0,
        ("chatgpt", T::PaperPlane) => 3.0,
        ("deepseek", T::Bubbles) => 3.0,
        ("gemini", T::Spin) => 3.0,
        ("gemini", T::Stargaze) => 2.0,
        ("folia", T::Hum) => 3.0,
        ("original", T::KickStone) => 3.0,
        ("original", T::Yoyo) => 3.0,
        _ => return None,
    })
}

struct Keyword {
    trick: TrickId,
    words: &'static [&'static str],
    except: &'static [&'static str],
}

const KEYWORDS: &[Keyword] = &[
    Keyword { trick: T::Umbrella, words: &["雨", "rain", "raining", "rainy", "mưa", "hujan"], except: &[] },
    Keyword { trick: T::Stargaze, words: &["星", "star", "stars", "starry", "ngôi sao", "những vì sao", "bầu trời sao", "bintang"], except: &["星期", "明星", "歌星", "球星", "影星", "火星文"] },
    Keyword { trick: T::SmellFlower, words: &["花", "flower", "flowers", "blossom", "hoa", "bunga"], except: &["花了", "花钱", "花錢", "花费", "花費", "花时间", "花時間", "花心", "花样", "花樣", "天花板", "花火", "烟花", "煙花", "火花", "花光"] },
    Keyword { trick: T::PetCat, words: &["猫", "貓", "cat", "cats", "kitty", "mèo", "kucing"], except: &[] },
    Keyword { trick: T::CatchSnow, words: &["雪", "snow", "snowflake", "tuyết", "salju"], except: &[] },
    Keyword { trick: T::MoonGaze, words: &["月", "moon", "moonlight", "trăng", "rembulan", "sinar bulan", "cahaya bulan", "terang bulan", "bulan purnama"], except: &["岁月", "歲月", "月曜", "个月", "個月", "月份", "每月", "毎月", "今月", "先月", "来月", "年月", "正月", "ヶ月", "か月", "月日", "一月", "二月", "三月", "四月", "五月", "六月", "七月", "八月", "九月", "十月", "十一月", "十二月", "0月", "1月", "2月", "3月", "4月", "5月", "6月", "7月", "8月", "9月"] },
    Keyword { trick: T::Kite, words: &["风", "風", "wind", "gió", "angin"], except: &["风格", "風格", "作风", "作風", "风险", "風險", "风光", "風光", "风景", "風景", "风度", "風度", "风俗", "風俗", "風呂", "風邪", "风邪"] },
    Keyword { trick: T::HeartHands, words: &["爱", "愛", "心", "好き", "love", "heart", "yêu", "cinta"], except: &["小心", "中心", "点心", "點心", "心理", "核心", "重心", "伤心", "傷心", "担心", "擔心", "心碎", "死心", "关心", "關心", "心痛", "灰心"] },
    Keyword { trick: T::Sunglasses, words: &["太阳", "太陽", "阳光", "陽光", "sun", "sunshine", "mặt trời", "matahari"], except: &[] },
    Keyword { trick: T::BirdOnHead, words: &["鸟", "鳥", "bird", "birds", "chim", "burung"], except: &[] },
    Keyword { trick: T::Doze, words: &["梦", "夢", "ゆめ", "dream", "dreams", "dreaming", "mơ", "mimpi"], except: &[] },
    Keyword { trick: T::Yawn, words: &["夜", "night", "midnight", "đêm", "malam"], except: &[] },
    Keyword { trick: T::Drink, words: &["茶", "咖啡", "コーヒー", "coffee", "tea", "trà", "cà phê", "kopi", "teh"], except: &[] },
    Keyword { trick: T::Read, words: &["书", "書", "book", "books", "sách", "buku"], except: &["書く", "書い", "書か", "書き", "書け", "書こ", "秘书", "秘書", "书记", "書記", "书法", "書法"] },
    Keyword { trick: T::Spin, words: &["跳舞", "舞", "踊", "dance", "dancing", "nhảy múa", "khiêu vũ", "menari", "dansa"], except: &["舞台", "鼓舞"] },
    Keyword { trick: T::WaveBye, words: &["再见", "再見", "さよなら", "さようなら", "goodbye", "bye", "farewell", "tạm biệt", "selamat tinggal"], except: &[] },
    Keyword { trick: T::Fireflies, words: &["光", "ひかり", "light", "glow", "ánh sáng", "cahaya"], except: &["时光", "時光", "目光", "光是", "光阴", "光陰", "风光", "風光", "光临", "光臨", "光头", "光頭", "曝光", "眼光", "光棍", "观光", "觀光", "光荣", "光榮"] },
    Keyword { trick: T::Fish, words: &["海", "sea", "ocean", "biển", "laut"], except: &["脑海", "腦海", "人海", "上海", "海报", "海報", "海誓山盟"] },
];

fn cjk(text: &str) -> bool {
    text.chars().any(|ch| matches!(ch.script(), Script::Han | Script::Hiragana | Script::Katakana))
}

fn blanked(text: &str, exceptions: &[&str], word: &str) -> Vec<char> {
    let mut chars: Vec<char> = text.chars().collect();
    for common in exceptions.iter().filter(|common| common.contains(word)) {
        let target: Vec<char> = common.chars().collect();
        if target.is_empty() || target.len() > chars.len() {
            continue;
        }
        let mut at = 0;
        while at + target.len() <= chars.len() {
            if chars[at..at + target.len()] == target[..] {
                for slot in &mut chars[at..at + target.len()] {
                    *slot = '\0';
                }
                at += target.len();
            } else {
                at += 1;
            }
        }
    }
    chars
}

fn find_chars(haystack: &[char], needle: &[char], case_sensitive: bool) -> isize {
    if needle.is_empty() || needle.len() > haystack.len() {
        return -1;
    }
    let lower_hay;
    let lower_needle;
    let (haystack, needle) = if case_sensitive {
        (haystack.to_vec(), needle.to_vec())
    } else {
        lower_hay = haystack.iter().flat_map(|ch| ch.to_lowercase()).collect::<Vec<_>>();
        lower_needle = needle.iter().flat_map(|ch| ch.to_lowercase()).collect::<Vec<_>>();
        (lower_hay, lower_needle)
    };
    if needle.len() > haystack.len() {
        return -1;
    }
    for index in 0..=haystack.len() - needle.len() {
        if haystack[index..index + needle.len()] == needle[..] {
            return index as isize;
        }
    }
    -1
}

fn latin_number_mark(ch: char) -> bool {
    use GeneralCategory as G;
    if ch.script() == Script::Latin || ch.is_numeric() {
        return true;
    }
    matches!(CodePointMapData::<G>::new().get(ch), G::NonspacingMark | G::SpacingMark | G::EnclosingMark)
}

fn whole_word_at(text: &str, word: &str) -> isize {
    let text_chars: Vec<char> = text.chars().collect();
    let needle: Vec<char> = word.chars().collect();
    if needle.is_empty() {
        return -1;
    }
    let lower_text: Vec<char> = text_chars.iter().flat_map(|ch| ch.to_lowercase()).collect();
    let lower_needle: Vec<char> = needle.iter().flat_map(|ch| ch.to_lowercase()).collect();
    if lower_needle.len() > lower_text.len() {
        return -1;
    }
    // Lowercasing can expand a character; the fixture keywords do not use such characters. Match on the
    // original-length lattice by comparing the lowercase string slice-wise through char positions.
    let text_lower = text.to_lowercase();
    let needle_lower = word.to_lowercase();
    let text_lower_chars: Vec<char> = text_lower.chars().collect();
    let needle_lower_chars: Vec<char> = needle_lower.chars().collect();
    for index in 0..=text_lower_chars.len().saturating_sub(needle_lower_chars.len()) {
        if text_lower_chars[index..index + needle_lower_chars.len()] != needle_lower_chars[..] {
            continue;
        }
        let before = index.checked_sub(1).and_then(|i| text_lower_chars.get(i)).copied();
        let after = text_lower_chars.get(index + needle_lower_chars.len()).copied();
        if before.is_some_and(latin_number_mark) || after.is_some_and(latin_number_mark) {
            continue;
        }
        return index as isize;
    }
    -1
}

fn keyword_position(text: &str, _trick: TrickId, word: &str, except: &[&str]) -> isize {
    if cjk(word) {
        let blanked = blanked(text, except, word);
        let needle: Vec<char> = word.chars().collect();
        find_chars(&blanked, &needle, true)
    } else {
        whole_word_at(text, word)
    }
}

/// Every keyword in the line, one per doing, in the order they come.
pub fn keywords_in(text: &str) -> Vec<(TrickId, String)> {
    let normalized = text; // NFC is applied by callers when preparing lyrics; keyword order is unaffected here.
    let mut found: Vec<(TrickId, String, isize)> = Vec::new();
    for keyword in KEYWORDS {
        for word in keyword.words {
            let at = keyword_position(normalized, keyword.trick, word, keyword.except);
            if at >= 0 {
                match found.iter_mut().find(|(id, _, _)| *id == keyword.trick) {
                    Some((_, existing_word, existing_at)) if *existing_at > at => {
                        *existing_word = (*word).to_string();
                        *existing_at = at;
                    }
                    Some(_) => {}
                    None => found.push((keyword.trick, (*word).to_string(), at)),
                }
            }
        }
    }
    found.sort_by_key(|(_, _, at)| *at);
    found.into_iter().map(|(trick, word, _)| (trick, word)).collect()
}

pub fn keyword_in(text: &str) -> Option<(TrickId, String)> {
    keywords_in(text).into_iter().next()
}

pub fn weight_of(id: TrickId, character: &str) -> f64 {
    let prefer = preference(character, id);
    let base = trick_def(id).weight;
    let weight = if base > 0.0 { base } else if prefer.is_some() { 0.5 } else { 0.0 };
    weight * prefer.unwrap_or(1.0)
}

pub fn cooldown_of(id: TrickId, character: &str) -> f64 {
    trick_def(id).cooldown / preference(character, id).unwrap_or(1.0).max(1.0)
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Doing {
    pub id: TrickId,
    pub age: f64,
    pub clock: f64,
    pub length: f64,
    pub keyword: bool,
    pub variant: f64,
}

#[derive(Clone, Debug)]
pub struct PetInput<'a> {
    pub dt: f64,
    pub act: &'a str,
    pub left: f64,
    pub standing: bool,
    pub busy: bool,
    pub calm: bool,
    pub still: bool,
    pub character: &'a str,
    pub line: Option<(usize, &'a str)>,
}

pub const EDGE: f64 = 0.3;
const FIRST_GAP: f64 = 3.0;
const GAP: [f64; 2] = [4.0, 10.0];
const CALM_GAP: [f64; 2] = [8.0, 16.0];
const KEYWORD_GAP: f64 = 25.0;
const KEYWORD_AGAIN: f64 = 90.0;
const RECENT: usize = 3;

pub fn allows(need: Need, act: &str, standing: bool) -> bool {
    if act == "walk" {
        return false;
    }
    if need == Need::Head {
        return true;
    }
    if !matches!(act, "listen" | "look") {
        return false;
    }
    need == Need::Free || standing
}

struct Random(u32);

impl Random {
    fn next(&mut self) -> f64 {
        self.0 = self.0.wrapping_add(0x6d2b79f5);
        let mut t = self.0;
        t = ((t ^ (t >> 15)) as i32).wrapping_mul((t | 1) as i32) as u32;
        t ^= t.wrapping_add((((t ^ (t >> 7)) as i32).wrapping_mul((t | 61) as i32)) as u32);
        ((t ^ (t >> 14)) as f64) / 4294967296.0
    }
}

pub struct Pet {
    seed: u32,
    rand: Random,
    clock: f64,
    doing: Option<Doing>,
    wait: f64,
    ended_at: std::collections::HashMap<TrickId, f64>,
    keyword_at: std::collections::HashMap<TrickId, f64>,
    last_keyword: f64,
    recent: Vec<TrickId>,
    line_seen: isize,
    pending: Option<(Vec<TrickId>, usize)>,
    forced: Option<TrickId>,
}

impl Pet {
    pub fn new(seed: u32) -> Self {
        let mut pet = Self {
            seed,
            rand: Random(seed),
            clock: 0.0,
            doing: None,
            wait: FIRST_GAP,
            ended_at: Default::default(),
            keyword_at: Default::default(),
            last_keyword: f64::NEG_INFINITY,
            recent: Vec::new(),
            line_seen: -1,
            pending: None,
            forced: None,
        };
        pet.reset(Some(seed));
        pet
    }

    pub fn reset(&mut self, next_seed: Option<u32>) {
        let seed = next_seed.unwrap_or(self.seed);
        self.rand = Random(seed);
        self.clock = 0.0;
        self.doing = None;
        self.wait = FIRST_GAP;
        self.ended_at.clear();
        self.keyword_at.clear();
        self.last_keyword = f64::NEG_INFINITY;
        self.recent.clear();
        self.line_seen = -1;
        self.pending = None;
        self.forced = None;
    }

    fn between(&mut self, range: [f64; 2], calm: bool) -> f64 {
        let roll = self.rand.next();
        (range[0] + (range[1] - range[0]) * roll) * if calm { 1.5 } else { 1.0 }
    }

    fn fits(&self, id: TrickId, input: &PetInput<'_>, keyword: bool) -> bool {
        let def = trick_def(id);
        if input.calm && !def.calm {
            return false;
        }
        if !allows(def.need, input.act, input.standing) {
            return false;
        }
        if !keyword && self.clock - self.ended_at.get(&id).copied().unwrap_or(f64::NEG_INFINITY) < cooldown_of(id, input.character) {
            return false;
        }
        input.left > def.seconds[0] * if input.calm { 1.5 } else { 1.0 } + EDGE
    }

    fn start(&mut self, id: TrickId, input: &PetInput<'_>, keyword: bool) -> Doing {
        let length = self.between(trick_def(id).seconds, input.calm).min(input.left - EDGE);
        self.recent.retain(|other| *other != id);
        self.recent.push(id);
        if self.recent.len() > RECENT {
            self.recent.remove(0);
        }
        Doing { id, age: 0.0, clock: 0.0, length, keyword, variant: self.rand.next() }
    }

    fn finish(&mut self, calm: bool) {
        if let Some(doing) = self.doing.take() {
            self.ended_at.insert(doing.id, self.clock);
            self.wait = self.between(if calm { CALM_GAP } else { GAP }, false);
        }
    }

    fn pick_idle(&mut self, input: &PetInput<'_>) -> Option<TrickId> {
        let usable: Vec<_> = TRICK_IDS
            .iter()
            .copied()
            .filter(|id| self.fits(*id, input, false) && weight_of(*id, input.character) > 0.0)
            .collect();
        let fresh: Vec<_> = usable.iter().copied().filter(|id| !self.recent.contains(id)).collect();
        let candidates: Vec<(TrickId, f64)> = (if !fresh.is_empty() {
            fresh
        } else {
            usable.into_iter().filter(|id| Some(*id) != self.recent.last().copied()).collect()
        })
        .into_iter()
        .map(|id| (id, weight_of(id, input.character)))
        .collect();
        let total: f64 = candidates.iter().map(|(_, weight)| weight).sum();
        if total <= 0.0 {
            return None;
        }
        let mut roll = self.rand.next() * total;
        for (id, weight) in &candidates {
            roll -= weight;
            if roll <= 0.0 {
                return Some(*id);
            }
        }
        candidates.last().map(|(id, _)| *id)
    }

    fn put_away(&mut self) {
        if let Some(mut doing) = self.doing {
            if doing.length - doing.age > EDGE {
                doing.length = doing.age + EDGE;
                self.doing = Some(doing);
            }
        }
    }

    pub fn seek(&mut self) {
        self.put_away();
        self.line_seen = -1;
        self.pending = None;
    }

    pub fn force(&mut self, id: TrickId) {
        self.put_away();
        self.forced = Some(id);
    }

    pub fn step(&mut self, input: PetInput<'_>) -> Option<Doing> {
        if input.still {
            if let Some(doing) = self.doing.take() {
                self.ended_at.insert(doing.id, self.clock);
            }
            return None;
        }
        let dt = input.dt.clamp(0.0, 0.25);
        self.clock += dt;
        if let Some((index, text)) = input.line {
            if index as isize != self.line_seen {
                self.line_seen = index as isize;
                let tricks = if self.clock - self.last_keyword < KEYWORD_GAP {
                    Vec::new()
                } else {
                    keywords_in(text)
                        .into_iter()
                        .map(|(trick, _)| trick)
                        .filter(|trick| self.clock - self.keyword_at.get(trick).copied().unwrap_or(f64::NEG_INFINITY) >= KEYWORD_AGAIN)
                        .collect::<Vec<_>>()
                };
                self.pending = if tricks.is_empty() { None } else { Some((tricks, index)) };
            }
        }
        if self.pending.as_ref().is_some_and(|(_, line)| input.line.map(|(index, _)| index) != Some(*line)) {
            self.pending = None;
        }

        if let Some(mut doing) = self.doing {
            doing.age += dt;
            doing.clock += dt * if input.calm { 0.5 } else { 1.0 };
            let ending = input.busy || !allows(trick_def(doing.id).need, input.act, input.standing) || (input.calm && !trick_def(doing.id).calm);
            self.doing = Some(doing);
            if ending {
                self.put_away();
            }
            if self.doing.is_some_and(|doing| doing.age >= doing.length) {
                self.finish(input.calm);
            }
        }
        if input.busy {
            return self.doing;
        }
        if let Some(forced) = self.forced {
            if self.doing.is_none() && allows(trick_def(forced).need, input.act, input.standing) {
                let mut forced_input = input.clone();
                forced_input.left = input.left.max(10.0);
                self.doing = Some(self.start(forced, &forced_input, false));
                self.forced = None;
            }
        }
        let ready = if self.pending.is_some() && self.doing.is_none_or(|doing| !doing.keyword) {
            self.pending.as_ref().and_then(|(tricks, _)| tricks.iter().copied().find(|trick| self.fits(*trick, &input, true)))
        } else {
            None
        };
        if let Some(ready) = ready {
            self.put_away();
            if self.doing.is_none() {
                self.doing = Some(self.start(ready, &input, true));
                self.keyword_at.insert(ready, self.clock);
                self.last_keyword = self.clock;
                self.pending = None;
            }
        }
        if self.doing.is_none() {
            self.wait -= dt;
            if self.wait <= 0.0 {
                if let Some(id) = self.pick_idle(&input) {
                    self.doing = Some(self.start(id, &input, false));
                } else {
                    self.wait = 1.0;
                }
            }
        }
        self.doing
    }
}
