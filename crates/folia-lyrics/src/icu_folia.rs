//! icu-folia: upstream `src/utils/lyrics/icuFolia/` ported — jieba Chinese
//! segmentation (DAG max-probability route + HMM Viterbi), BudouX Japanese
//! bunsetsu parsing, and the pipeline that re-cuts only the CJ runs of an
//! ICU-style word split. Data files under `data/` were extracted with
//! folia-major's own dev/icuFolia pipeline (same sorted-string + LEB128
//! varint encoding, same float64 HMM logs, same OpenCC t2s pairs), so the
//! arithmetic comes out bit-for-bit as upstream's.

use std::collections::{HashMap, HashSet};
use std::sync::LazyLock;

const MIN_FLOAT: f64 = -3.14e100;
/// icu-folia caps HMM words at two characters (upstream MAX_HMM_WORD_LENGTH).
const MAX_HMM_WORD_LENGTH: usize = 2;

// ---------------------------------------------------------------------------
// data
// ---------------------------------------------------------------------------

struct DictData {
    words: String,
    freqs: Vec<u32>,
    total: f64,
}

struct HmmData {
    start: [f64; 4],
    trans: [[f64; 4]; 4],
    emit: [HashMap<char, f64>; 4],
    t2s: HashMap<char, char>,
}

fn decode_varints(bytes: &[u8], count: usize) -> Vec<u32> {
    let mut values = Vec::with_capacity(count);
    let mut cursor = 0;
    for _ in 0..count {
        let mut value = 0u32;
        let mut scale = 1u32;
        loop {
            let byte = bytes[cursor];
            cursor += 1;
            value += u32::from(byte & 0x7f) * scale;
            if byte < 0x80 {
                break;
            }
            scale *= 0x80;
        }
        values.push(value);
    }
    values
}

fn base64_decode(input: &str) -> Vec<u8> {
    const ALPHABET: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut table = [0xffu8; 256];
    for (index, byte) in ALPHABET.iter().enumerate() {
        table[*byte as usize] = index as u8;
    }
    let mut out = Vec::with_capacity(input.len() * 3 / 4);
    let mut acc = 0u32;
    let mut bits = 0;
    for byte in input.bytes() {
        if byte == b'=' {
            break;
        }
        let value = table[byte as usize];
        if value == 0xff {
            continue;
        }
        acc = (acc << 6) | u32::from(value);
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push((acc >> bits) as u8);
        }
    }
    out
}

static DICT: LazyLock<DictData> = LazyLock::new(|| {
    let json: serde_json::Value =
        serde_json::from_str(include_str!("../data/jieba-dict.json")).expect("jieba dict json");
    let words = json["words"].as_str().unwrap().to_owned();
    let count = if words.is_empty() { 0 } else { words.bytes().filter(|b| *b == b'\n').count() + 1 };
    let freqs = decode_varints(&base64_decode(json["freqs"].as_str().unwrap()), count);
    DictData { words, freqs, total: json["total"].as_f64().unwrap() }
});

// State index order B/E/M/S, matching upstream STATES.
const B: usize = 0;
const E: usize = 1;
const M: usize = 2;
const S: usize = 3;
const PREV_STATES: [[usize; 2]; 4] = [[E, S], [B, M], [M, B], [S, E]];

static HMM: LazyLock<HmmData> = LazyLock::new(|| {
    let json: serde_json::Value = serde_json::from_str(include_str!("../data/jieba-hmm.json")).expect("jieba hmm json");
    let state_index = |name: &str| match name {
        "B" => B,
        "E" => E,
        "M" => M,
        _ => S,
    };
    let mut start = [0.0; 4];
    for (state, value) in json["start"].as_object().unwrap() {
        start[state_index(state)] = value.as_f64().unwrap();
    }
    let mut trans = [[MIN_FLOAT; 4]; 4];
    for (from, row) in json["trans"].as_object().unwrap() {
        for (to, value) in row.as_object().unwrap() {
            trans[state_index(from)][state_index(to)] = value.as_f64().unwrap();
        }
    }
    let mut emit: [HashMap<char, f64>; 4] = [HashMap::new(), HashMap::new(), HashMap::new(), HashMap::new()];
    for (state, pair) in json["emit"].as_object().unwrap() {
        let chars: Vec<char> = pair[0].as_str().unwrap().chars().collect();
        let bytes = base64_decode(pair[1].as_str().unwrap());
        let table = &mut emit[state_index(state)];
        for (index, char) in chars.iter().enumerate() {
            let offset = index * 8;
            let log = f64::from_le_bytes(bytes[offset..offset + 8].try_into().unwrap());
            table.insert(*char, log);
        }
    }
    let mut t2s = HashMap::new();
    let pairs: Vec<char> = json["t2s"].as_str().unwrap().chars().collect();
    for pair in pairs.chunks_exact(2) {
        t2s.insert(pair[0], pair[1]);
    }
    HmmData { start, trans, emit, t2s }
});

