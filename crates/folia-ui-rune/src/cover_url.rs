//! The canonical cover-URL logic: upstream `utils/coverUrl.ts` plus the registered
//! covers@1 rules of the builtin sources (QQ, KuGou, Kuwo) — consolidated here as the
//! single implementation for the workspace (previously split three ways: folia-core's
//! `cover_url.rs` without the platform rules, morph.rs's sizing copy, wall.rs's
//! netease-only identity). folia-core keeps no cover logic of its own: nothing below
//! the ui layer rewrites picture URLs.

pub const COVER_SIZE_STEPS: [u32; 3] = [256, 512, 1024];
pub const COVER_MAX_SIZE: u32 = 1200;

const LOCAL_COVER_THUMBNAIL_SIZES: [u32; 2] = [512, 1024];

pub fn resolve_local_cover_thumbnail_size(size: u32) -> u32 {
    let normalized = size.max(1);
    LOCAL_COVER_THUMBNAIL_SIZES
        .iter()
        .copied()
        .find(|candidate| *candidate >= normalized)
        .unwrap_or(LOCAL_COVER_THUMBNAIL_SIZES[LOCAL_COVER_THUMBNAIL_SIZES.len() - 1])
}

/// `resolveCoverSizeStep` — smallest step that still covers `size` device
/// pixels; past the top step the answer is infinite (ask for COVER_MAX_SIZE).
pub fn resolve_cover_size_step(size: f64) -> f64 {
    COVER_SIZE_STEPS
        .iter()
        .copied()
        .find(|step| (*step as f64) >= size)
        .map(|step| step as f64)
        .unwrap_or(f64::INFINITY)
}

/// `getCoverIdentity` — what names the artwork apart from how it is fetched:
/// the protocol, the query string and fragment, and the size Apple writes into
/// the path (or Google into its ending). Fixture-verified against upstream: the
/// host's built-in rules collapse nothing else (the platform rules upstream
/// mentions — Netease's pN hosts, QQ/KuGou/Kuwo sizes — are registered per
/// source at runtime and have no fixture truth in the host context).
pub fn cover_identity(url: &str) -> String {
    let trimmed = url.trim();
    if trimmed.is_empty() {
        return String::new();
    }
    if let Ok(parsed) = url::Url::parse(trimmed) {
        let protocol = format!("{}:", parsed.scheme());
        if matches!(protocol.as_str(), "blob:" | "data:" | "file:" | "filesystem:") {
            return trimmed.to_string();
        }
        let host = parsed.host_str().unwrap_or("").to_ascii_lowercase();
        let path = parsed.path().to_string();
        if ends_with_host(&host, "mzstatic.com") {
            // `/(\d+)x(\d+)([a-z]{2})?\.(jpe?g|png|webp)$` — square only; the size
            // segment becomes a star.
            if let Some((stem, ext)) = path.rsplit_once('.') {
                if ["jpg", "jpeg", "png", "webp"].contains(&ext.to_ascii_lowercase().as_str()) {
                    if let Some((head, tail)) = stem.rsplit_once('/') {
                        let (digits, _box) = split_trailing_alpha(tail);
                        if let Some((w, h)) = digits.split_once('x') {
                            if !w.is_empty() && w == h && w.bytes().all(|b| b.is_ascii_digit()) {
                                return format!("apple:{head}/*");
                            }
                        }
                    }
                }
            }
        }
        if ends_with_host(&host, "googleusercontent.com") || ends_with_host(&host, "ggpht.com") {
            // the `=wN-hN…` ending is the size, not the picture.
            if let Some(eq) = path.rfind('=') {
                let tail = &path[eq..];
                if tail.strip_prefix("=w").is_some_and(|rest| rest.bytes().next().is_some_and(|b| b.is_ascii_digit())) {
                    return format!("google:{}", &path[..eq]);
                }
            }
        }
    }
    trimmed.split(['?', '#']).next().unwrap_or(trimmed).to_string()
}

/// The google-picture-host size ending (`=w226-h226-l90-rj`, `=s576`) is
/// stripped only when it closes the whole URL — upstream `/=[swh]\d[^=/]*$/`.
fn strip_size_ending(url: &str) -> &str {
    let Some((head, tail)) = url.rsplit_once('=') else { return url };
    let bytes = tail.as_bytes();
    if bytes.len() > 1
        && matches!(bytes[0], b's' | b'w' | b'h')
        && bytes[1].is_ascii_digit()
        && !tail.contains('/')
    {
        head
    } else {
        url
    }
}

fn host_of(url: &str) -> Option<(&str, &str)> {
    let rest = url.strip_prefix("https://").or_else(|| url.strip_prefix("http://"))?;
    let (host, path) = rest.split_once('/')?;
    Some((host, path))
}

