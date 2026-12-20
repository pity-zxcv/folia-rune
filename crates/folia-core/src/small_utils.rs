//! Small host-independent upstream utilities ported with fixture comparison.

const BYTE_UNITS: [&str; 5] = ["B", "KB", "MB", "GB", "TB"];

fn fixed_number(value: f64, digits: usize) -> f64 {
    format!("{value:.digits$}").parse().unwrap_or(value)
}

fn number_text(value: f64, digits: usize) -> String {
    if digits == 0 {
        return format!("{value:.0}");
    }
    let mut text = format!("{value:.digits$}");
    while text.contains('.') && text.ends_with('0') {
        text.pop();
    }
    if text.ends_with('.') {
        text.pop();
    }
    text
}

/// `formatByteSize`: binary 1024 units; a value rounding up to 1024 advances a unit.
pub fn format_byte_size(bytes: f64) -> String {
    if !bytes.is_finite() || bytes < 0.0 {
        return "—".to_owned();
    }
    let mut value = bytes;
    let mut unit = 0usize;
    while unit < BYTE_UNITS.len() - 1 && fixed_number(value, 2) >= 1024.0 {
        value /= 1024.0;
        unit += 1;
    }
    format!("{} {}", number_text(value, if unit == 0 { 0 } else { 2 }), BYTE_UNITS[unit])
}

/// `openAIEndpointOf`: scheme and host of a URL-like setting, else the trimmed value without trailing slashes.
pub fn open_ai_endpoint_of(raw_url: Option<&str>) -> String {
    const DEFAULT_OPENAI_ENDPOINT: &str = "https://api.openai.com";
    let trimmed = raw_url.unwrap_or("").trim();
    if trimmed.is_empty() {
        return DEFAULT_OPENAI_ENDPOINT.to_owned();
    }
    if let Ok(url) = url::Url::parse(trimmed) {
        let host = url.host_str().unwrap_or_default();
        let host = if let Some(port) = url.port() { format!("{host}:{port}") } else { host.to_owned() };
        return format!("{}://{host}", url.scheme());
    }
    trimmed.trim_end_matches('/').to_owned()
}

/// `shuffledCopy`: non-mutating Fisher-Yates shuffle driven by a `[0,1)` random source.
pub fn shuffled_copy<T: Clone>(items: &[T], mut random: impl FnMut() -> f64) -> Vec<T> {
    let mut result = items.to_vec();
    for index in (1..result.len()).rev() {
        let random_index = (random() * (index + 1) as f64).floor() as usize;
        result.swap(index, random_index.min(index));
    }
    result
}