// ---------------------------------------------------------------------------
// jieba
// ---------------------------------------------------------------------------

/// Sorted-dictionary binary search over the joined word string. Positions
/// are byte offsets into the text; dictionary order is codepoint order,
/// which for BMP characters equals upstream's UTF-16 code-unit order.
pub struct Jieba {
    starts: Vec<usize>,
    added: HashMap<String, f64>,
    added_prefixes: HashSet<String>,
    added_first: HashSet<char>,
    total: f64,
    log_total: f64,
}

impl Jieba {
    pub fn load() -> Self {
        let mut starts = vec![0usize];
        for (index, byte) in DICT.words.bytes().enumerate() {
            if byte == b'\n' {
                starts.push(index + 1);
            }
        }
        let total = DICT.total;
        Jieba {
            starts,
            added: HashMap::new(),
            added_prefixes: HashSet::new(),
            added_first: HashSet::new(),
            total,
            log_total: total.ln(),
        }
    }

    fn word_at(&self, index: usize) -> &str {
        let start = self.starts[index];
        let end = if index + 1 < self.starts.len() { self.starts[index + 1] - 1 } else { DICT.words.len() };
        &DICT.words[start..end]
    }

    fn count(&self) -> usize {
        self.starts.len()
    }

    fn lower_bound(&self, key: &str) -> usize {
        let mut low = 0;
        let mut high = self.count();
        while low < high {
            let mid = (low + high) / 2;
            if self.word_at(mid) < key {
                low = mid + 1;
            } else {
                high = mid;
            }
        }
        low
    }

    /// Frequency of `key` as a whole word, or 0.
    fn freq_of(&self, key: &str) -> f64 {
        if key.chars().next().is_some_and(|c| self.added_first.contains(&c)) {
            if let Some(extra) = self.added.get(key) {
                return *extra;
            }
        }
        let index = self.lower_bound(key);
        if index < self.count() && self.word_at(index) == key { self.freqs_at(index) as f64 } else { 0.0 }
    }

    fn freqs_at(&self, index: usize) -> u32 {
        DICT.freqs[index]
    }

    /// Whether some dictionary word starts with `key`.
    fn is_prefix(&self, key: &str) -> bool {
        if key.chars().next().is_some_and(|c| self.added_first.contains(&c)) && self.added_prefixes.contains(key) {
            return true;
        }
        let index = self.lower_bound(key);
        index < self.count() && self.word_at(index).starts_with(key)
    }

    fn viterbi(chars: &[char]) -> Vec<usize> {
        let n = chars.len();
        let mut probs = vec![0.0f64; n * 4];
        let mut back = vec![0u8; n * 4];
        for state in 0..4 {
            probs[state] = HMM.start[state] + HMM.emit[state].get(&chars[0]).copied().unwrap_or(MIN_FLOAT);
        }
        for t in 1..n {
            for state in 0..4 {
                let emit_prob = HMM.emit[state].get(&chars[t]).copied().unwrap_or(MIN_FLOAT);
                let mut best = f64::NEG_INFINITY;
                let mut best_prev = usize::MAX;
                for &prev in &PREV_STATES[state] {
                    let prob = probs[(t - 1) * 4 + prev] + HMM.trans[prev][state] + emit_prob;
                    // Upstream: on a tie the later state letter wins (B<E<M<S index order).
                    if prob > best || (prob == best && (best_prev == usize::MAX || prev > best_prev)) {
                        best = prob;
                        best_prev = prev;
                    }
                }
                probs[t * 4 + state] = best;
                back[t * 4 + state] = best_prev as u8;
            }
        }
        let last_e = probs[(n - 1) * 4 + E];
        let last_s = probs[(n - 1) * 4 + S];
        let mut state = if last_s >= last_e { S } else { E };
        let mut labels = vec![0usize; n];
        for t in (0..n).rev() {
            labels[t] = state;
            state = back[t * 4 + state] as usize;
        }
        labels
    }

