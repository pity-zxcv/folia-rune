use folia_omni::resolve_participants;
use serde_json::{Value, json};

fn declaration(source_id: &str, extra: Value) -> Value {
    let mut value = json!({"sourceId":source_id,"access":"anonymous","checksAvailability":false});
    for (key, item) in extra.as_object().unwrap() {
        value[key] = item.clone();
    }
    value
}

fn state(extra: Value) -> Value {
    let mut value = json!({"enabled":true,"availability":{"configured":true},"signedIn":false});
    for (key, item) in extra.as_object().unwrap() {
        value[key] = item.clone();
    }
    value
}

fn lookup(states: &Value) -> impl FnMut(&Value) -> Value + '_ {
    move |declaration| states[declaration["sourceId"].as_str().unwrap()].clone()
}

#[test]
fn cross_source_participants_match_upstream_fixture() {
    let fixture: Value = serde_json::from_str(include_str!("fixtures/cross-source-fixture.json")).unwrap();
    let declarations = vec![
        declaration("host", json!({"hostOwned":true})),
        declaration("ready", json!({})),
        declaration("dupe", json!({})),
        declaration("dupe", json!({})),
        declaration("notEnabled", json!({})),
        declaration("matchingLyrics", json!({})),
        declaration("matchingSearch", json!({})),
        declaration("matchingAccount", json!({"access":"account"})),
        declaration("needsConfigured", json!({"checksAvailability":true})),
        declaration("runtimeUnavailable", json!({"checksAvailability":true})),
        declaration("accountSignedOut", json!({"access":"account"})),
        declaration("accountSignedIn", json!({"access":"account"})),
    ];
    let states = json!({
        "host": state(json!({"enabled":false})),
        "ready": state(json!({})),
        "dupe": state(json!({})),
        "notEnabled": state(json!({"enabled":false})),
        "matchingLyrics": state(json!({"enabled":false,"matchingOnly":true})),
        "matchingSearch": state(json!({"enabled":false,"matchingOnly":true})),
        "matchingAccount": state(json!({"enabled":false,"matchingOnly":true})),
        "needsConfigured": state(json!({"availability":{"configured":false}})),
        "runtimeUnavailable": state(json!({"availability":{"configured":false,"reason":"runtime-unavailable"}})),
        "accountSignedOut": state(json!({})),
        "accountSignedIn": state(json!({"signedIn":true})),
    });
    assert_eq!(resolve_participants(&declarations, lookup(&states), "lyrics"), fixture["basicLyrics"]);
    assert_eq!(resolve_participants(&declarations, lookup(&states), "search"), fixture["basicSearch"]);

    let fallback_declarations = vec![
        declaration("standbyOnPaused", json!({"fallback":"standby"})),
        declaration("standbyOnReadyPaused", json!({"fallback":"standby"})),
        declaration("standbyOffSkipped", json!({"fallback":"standby"})),
        declaration("standbyPausedSkipped", json!({"fallback":"standby"})),
        declaration("standbyUnsettledSkipped", json!({"fallback":"standby"})),
        declaration("standbyNoFallbackField", json!({"fallback":"standby"})),
        declaration("switchedOffNoStandIn", json!({"fallback":"standby"})),
        declaration("onlyOn", json!({"fallback":"only"})),
        declaration("onlyOff", json!({"fallback":"only"})),
        declaration("onlyPaused", json!({"fallback":"only"})),
        declaration("onlyUnsettled", json!({"fallback":"only"})),
        declaration("onlySwitchedOff", json!({"fallback":"only"})),
    ];
    let fallback_states = json!({
        "standbyOnPaused": state(json!({"enabled":false,"fallback":"on"})),
        "standbyOnReadyPaused": state(json!({"enabled":true,"fallback":"on","paused":true})),
        "standbyOffSkipped": state(json!({"enabled":false,"fallback":"off"})),
        "standbyPausedSkipped": state(json!({"enabled":false,"fallback":"paused"})),
        "standbyUnsettledSkipped": state(json!({"enabled":false,"fallback":"unsettled"})),
        "standbyNoFallbackField": state(json!({"enabled":false})),
        "switchedOffNoStandIn": state(json!({"enabled":false,"fallback":"on","switchedOff":true})),
        "onlyOn": state(json!({"enabled":false,"fallback":"on"})),
        "onlyOff": state(json!({"enabled":false,"fallback":"off"})),
        "onlyPaused": state(json!({"enabled":false,"fallback":"paused"})),
        "onlyUnsettled": state(json!({"enabled":false,"fallback":"unsettled"})),
        "onlySwitchedOff": state(json!({"enabled":false,"fallback":"on","switchedOff":true})),
    });
    assert_eq!(resolve_participants(&fallback_declarations, lookup(&fallback_states), "lyrics"), fixture["fallbacks"]);
}