fn ends_with_host(host: &str, suffix: &str) -> bool {
    host == suffix || host.ends_with(&format!(".{suffix}"))
}

/// `getSizedCoverUrl(url, size)` — how one picture host is asked for a size,
/// verbatim from upstream `coverUrl.ts` plus the registered covers@1 rules of
/// the builtin sources (QQ, KuGou, Kuwo). Only the rewrites the sizing pass
/// performs are ported; URLs no rule claims come back unchanged.
pub fn sized_cover_url(input: &str, size: u32) -> String {
    let trimmed = input.trim();
    if trimmed.is_empty() {
        return String::new();
    }
    let size = size.max(1);
    // Relative local-cover paths (`/__folia_cover/…`) are sized by query, as
    // upstream does against the `https://folia.local` base.
    if trimmed.starts_with("/__folia_cover/") {
        let thumb = if size <= 512 { 512 } else { 1024 };
        let (path, _) = trimmed.split_once('#').unwrap_or((trimmed, ""));
        let (base, query) = path.split_once('?').unwrap_or((path, ""));
        let kept: Vec<&str> = query.split('&').filter(|pair| !pair.is_empty() && !pair.starts_with("size=")).collect();
        let mut params = kept.join("&");
        if !params.is_empty() {
            params.push('&');
        }
        params.push_str(&format!("size={thumb}"));
        return format!("{base}?{params}");
    }
    let Ok(mut parsed) = url::Url::parse(trimmed) else { return trimmed.to_string() };
    if matches!(parsed.scheme(), "blob" | "data" | "file" | "filesystem") {
        return trimmed.to_owned();
    }
    if parsed.scheme() == "folia-cover" {
        let thumb = if size <= 512 { 512 } else { 1024 };
        parsed.query_pairs_mut().clear().append_pair("size", &thumb.to_string());
        return parsed.to_string();
    }
    let host = parsed.host_str().unwrap_or("").to_ascii_lowercase();
    let path = parsed.path().to_string();

    // Apple: `…/512x512bb.jpg` — square boxes only.
    if ends_with_host(&host, "mzstatic.com")
        && let Some(rewritten) = rewrite_apple_cover_path(&path, size)
    {
        parsed.set_path(&rewritten);
        return parsed.to_string();
    }
    // Google's picture hosts take the size as an ending: `=w226-h226-l90-rj`.
    if (ends_with_host(&host, "googleusercontent.com") || ends_with_host(&host, "ggpht.com"))
        && let Some(rewritten) = rewrite_google_cover_path(&path, size)
    {
        parsed.set_path(&rewritten);
        return parsed.to_string();
    }
    // QQ album/singer covers: `T00[12]R<w>x<h>M000` in the path.
    if (host == "y.gtimg.cn" || host == "y.qq.com")
        && qq_cover_pattern_matches(&path)
    {
        let bucket = if size <= 300 { 300 } else if size <= 800 { 800 } else { 1200 };
        parsed.set_path(&rewrite_qq_cover_path(&path, Some(bucket)));
        return parsed.to_string();
    }
    // QQ playlist covers end in their size, in 150/300/600 buckets.
    if host == "qpic.y.qq.com" && let Some(rewritten) = rewrite_qq_playlist_path(&path, size) {
        parsed.set_path(&rewritten);
        return parsed.to_string();
    }
    // KuGou: `/stdmusic/<size>/` and `/soft/collection/<size>/`.
    if (ends_with_host(&host, "kugou.com") || ends_with_host(&host, "kgimg.com"))
        && let Some(rewritten) = rewrite_sized_segment(&path, size, &["/stdmusic/", "/soft/collection/"])
    {
        parsed.set_path(&rewritten);
        return parsed.to_string();
    }
    // Kuwo (Bodian): `/star/albumcover/<size>/` and `/star/starheads/<size>/`.
    if is_kuwo_cover_host(&host)
        && let Some(rewritten) = rewrite_kuwo_cover_path(&path, size)
    {
        parsed.set_path(&rewritten);
        return parsed.to_string();
    }
    // Navidrome's getCoverArt takes the size as a query parameter. The raw
    // query is rewritten pair by pair so unrelated parameters keep their
    // exact encoding, as upstream's `searchParams.set` does.
    if path.contains("getCoverArt") {
        let mut replaced = false;
        let pairs: Vec<String> = parsed
            .query()
            .unwrap_or("")
            .split('&')
            .filter(|pair| !pair.is_empty())
            .map(|pair| {
                if pair.starts_with("size=") && !replaced {
                    replaced = true;
                    format!("size={size}")
                } else {
                    pair.to_string()
                }
            })
            .collect();
        let mut out = pairs.join("&");
        if !replaced {
            if !out.is_empty() {
                out.push('&');
            }
            out.push_str(&format!("size={size}"));
        }
        parsed.set_query(Some(&out));
        return parsed.to_string();
    }
    trimmed.to_owned()
}