    fn is_hmm_han(c: char) -> bool {
        ('\u{4e00}'..='\u{9fa5}').contains(&c)
    }

    /// finalseg.cut over a leftover run: Viterbi on the Han parts, the rest
    /// passed through as upstream's RE_SKIP_HMM pieces.
    fn cut_hmm(text: &str, out: &mut Vec<String>) {
        let chars: Vec<char> = text.chars().collect();
        let mut index = 0;
        while index < chars.len() {
            if Self::is_hmm_han(chars[index]) {
                let start = index;
                while index < chars.len() && Self::is_hmm_han(chars[index]) {
                    index += 1;
                }
                let run = &chars[start..index];
                let labels = Self::viterbi(run);
                let mut words: Vec<String> = Vec::new();
                let mut begin = 0;
                let mut next = 0;
                for (position, &label) in labels.iter().enumerate() {
                    if label == B {
                        begin = position;
                    } else if label == E {
                        words.push(run[begin..=position].iter().collect());
                        next = position + 1;
                    } else if label == S {
                        words.push(run[position].to_string());
                        next = position + 1;
                    }
                }
                if next < run.len() {
                    words.push(run[next..].iter().collect());
                }
                for word in words {
                    if word.chars().count() > MAX_HMM_WORD_LENGTH {
                        out.extend(word.chars().map(|c| c.to_string()));
                    } else {
                        out.push(word);
                    }
                }
            } else {
                // Non-Han inside leftovers: upstream's RE_SKIP_HMM keeps
                // alnum runs (with an optional .digits% tail) as pieces and
                // passes everything else through WHOLE, unsplit.
                let c = chars[index];
                if c.is_ascii_alphanumeric() {
                    let start = index;
                    while index < chars.len() && chars[index].is_ascii_alphanumeric() {
                        index += 1;
                    }
                    if index < chars.len() && chars[index] == '.' {
                        let mut digit_end = index + 1;
                        while digit_end < chars.len() && chars[digit_end].is_ascii_digit() {
                            digit_end += 1;
                        }
                        if digit_end > index + 1 {
                            index = digit_end;
                        }
                    }
                    if index < chars.len() && chars[index] == '%' {
                        index += 1;
                    }
                    out.push(chars[start..index].iter().collect());
                } else {
                    let start = index;
                    while index < chars.len()
                        && !Self::is_hmm_han(chars[index])
                        && !chars[index].is_ascii_alphanumeric()
                    {
                        index += 1;
                    }
                    out.push(chars[start..index].iter().collect());
                }
            }
        }
    }

    /// The word graph maximum-probability route, positions in chars.
    fn route(&self, chars: &[char]) -> Vec<usize> {
        let n = chars.len();
        let text: String = chars.iter().collect();
        let mut best = vec![f64::NEG_INFINITY; n + 1];
        best[n] = 0.0;
        let mut next_index = vec![n; n + 1];
        for index in (0..n).rev() {
            let mut best_prob = f64::NEG_INFINITY;
            let mut best_end = index;
            let mut end = index;
            let mut found = false;
            while end < n {
                let key: String = text.chars().skip(index).take(end + 1 - index).collect();
                if !self.is_prefix(&key) {
                    break;
                }
                let freq = self.freq_of(&key);
                if freq > 0.0 {
                    found = true;
                    let prob = freq.ln() - self.log_total + best[end + 1];
                    if prob >= best_prob {
                        best_prob = prob;
                        best_end = end;
                    }
                }
                end += 1;
            }
            if !found {
                best_prob = -self.log_total + best[index + 1];
                best_end = index;
            }
            best[index] = best_prob;
            next_index[index] = best_end + 1;
        }
        next_index
    }

