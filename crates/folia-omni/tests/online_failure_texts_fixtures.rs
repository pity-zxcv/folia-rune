use folia_omni::{ONLINE_FAILURE_CASE_IDS, online_failure_message, online_failure_quote};
use serde_json::{Map, Value, json};

fn fixture() -> Value {
    serde_json::from_str(include_str!("fixtures/online-failure-texts-fixture.json")).unwrap()
}

fn number_text(number: f64) -> String {
    if number.fract() == 0.0 { format!("{number:.0}") } else { number.to_string() }
}

fn translate(key: &str, values: Option<&Map<String, Value>>) -> String {
    let template = match key {
        "failure.unreachable" => "Cannot connect to {{provider}}",
        "failure.localServiceStopped" => "The local {{provider}} service is not running",
        "failure.retryLater" => "{{provider}}: try again later",
        "failure.signInNeeded" => "{{provider}} sign-in expired",
        "failure.noAudio" => "{{provider}} returned no audio",
        "failure.audioUnplayable" => "The audio cannot be played",
        "failure.refused" => "Request refused by {{provider}}",
        "failure.noteCheckNetwork" => "Check your network",
        "failure.noteRestartApp" => "Restart Folia",
        "failure.noteRetryLater" => "Try again later",
        "failure.noteSignIn" => "Sign in again",
        "failure.noteUnknown" => "Unknown error",
        "failure.accountRefused" => "This {{provider}} account cannot play here",
        "failure.noteAccountRefused" => "Audio unavailable due to official restrictions",
        "failure.noteMaybeSignIn" => "Signing in may make it playable",
        "failure.noteMaybeSubscription" => "May need a membership to play",
        "failure.noteMaybeRegion" => "May be restricted in your region",
        "status.loginExpired" => "Login expired. Please sign in again",
        "status.songPreviewOnly" => "This account can only play a preview",
        "status.songSubscriptionRequired" => "Paid {{provider}} account required",
        "status.songRegionRestricted" => "Plays on mainland China networks only",
        "status.songServiceNotConfigured" => {
            "This music source isn't available here (not set up, or the desktop app is required)."
        }
        "status.songRateLimited" => "Too many requests. Try again in {{seconds}}s.",
        "status.songLoginRequired" => "Sign in to play this song.",
        "status.songPurchaseRequired" => "This song must be purchased before it can be played.",
        "status.songEntitlementRequired" => {
            "Your account can't play this song (a membership or purchase may be required)."
        }
        "status.songUnavailable" => "Song has been taken down",
        "status.playbackFailed" => "Playback failed",
        "playlist.loadFailedPlain" => "Failed to load",
        "playlist.loadNotPublic" => "This playlist is not public",
        missing => return missing.to_owned(),
    };
    let mut result = template.to_owned();
    if let Some(values) = values {
        for (key, value) in values {
            let replacement = match value {
                Value::Number(number) => number.as_f64().map(number_text).unwrap_or_default(),
                Value::String(text) => text.clone(),
                _ => String::new(),
            };
            result = result.replace(&format!("{{{{{key}}}}}"), &replacement);
        }
    }
    result
}

fn strip_null_fields(value: &Value) -> Value {
    match value {
        Value::Object(object) => object
            .iter()
            .filter(|(_, value)| !value.is_null())
            .map(|(key, value)| (key.clone(), strip_null_fields(value)))
            .collect(),
        Value::Array(values) => Value::Array(values.iter().map(strip_null_fields).collect()),
        value => value.clone(),
    }
}

fn shown(case: &str, facts: Value, operation: &str, provider_id: Option<&str>) -> Value {
    let mut row = json!({"case":case,"operation":operation,"facts":facts});
    if let Some(provider_id) = provider_id {
        row["providerId"] = json!(provider_id);
    }
    row
}

fn message(row: &Value) -> Value {
    online_failure_message(row, translate)
}

#[test]
fn online_failure_text_matrix_matches_upstream_fixture() {
    let fixture = fixture();
    let rows = Map::from_iter(ONLINE_FAILURE_CASE_IDS.iter().map(|case| {
        (
            (*case).to_owned(),
            json!({
                "playbackProvider": message(&shown(case, json!({}), "playback-url", None)),
                "playbackBare": message(&shown(case, json!({}), "playback-url", None)),
                "collectionProvider": message(&shown(case, json!({}), "collection", Some("netease"))),
            }),
        )
    }));
    assert_eq!(Value::Object(rows), fixture["caseRows"]);
}

#[test]
fn online_failure_specials_and_quotes_match_upstream_fixture() {
    let fixture = fixture();
    let special = json!({
        "signInSignedOut": message(&shown("sign-in-needed", json!({"signedOut":true}), "playback-url", None)),
        "signInExpired": message(&shown("sign-in-needed", json!({"signedOut":false}), "playback-url", None)),
        "signInSignedOutProvider": message(&shown("sign-in-needed", json!({"signedOut":true}), "playback-url", Some("netease"))),
        "retryKnownWaitProvider": message(&shown("retry-later", json!({"retryAfterMs":2500}), "playback-url", Some("netease"))),
        "retryKnownWait": message(&shown("retry-later", json!({"retryAfterMs":2500}), "playback-url", None)),
        "retryTinyWait": message(&shown("retry-later", json!({"retryAfterMs":1}), "playback-url", None)),
        "retryZeroWait": message(&shown("retry-later", json!({"retryAfterMs":0}), "playback-url", None)),
        "retryBareWait": message(&shown("retry-later", json!({"retryAfterMs":2500}), "playback-url", None)),
        "likelySignIn": message(&shown("unknown", json!({"likelyCause":"sign-in"}), "playback-url", None)),
        "likelySubscription": message(&shown("refused", json!({"likelyCause":"subscription"}), "playback-url", None)),
        "likelyRegion": message(&shown("unreachable", json!({"likelyCause":"region"}), "playback-url", None)),
        "bareRetryNoWait": message(&shown("retry-later", json!({}), "playback-url", None)),
        "unknownNoProvider": message(&shown("unknown", json!({}), "playback-url", None)),
    });
    assert_eq!(special, fixture["special"]);

    let quotes = json!({
        "emptyPlayback": online_failure_quote(&shown("unknown", json!({}), "playback-url", None)),
        "messageWithCode": online_failure_quote(&shown("refused", json!({"message":"No","code":"E_NO","httpStatus":400}), "playback-url", None)),
        "codeOnly": online_failure_quote(&shown("refused", json!({"code":"E_ONLY","httpStatus":400}), "playback-url", None)),
        "httpOnly": online_failure_quote(&shown("refused", json!({"httpStatus":418}), "playback-url", None)),
        "mediaKnown": online_failure_quote(&shown("audio-unplayable", json!({"code":"3","message":"decode"}), "media", None)),
        "mediaUnknown": online_failure_quote(&shown("audio-unplayable", json!({"code":"9","message":"odd"}), "media", None)),
        "mediaNoCode": online_failure_quote(&shown("audio-unplayable", json!({"message":"decode"}), "media", None)),
    });
    assert_eq!(strip_null_fields(&quotes), fixture["quotes"]);
}