fn rewrite_apple_cover_path(path: &str, size: u32) -> Option<String> {
    // `/(\d+)x(\d+)([a-z]{2})?\.(jpe?g|png|webp)$` — square only.
    let (stem, ext) = path.rsplit_once('.')?;
    if !["jpg", "jpeg", "png", "webp"].contains(&ext.to_ascii_lowercase().as_str()) {
        return None;
    }
    let (head, tail) = stem.rsplit_once('/')?;
    let (digits, box_suffix) = split_trailing_alpha(tail);
    let (w, h) = digits.split_once('x')?;
    if w.is_empty() || h.is_empty() || !w.bytes().all(|b| b.is_ascii_digit()) || !h.bytes().all(|b| b.is_ascii_digit()) || w != h {
        return None;
    }
    Some(format!("{head}/{size}x{size}{box_suffix}.{ext}"))
}

fn split_trailing_alpha(tail: &str) -> (&str, &str) {
    // Split `<digits>x<digits>` from the optional two-letter box suffix.
    for take in [2usize] {
        if tail.len() > take {
            let split = tail.len() - take;
            let suffix = &tail[split..];
            if suffix.bytes().all(|b| b.is_ascii_lowercase()) && tail[..split].bytes().last().is_some_and(|b| b.is_ascii_digit()) {
                return (&tail[..split], suffix);
            }
        }
    }
    (tail, "")
}

fn rewrite_google_cover_path(path: &str, size: u32) -> Option<String> {
    // `=w(\d+)-h(\d+)((?:-[^=/]*)?)$` — square only.
    let eq = path.rfind('=')?;
    let tail = &path[eq..];
    let rest = tail.strip_prefix("=w")?;
    let width_len = rest.bytes().take_while(|b| b.is_ascii_digit()).count();
    if width_len == 0 {
        return None;
    }
    let width = &rest[..width_len];
    let rest = &rest[width_len..];
    let rest = rest.strip_prefix("-h")?;
    let height_len = rest.bytes().take_while(|b| b.is_ascii_digit()).count();
    if height_len == 0 {
        return None;
    }
    let height = &rest[..height_len];
    let remainder = &rest[height_len..];
    if width != height || remainder.bytes().any(|b| b == b'=' || b == b'/') || (!remainder.is_empty() && !remainder.starts_with('-')) {
        return None;
    }
    Some(format!("{}=w{size}-h{size}{remainder}", &path[..eq]))
}

fn qq_cover_pattern_matches(path: &str) -> bool {
    find_qq_cover_span(path).is_some()
}

fn find_qq_cover_span(path: &str) -> Option<(usize, usize)> {
    // `(T00[12])(?:R(\d+)x\d+)?(M000)`
    let bytes = path.as_bytes();
    let mut at = 0;
    while at + 8 <= bytes.len() {
        if &path[at..at + 3] == "T00" && matches!(bytes[at + 3], b'1' | b'2') {
            let mut end = at + 4;
            if bytes.get(end) == Some(&b'R') {
                let digits_start = end + 1;
                let width_len = bytes[digits_start..].iter().take_while(|b| b.is_ascii_digit()).count();
                if width_len > 0
                    && bytes.get(digits_start + width_len) == Some(&b'x')
                    && bytes[digits_start + width_len + 1..].iter().take_while(|b| b.is_ascii_digit()).count() > 0
                {
                    let height_len = bytes[digits_start + width_len + 1..].iter().take_while(|b| b.is_ascii_digit()).count();
                    end = digits_start + width_len + 1 + height_len;
                }
            }
            if path[end..].starts_with("M000") {
                return Some((at, end + 4));
            }
        }
        at += 1;
    }
    None
}

fn rewrite_qq_cover_path(path: &str, size: Option<u32>) -> String {
    if let Some((start, end)) = find_qq_cover_span(path) {
        let head = &path[..start];
        let tail = &path[end..];
        let prefix = &path[start..start + 4];
        return match size {
            Some(size) => format!("{head}{prefix}R{size}x{size}M000{tail}"),
            None => format!("{head}{prefix}M000{tail}"),
        };
    }
    path.to_string()
}

fn rewrite_qq_playlist_path(path: &str, size: u32) -> Option<String> {
    // `^(/music_cover/[^/]+/)(\d+)$`
    let stem = path.strip_prefix("/music_cover/")?;
    let (middle, digits) = stem.rsplit_once('/')?;
    if middle.is_empty() || middle.contains('/') || digits.is_empty() || !digits.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let bucket = if size <= 150 { 150 } else if size <= 300 { 300 } else { 600 };
    Some(format!("/music_cover/{middle}/{bucket}"))
}