    fn cut_block(&self, text: &str, hmm: bool, out: &mut Vec<String>) {
        let chars: Vec<char> = text.chars().collect();
        let n = chars.len();
        let next_index = self.route(&chars);
        let mut buffer: Vec<String> = Vec::new();
        let flush = |buffer: &mut Vec<String>, out: &mut Vec<String>| {
            if buffer.len() == 1 {
                out.push(buffer[0].clone());
            } else if buffer.len() > 1 {
                let run: String = buffer.concat();
                if self.freq_of(&run) == 0.0 {
                    Self::cut_hmm(&run, out);
                } else {
                    out.extend(buffer.iter().cloned());
                }
            }
            buffer.clear();
        };
        let mut latin = String::new();
        let mut index = 0;
        while index < n {
            let end = next_index[index];
            let word: String = chars[index..end].iter().collect();
            if !hmm {
                // __cut_DAG_NO_HMM: single ASCII letters and digits run together.
                if end - index == 1 && word.chars().next().is_some_and(|c| c.is_ascii_alphanumeric()) {
                    latin.push_str(&word);
                    index = end;
                    continue;
                }
                if !latin.is_empty() {
                    out.push(std::mem::take(&mut latin));
                }
                out.push(word);
                index = end;
                continue;
            }
            if end - index == 1 {
                buffer.push(word);
            } else {
                flush(&mut buffer, out);
                out.push(word);
            }
            index = end;
        }
        if hmm {
            flush(&mut buffer, out);
        } else if !latin.is_empty() {
            out.push(latin);
        }
    }

    fn is_han_default(c: char) -> bool {
        matches!(c,
            '\u{3400}'..='\u{4dbf}' | '\u{4e00}'..='\u{9fff}' | '\u{f900}'..='\u{faff}'
            | '\u{20000}'..='\u{2a6df}' | '\u{2a700}'..='\u{2b73f}' | '\u{2b740}'..='\u{2b81f}'
            | '\u{2b820}'..='\u{2ceaf}' | '\u{2ceb0}'..='\u{2ebef}' | '\u{2f800}'..='\u{2fa1f}')
    }

    /// jieba's cut: Han+alnum blocks through the DAG, everything else split.
    pub fn cut(&self, text: &str, hmm: bool) -> Vec<String> {
        let mut out = Vec::new();
        let chars: Vec<char> = text.chars().collect();
        let is_block_char = |c: char| {
            Self::is_han_default(c) || c.is_ascii_alphanumeric() || matches!(c, '+' | '#' | '&' | '.' | '_' | '%' | '-')
        };
        let mut index = 0;
        while index < chars.len() {
            if is_block_char(chars[index]) {
                let start = index;
                while index < chars.len() && is_block_char(chars[index]) {
                    index += 1;
                }
                let block: String = chars[start..index].iter().collect();
                self.cut_block(&block, hmm, &mut out);
            } else {
                let c = chars[index];
                if c == '\r' || c == '\n' || c.is_whitespace() {
                    // Whitespace runs stay together as upstream's RE_SKIP pieces.
                    let start = index;
                    while index < chars.len()
                        && !is_block_char(chars[index])
                        && (chars[index] == '\r' || chars[index] == '\n' || chars[index].is_whitespace())
                    {
                        index += 1;
                    }
                    out.push(chars[start..index].iter().collect());
                } else {
                    out.push(c.to_string());
                    index += 1;
                }
            }
        }
        out
    }
}

fn simplify(text: &str) -> String {
    text.chars().map(|c| HMM.t2s.get(&c).copied().unwrap_or(c)).collect()
}

// ---------------------------------------------------------------------------
// lexicon (upstream lexicon.ts verbatim)
// ---------------------------------------------------------------------------

