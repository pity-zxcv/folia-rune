// Parsing for Folia's small custom URL scheme.

/// Actions a `folia://` URL can ask the desktop app to perform.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DeepLink {
    NowPlaying,
    Jam { code: String, relay: Option<String> },
}

fn percent_decode(input: &str) -> Option<String> {
    let bytes = input.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        if bytes[index] == b'%' {
            if index + 2 >= bytes.len() {
                return None;
            }
            let hex = std::str::from_utf8(&bytes[index + 1..index + 3]).ok()?;
            out.push(u8::from_str_radix(hex, 16).ok()?);
            index += 3;
        } else {
            out.push(bytes[index]);
            index += 1;
        }
    }
    String::from_utf8(out).ok()
}

/// Parses `folia://now-playing` and `folia://jam/<room-code>[?relay=<percent-encoded ws/wss URL>]`.
pub fn parse(input: &str) -> Option<DeepLink> {
    let rest = input.get(..8).filter(|scheme| scheme.eq_ignore_ascii_case("folia://")).and_then(|_| input.get(8..))?;
    let (target, query) = rest.split_once('?').unwrap_or((rest, ""));
    let target = target.trim_matches('/');
    if target.eq_ignore_ascii_case("now-playing") {
        return Some(DeepLink::NowPlaying);
    }
    let code = target.strip_prefix("jam/").filter(|code| !code.is_empty())?.to_owned();
    let mut relay = None;
    for pair in query.split('&').filter(|pair| !pair.is_empty()) {
        let Some((key, value)) = pair.split_once('=') else {
            if pair == "relay" {
                return None;
            }
            continue;
        };
        if key == "relay" {
            relay = Some(percent_decode(value)?);
        }
    }
    Some(DeepLink::Jam { code, relay })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_now_playing() {
        assert_eq!(parse("folia://now-playing"), Some(DeepLink::NowPlaying));
    }

    #[test]
    fn parses_jam_room_and_encoded_relay() {
        assert_eq!(
            parse("folia://jam/ABC234?relay=wss%3A%2F%2Fjam.example%2Frelay"),
            Some(DeepLink::Jam { code: "ABC234".into(), relay: Some("wss://jam.example/relay".into()) })
        );
    }

    #[test]
    fn rejects_other_urls() {
        assert_eq!(parse("https://example.com/jam/ABC234"), None);
        assert_eq!(parse("folia://jam/"), None);
    }

    #[test]
    fn scheme_is_case_insensitive_and_unknown_query_junk_does_not_drop_the_room() {
        assert_eq!(parse("FOLIA://NOW-PLAYING"), Some(DeepLink::NowPlaying));
        assert_eq!(
            parse("folia://jam/ABC234?source=share&bare"),
            Some(DeepLink::Jam { code: "ABC234".into(), relay: None })
        );
        assert_eq!(parse("folia://jam/ABC234?relay"), None);
        assert_eq!(parse("folia://jam/ABC234?relay=wss%3A%2F%2Frelay.example%2F%zz"), None);
    }
}