fn rewrite_sized_segment(path: &str, size: u32, prefixes: &[&str]) -> Option<String> {
    for prefix in prefixes {
        let mut search = 0;
        while let Some(at) = path[search..].find(prefix) {
            let start = search + at + prefix.len();
            let digits_len = path.as_bytes()[start..].iter().take_while(|b| b.is_ascii_digit()).count();
            if digits_len > 0 && path.as_bytes().get(start + digits_len) == Some(&b'/') {
                let mut out = String::with_capacity(path.len());
                out.push_str(&path[..start]);
                out.push_str(&size.to_string());
                out.push_str(&path[start + digits_len..]);
                return Some(out);
            }
            search = start;
        }
    }
    None
}

fn is_kuwo_cover_host(host: &str) -> bool {
    // `^img\d*(\.(sycdn|kwcdn))?\.kuwo\.cn$`
    let Some(head) = host.strip_suffix(".kuwo.cn") else { return false };
    let head = head.strip_prefix("img").unwrap_or(head);
    let (digits, variant) = match head.find('.') {
        Some(at) => (&head[..at], Some(&head[at + 1..])),
        None => (head, None),
    };
    digits.bytes().all(|b| b.is_ascii_digit())
        && match variant {
            None => true,
            Some("sycdn") | Some("kwcdn") => true,
            _ => false,
        }
}

fn rewrite_kuwo_cover_path(path: &str, size: u32) -> Option<String> {
    // `^(/star/(albumcover|starheads)/)(\d+)(/)`; ≤256 → 240, ≤800 → 800, else min(size, 1200).
    let applied = if size <= 256 { 240 } else if size <= 800 { 800 } else { size.min(1200) };
    rewrite_sized_segment(path, applied, &["/star/albumcover/", "/star/starheads/"])
}

/// `artworkOf` verbatim: what the pictures of one artwork have in common,
/// whichever card asked for them. YouTube stills are named by video, Google's
/// hosts drop the size ending, and everything else goes through the 512px
/// sizing pass (so two size variants of one picture converge), with NetEase's
/// interchangeable `pN` hosts folded onto `p.music.126.net` over https.
/// Nothing else is normalized — the query string and fragment stay, as they
/// do upstream.
pub fn artwork_of(url: &str) -> String {
    if let Some((host, path)) = host_of(url) {
        // `/^https?:\/\/i\d*\.ytimg\.com\/vi(?:_webp)?\/([^/?#]+)\//` — a
        // YouTube still is named by its size; what it shows is the video. The
        // trailing slash after the video id is part of the match.
        if let Some(after_i) = host.strip_prefix('i') {
            let digits: String = after_i.chars().take_while(|c| c.is_ascii_digit()).collect();
            if &after_i[digits.len()..] == ".ytimg.com" {
                let inner = path.strip_prefix("vi_webp/").or_else(|| path.strip_prefix("vi/"));
                if let Some(rest) = inner {
                    let video: String = rest.chars().take_while(|c| !matches!(c, '/' | '?' | '#')).collect();
                    if !video.is_empty() && rest.len() > video.len() && rest.as_bytes()[video.len()] == b'/' {
                        return format!("ytimg:{video}");
                    }
                }
            }
        }
        // `/^https?:\/\/[^/]+\.(?:googleusercontent|ggpht)\.com\//`
        if ends_with_host(host, "googleusercontent.com") || ends_with_host(host, "ggpht.com") {
            return strip_size_ending(url).to_owned();
        }
    }
    let sized = sized_cover_url(url, 512);
    // `.replace(/^http:/, 'https:')` — anchored at the start.
    let https = if let Some(rest) = sized.strip_prefix("http:") { format!("https:{rest}") } else { sized };
    netease_host_fold(&https)
}

fn netease_host_fold(url: &str) -> String {
    // `^https://p\d+\.music\.126\.net/` → `https://p.music.126.net/`
    let Some(rest) = url.strip_prefix("https://p") else { return url.to_string() };
    let digits: String = rest.chars().take_while(|c| c.is_ascii_digit()).collect();
    if digits.is_empty() {
        return url.to_string();
    }
    if rest[digits.len()..].starts_with(".music.126.net/") {
        return format!("https://p.music.126.net/{}", &rest[digits.len() + ".music.126.net/".len()..]);
    }
    url.to_string()
}

pub fn same_artwork(a: Option<&str>, b: Option<&str>) -> bool {
    matches!((a, b), (Some(a), Some(b)) if artwork_of(a) == artwork_of(b))
}