static CHINESE_TRAILING_PARTICLES: LazyLock<HashSet<&'static str>> = LazyLock::new(|| {
    [
        "的", "地", "得", "了", "着", "著", "过", "過", "们", "們", "吗", "嗎", "呢", "吧", "啊", "呀", "啦", "嘛",
        "哦", "喔", "么", "麼", "哇", "呐", "咯", "嘅", "咗", "喇", "囉", "咩", "㗎", "噃", "喎", "啫", "吖", "嘞",
    ]
    .into_iter()
    .collect()
});

static CHINESE_NON_HOSTS: LazyLock<HashSet<&'static str>> = LazyLock::new(|| {
    [
        "和", "与", "與", "跟", "同", "及", "或", "而", "在", "从", "從", "向", "对", "對", "把", "被", "给", "給",
        "让", "讓", "为", "為", "也", "都", "就", "又", "再", "还", "還", "才", "很", "太", "最", "更", "不", "没",
        "沒", "别", "別", "未", "是", "係", "唔", "冇", "啲",
    ]
    .into_iter()
    .collect()
});

/// Cantonese additions and demotions from upstream jiebaLexicon.ts.
const CHINESE_EXTRA_WORDS: &[&str] = &[
    "我哋", "你哋", "佢哋", "佢", "冇", "冇人", "唔好", "唔使", "唔系", "唔该", "唔知", "唔会", "唔识", "系咪", "喺度",
    "返嚟", "过嚟", "嚟", "点解", "乜嘢", "咩嘢", "咁样", "钟意", "而家", "依家", "听日", "琴日", "边度", "边个",
    "几时", "嗰度", "嗰个", "呢度", "呢个", "嘢", "心事", "揾", "睇", "攰",
];
const CHINESE_DEMOTED_WORDS: &[&str] = &["的话"];

// ---------------------------------------------------------------------------
// budoux
// ---------------------------------------------------------------------------

struct BudouxModel {
    groups: HashMap<String, HashMap<String, f64>>,
    base_score: f64,
}

static BUDOUX: LazyLock<BudouxModel> = LazyLock::new(|| {
    let json: serde_json::Value = serde_json::from_str(include_str!("../data/budoux-ja.json")).expect("budoux json");
    let mut groups = HashMap::new();
    let mut sum = 0.0;
    for (group, table) in json.as_object().unwrap() {
        let mut entries = HashMap::new();
        for (key, value) in table.as_object().unwrap() {
            let score = value.as_f64().unwrap();
            sum += score;
            entries.insert(key.clone(), score);
        }
        groups.insert(group.clone(), entries);
    }
    BudouxModel { groups, base_score: -0.5 * sum }
});

/// BudouX Japanese parsing: feature scoring exactly as upstream's
/// `budoux` package (substring positions in chars — Japanese lyrics text
/// is BMP, where chars coincide with upstream's UTF-16 units).
pub fn budoux_parse(sentence: &str) -> Vec<String> {
    if sentence.is_empty() {
        return Vec::new();
    }
    let chars: Vec<char> = sentence.chars().collect();
    let n = chars.len();
    let at = |from: isize, to: isize| -> String {
        if from < 0 || to > n as isize || from >= to {
            return String::new();
        }
        chars[from as usize..to as usize].iter().collect()
    };
    let get = |group: &str, key: &str| -> f64 {
        BUDOUX.groups.get(group).and_then(|table| table.get(key)).copied().unwrap_or(0.0)
    };
    let mut boundaries = Vec::new();
    for i in 1..n {
        let i = i as isize;
        let mut score = BUDOUX.base_score;
        score += get("UW1", &at(i - 3, i - 2));
        score += get("UW2", &at(i - 2, i - 1));
        score += get("UW3", &at(i - 1, i));
        score += get("UW4", &at(i, i + 1));
        score += get("UW5", &at(i + 1, i + 2));
        score += get("UW6", &at(i + 2, i + 3));
        score += get("BW1", &at(i - 2, i));
        score += get("BW2", &at(i - 1, i + 1));
        score += get("BW3", &at(i, i + 2));
        score += get("TW1", &at(i - 3, i));
        score += get("TW2", &at(i - 2, i + 1));
        score += get("TW3", &at(i - 1, i + 2));
        score += get("TW4", &at(i, i + 3));
        if score > 0.0 {
            boundaries.push(i as usize);
        }
    }
    let mut result = Vec::new();
    let mut start = 0;
    for boundary in boundaries {
        result.push(chars[start..boundary].iter().collect());
        start = boundary;
    }
    result.push(chars[start..].iter().collect());
    result
}

// ---------------------------------------------------------------------------
// segmenter pipeline
// ---------------------------------------------------------------------------

fn is_cj_char(c: char) -> bool {
    // Han + Hiragana + Katakana + ー々〆〇
    matches!(c,
        '\u{4e00}'..='\u{9fff}' | '\u{3400}'..='\u{4dbf}' | '\u{3040}'..='\u{309f}' | '\u{30a0}'..='\u{30ff}' | '\u{ff66}'..='\u{ff9d}'
        | 'ー' | '々' | '〆' | '〇' | '\u{f900}'..='\u{faff}' | '\u{20000}'..='\u{2a6df}')
}

fn is_cj_piece(piece: &str) -> bool {
    !piece.is_empty() && piece.chars().all(is_cj_char)
}

fn has_kana(piece: &str) -> bool {
    piece.chars().any(|c| matches!(c, '\u{3040}'..='\u{309f}' | '\u{30a0}'..='\u{30ff}' | 'ー'))
}

fn is_hangul(c: char) -> bool {
    matches!(c, '\u{ac00}'..='\u{d7af}' | '\u{1100}'..='\u{11ff}' | '\u{3130}'..='\u{318f}')
}

fn is_alphabetic_word(piece: &str) -> bool {
    !piece.is_empty()
        && piece.chars().all(|c| c.is_alphabetic() || c.is_numeric())
        && !piece.chars().any(|c| is_cj_char(c) || is_hangul(c))
}

fn attach_trailing_particles(words: &[String]) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for word in words {
        let host = out.last();
        if host.is_some()
            && CHINESE_TRAILING_PARTICLES.contains(word.as_str())
            && !CHINESE_NON_HOSTS.contains(out.last().unwrap().as_str())
        {
            let merged = format!("{}{}", out.pop().unwrap(), word);
            out.push(merged);
        } else {
            out.push(word.clone());
        }
    }
    out
}

fn join_hyphenated(pieces: &[String]) -> Vec<String> {
    let is_hyphen = |piece: &str| matches!(piece, "-" | "\u{2010}" | "\u{2011}");
    let mut out: Vec<String> = Vec::new();
    let mut index = 0;
    while index < pieces.len() {
        let piece = &pieces[index];
        let next = pieces.get(index + 1);
        if is_hyphen(piece) && !out.is_empty() && next.is_some() {
            let previous = out.last().unwrap();
            let last_part = previous.split(['-', '\u{2010}', '\u{2011}']).last().unwrap_or("");
            if is_alphabetic_word(last_part) && is_alphabetic_word(next.unwrap()) {
                let merged = format!("{}{}{}", out.pop().unwrap(), piece, next.unwrap());
                out.push(merged);
                index += 2;
                continue;
            }
        }
        out.push(piece.clone());
        index += 1;
    }
    out
}

fn rebuilds(pieces: &[String], text: &str) -> bool {
    !pieces.is_empty() && pieces.concat() == text
}

static JIEBA: LazyLock<Jieba> = LazyLock::new(|| {
    let mut jieba = Jieba::load();
    // Upstream engines.ts: Cantonese extras at suggested weight, demoted at 1.
    for word in CHINESE_EXTRA_WORDS {
        jieba.add_word_auto(word);
    }
    for word in CHINESE_DEMOTED_WORDS {
        jieba.add_word(word, 1.0);
    }
    jieba
});

impl Jieba {
    fn add_word(&mut self, word: &str, freq: f64) {
        self.total += freq - self.freq_of(word);
        self.log_total = self.total.ln();
        self.added.insert(word.to_owned(), freq);
        if let Some(first) = word.chars().next() {
            self.added_first.insert(first);
        }
        let chars: Vec<char> = word.chars().collect();
        for length in 1..=chars.len() {
            self.added_prefixes.insert(chars[..length].iter().collect());
        }
    }

    fn add_word_auto(&mut self, word: &str) {
        // jieba's suggest_freq: high enough that the word survives as one piece.
        let pieces = self.cut(word, false);
        let log_freq: f64 = pieces.iter().map(|piece| self.freq_of(piece).max(1.0).ln() - self.log_total).sum();
        let weight = ((log_freq + self.log_total).exp().floor() + 1.0).max(self.freq_of(word).max(1.0));
        self.add_word(word, weight);
    }
}

fn cut_chinese_with_hmm(text: &str, hmm: bool) -> Vec<String> {
    let simplified = simplify(text);
    let words = JIEBA.cut(&simplified, hmm);
    // The simplifier is one-for-one per character, so each simplified word's
    // length is its length in the original text: slice the original.
    let original_chars: Vec<char> = text.chars().collect();
    let mut cursor = 0;
    words
        .into_iter()
        .map(|word| {
            let len = word.chars().count();
            let piece: String = original_chars[cursor..(cursor + len).min(original_chars.len())].iter().collect();
            cursor += len;
            piece
        })
        .collect()
}

pub(crate) fn cut_chinese(text: &str) -> Vec<String> {
    cut_chinese_with_hmm(text, true)
}

pub(crate) fn cut_chinese_without_hmm(text: &str) -> Vec<String> {
    cut_chinese_with_hmm(text, false)
}

/// ICU-style word pieces. Uses unicode segmentation (UAX#29) as the closest
/// available analogue of Intl.Segmenter word granularity; CJ runs are
/// re-cut by the engines regardless, so differences only touch non-CJ text.
pub(crate) fn icu_word_pieces(text: &str) -> Vec<String> {
    unicode_segmentation::UnicodeSegmentation::split_word_bounds(text).map(str::to_owned).collect()
}

/// Upstream segmentWithIcuFolia: ICU pieces, maximal CJ runs re-cut by
/// BudouX (kana present) or jieba (Han only), hyphenated latin words joined.
pub fn segment_with_icu_folia(text: &str) -> Vec<String> {
    if text.is_empty() {
        return Vec::new();
    }
    LazyLock::force(&JIEBA);
    let pieces = icu_word_pieces(text);
    let mut out: Vec<String> = Vec::new();
    let mut index = 0;
    while index < pieces.len() {
        if !is_cj_piece(&pieces[index]) {
            out.push(pieces[index].clone());
            index += 1;
            continue;
        }
        let mut run_pieces = Vec::new();
        while index < pieces.len() && is_cj_piece(&pieces[index]) {
            run_pieces.push(pieces[index].clone());
            index += 1;
        }
        let run: String = run_pieces.concat();
        if has_kana(&run) {
            let bunsetsu = budoux_parse(&run);
            if rebuilds(&bunsetsu, &run) {
                out.extend(bunsetsu);
            } else {
                out.extend(run_pieces);
            }
        } else {
            let words = cut_chinese(&run);
            if rebuilds(&words, &run) {
                out.extend(attach_trailing_particles(&words));
            } else {
                out.extend(run_pieces);
            }
        }
    }
    join_hyphenated(&out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn base64_roundtrip() {
        assert_eq!(base64_decode("aGVsbG8="), b"hello");
    }

    #[test]
    fn budoux_parses_japanese() {
        let pieces = budoux_parse("君の夢に");
        assert_eq!(pieces.concat(), "君の夢に");
        assert!(pieces.len() > 1);
    }
}

/// Upstream applyAutoWordSegmentation: bake icu-folia's split onto every
/// line as `auto_word_segments`, skipping lines already carrying the same
/// split. Last in the setter chain upstream, after records and chorus.
pub fn apply_auto_word_segmentation(lyrics: &folia_core::Lyrics) -> folia_core::Lyrics {
    let mut result = lyrics.clone();
    for line in result.lines.iter_mut() {
        if line.text.is_empty() {
            continue;
        }
        let boundaries = segment_with_icu_folia(&line.text);
        let same = line.auto_word_segments.as_ref().is_some_and(|existing| {
            existing.len() == boundaries.len() && existing.iter().zip(&boundaries).all(|(a, b)| a == b)
        });
        if !same {
            line.auto_word_segments = Some(boundaries);
        }
    }
    result
}
