use serde_json::{Map, Value, json};
use std::collections::HashSet;

fn text(value: Option<&Value>) -> &str {
    value.and_then(Value::as_str).unwrap_or("")
}

fn boolean(value: Option<&Value>) -> bool {
    value.and_then(Value::as_bool) == Some(true)
}

fn source_skip_reason(declaration: &Value, state: &Value, feature: &str) -> Option<String> {
    let matching_only = !boolean(state.get("enabled")) && boolean(state.get("matchingOnly"));
    if !boolean(state.get("enabled")) && !matching_only {
        return Some("not-enabled".into());
    }
    if matching_only && (feature == "search" || text(declaration.get("access")) == "account") {
        return Some("matching-only".into());
    }
    if boolean(declaration.get("checksAvailability")) && !boolean(state.pointer("/availability/configured")) {
        return Some(state.pointer("/availability/reason").and_then(Value::as_str).unwrap_or("not-configured").into());
    }
    if text(declaration.get("access")) == "account" && !boolean(state.get("signedIn")) {
        return Some("needs-account".into());
    }
    None
}

fn judge(declaration: &Value, state: &Value, feature: &str) -> Value {
    let fallback = if feature == "search" { None } else { declaration.get("fallback").and_then(Value::as_str) };
    let stand_in = |because: &str, otherwise: &str| match state.get("fallback").and_then(Value::as_str) {
        Some("on") => json!({"route":"fallback","because":because}),
        Some("off") => json!({"skip":"fallback-off"}),
        Some("paused") => json!({"skip":"fallback-paused"}),
        _ => json!({"skip":otherwise}),
    };
    if fallback == Some("only") {
        if boolean(state.get("switchedOff")) {
            return json!({"skip":"not-enabled"});
        }
        let because = if boolean(state.get("enabled")) || boolean(state.get("matchingOnly")) {
            "not-declared"
        } else {
            "not-enabled"
        };
        return stand_in(because, "not-enabled");
    }
    let reason = source_skip_reason(declaration, state, feature);
    if fallback.is_none() {
        return reason.map_or_else(|| json!({"route":"source"}), |reason| json!({"skip":reason}));
    }
    let Some(reason) = reason else {
        return if boolean(state.get("paused")) && state.get("fallback").and_then(Value::as_str) == Some("on") {
            json!({"route":"fallback","because":"paused"})
        } else {
            json!({"route":"source"})
        };
    };
    if reason == "not-enabled" && boolean(state.get("switchedOff")) {
        return json!({"skip":reason});
    }
    stand_in(&reason, &reason)
}

pub fn resolve_participants<F>(declarations: &[Value], mut state_of: F, feature: &str) -> Value
where
    F: FnMut(&Value) -> Value,
{
    let mut ready = Vec::new();
    let mut skipped = Vec::new();
    let mut routes = Map::new();
    let mut stand_ins = Map::new();
    let mut seen = HashSet::new();
    for declaration in declarations {
        let source_id = text(declaration.get("sourceId")).to_owned();
        if !seen.insert(source_id.clone()) {
            continue;
        }
        let judgement = if boolean(declaration.get("hostOwned")) {
            json!({"route":"source"})
        } else {
            judge(declaration, &state_of(declaration), feature)
        };
        if let Some(reason) = judgement.get("skip") {
            skipped.push(json!({"sourceId":source_id,"reason":reason.clone()}));
            continue;
        }
        ready.push(json!(source_id.clone()));
        routes.insert(source_id.clone(), judgement["route"].clone());
        if let Some(because) = judgement.get("because") {
            stand_ins.insert(source_id, because.clone());
        }
    }
    json!({"ready":ready,"skipped":skipped,"routes":routes,"standIns":stand_ins})
}

fn fallback_only(source_id: &str) -> Value {
    json!({"sourceId":source_id,"access":"anonymous","checksAvailability":false,"fallback":"only"})
}

fn put_bool(object: &mut Value, key: &str, value: bool) {
    if value { object[key] = Value::Bool(true); }
}

/// Builds the declaration list exactly as upstream `declaredParticipants`, from the lyric-source registry,
/// Folium source declarations and the provider registry. Store liveness itself remains injected.
pub fn declared_participants(
    feature: &str,
    lyric_registry: &mut folia_lyrics::LyricSourceRegistry,
    declarations: &crate::SourceDeclarations,
    providers: &crate::OnlineMusicProviderRegistry,
) -> Vec<Value> {
    if feature == "lyrics" {
        return lyric_registry.entries().iter().map(|source| {
            let id = source.get("id").and_then(Value::as_str).unwrap_or_default();
            if lyric_registry.registered(id).is_none() { return fallback_only(id); }
            let platform = source.get("platform").and_then(Value::as_bool) == Some(true);
            let mut row = json!({
                "sourceId":id,
                "access":if source.get("needsAccount").and_then(Value::as_bool)==Some(true) {"account"} else {"anonymous"},
                "checksAvailability":source.get("needsConfiguredProvider").and_then(Value::as_bool)==Some(true)
            });
            if !platform { row["hostOwned"] = Value::Bool(true); }
            if platform && lyric_registry.fallback(id).is_some() { row["fallback"] = json!("standby"); }
            row
        }).collect();
    }
    if feature == "metadata" {
        let mut all: Vec<Value> = lyric_registry.entries().iter()
            .filter(|source| source.get("metadataMatch").and_then(Value::as_bool)==Some(true))
            .filter(|source| lyric_registry.registered(source.get("id").and_then(Value::as_str).unwrap_or_default()).is_some())
            .map(|source| json!({"sourceId":source.get("id").cloned().unwrap_or(Value::Null),"access":"anonymous","checksAvailability":false}))
            .collect();
        for (source_id, declaration) in declarations.list() {
            let Some(songs) = declaration.get("songs") else { continue; };
            if songs.get("metadataMatch").and_then(Value::as_bool) != Some(true) { continue; }
            if all.iter().any(|known| known.get("sourceId").and_then(Value::as_str)==Some(source_id)) { continue; }
            all.push(json!({
                "sourceId":source_id,
                "access":songs.get("access").cloned().unwrap_or_else(||json!("anonymous")),
                "checksAvailability":declaration.get("checksAvailability").and_then(Value::as_bool)==Some(true)
            }));
        }
        for fallback in lyric_registry.list_fallbacks() {
            if fallback.get("metadataMatch").and_then(Value::as_bool) != Some(true) { continue; }
            let id = fallback.get("id").and_then(Value::as_str).unwrap_or_default();
            if let Some(row) = all.iter_mut().find(|known| known.get("sourceId").and_then(Value::as_str)==Some(id)) {
                row["fallback"] = json!("standby");
            } else {
                all.push(fallback_only(id));
            }
        }
        let entries = lyric_registry.entries();
        let lyric_rank = |source_id: &str| entries.iter().position(|source| source.get("id").and_then(Value::as_str)==Some(source_id)).unwrap_or(entries.len());
        all.sort_by_key(|row| lyric_rank(row.get("sourceId").and_then(Value::as_str).unwrap_or_default()));
        return all;
    }
    providers.list_ids().into_iter().map(|source_id| {
        let provider = providers.get(&source_id).expect("listed provider");
        let access = declarations.get(&source_id)
            .and_then(|declaration| declaration.pointer("/search/access"))
            .cloned()
            .unwrap_or_else(|| if provider.capabilities.get("auth").and_then(Value::as_bool)==Some(true) { json!("account") } else { json!("anonymous") });
        json!({"sourceId":source_id,"access":access,"checksAvailability":true})
    }).collect()
}

fn truthy(value: Option<&Value>) -> bool {
    match value {
        None | Some(Value::Null) => false,
        Some(Value::Bool(value)) => *value,
        Some(Value::Number(value)) => value.as_f64() != Some(0.0),
        Some(Value::String(value)) => !value.is_empty(),
        Some(Value::Array(_)) | Some(Value::Object(_)) => true,
    }
}

/// The upstream `liveState` read, with the zustand/localStorage stores represented by their Rust host-store ports.
pub fn live_cross_source_state(
    feature: &str,
    declaration: &Value,
    providers: &crate::OnlineMusicProviderRegistry,
    accounts: &crate::OnlineProviderAccountStore,
    states: &crate::SourceStates,
    readiness: &crate::SourceReadiness,
    lyric_registry: &folia_lyrics::LyricSourceRegistry,
) -> Value {
    let source_id = declaration.get("sourceId").and_then(Value::as_str).unwrap_or_default();
    let provider = providers.get(source_id);
    let registered = provider.is_some();
    let source_state = states.get(source_id).as_str();
    let matching_only = crate::is_source_matching_only(registered, source_state);
    let availability = provider
        .and_then(|provider| provider.get_availability.as_ref().map(|call| call(&Value::Null)))
        .filter(|value| !value.is_null())
        .unwrap_or_else(|| json!({"configured":true}));
    let account = accounts.accounts.get(source_id);
    let signed_in = !matching_only
        && if feature == "search" {
            account.is_some_and(|account| account.status == "authenticated")
        } else {
            account.is_some_and(|account| truthy(Some(&account.user)))
        };
    let mut state = json!({
        "enabled":crate::is_source_enabled(registered,source_state),
        "availability":availability,
        "signedIn":signed_in
    });
    if matching_only { state["matchingOnly"] = Value::Bool(true); }
    if declaration.get("fallback").is_none() || feature == "search" { return state; }
    state["switchedOff"] = json!(crate::source_switched_off(source_state));
    let fallback = if readiness.sources_settled_now() {
        lyric_registry.policy().map(|policy| policy.availability(source_id)).unwrap_or_else(|| "off".to_owned())
    } else {
        "unsettled".to_owned()
    };
    state["fallback"] = json!(fallback);
    state["paused"] = json!(lyric_registry.policy().is_some_and(|policy| policy.source_paused(source_id)));
    state
}

/// The live integration of upstream `participants`: declarations, state reads and resolution in one deterministic call.
pub fn live_participants(
    feature: &str,
    lyric_registry: &mut folia_lyrics::LyricSourceRegistry,
    declarations: &crate::SourceDeclarations,
    providers: &crate::OnlineMusicProviderRegistry,
    accounts: &crate::OnlineProviderAccountStore,
    states: &crate::SourceStates,
    readiness: &crate::SourceReadiness,
) -> Value {
    let declared = declared_participants(feature, lyric_registry, declarations, providers);
    resolve_participants(&declared, |declaration| {
        live_cross_source_state(feature, declaration, providers, accounts, states, readiness, lyric_registry)
    }, feature)
}

fn resolve_one_live(
    feature: &str,
    source_id: &str,
    lyric_registry: &mut folia_lyrics::LyricSourceRegistry,
    declarations: &crate::SourceDeclarations,
    providers: &crate::OnlineMusicProviderRegistry,
    accounts: &crate::OnlineProviderAccountStore,
    states: &crate::SourceStates,
    readiness: &crate::SourceReadiness,
) -> Option<Value> {
    let declaration = declared_participants(feature, lyric_registry, declarations, providers)
        .into_iter()
        .find(|candidate| candidate.get("sourceId").and_then(Value::as_str) == Some(source_id))?;
    Some(resolve_participants(std::slice::from_ref(&declaration), |_| {
        live_cross_source_state(feature, &declaration, providers, accounts, states, readiness, lyric_registry)
    }, feature))
}

pub fn is_participant_ready_live(
    feature: &str,
    source_id: &str,
    lyric_registry: &mut folia_lyrics::LyricSourceRegistry,
    declarations: &crate::SourceDeclarations,
    providers: &crate::OnlineMusicProviderRegistry,
    accounts: &crate::OnlineProviderAccountStore,
    states: &crate::SourceStates,
    readiness: &crate::SourceReadiness,
) -> bool {
    resolve_one_live(feature, source_id, lyric_registry, declarations, providers, accounts, states, readiness)
        .is_some_and(|result| result.get("ready").and_then(Value::as_array).is_some_and(|ready| ready.len() == 1))
}

pub fn participant_skip_reason_live(
    feature: &str,
    source_id: &str,
    lyric_registry: &mut folia_lyrics::LyricSourceRegistry,
    declarations: &crate::SourceDeclarations,
    providers: &crate::OnlineMusicProviderRegistry,
    accounts: &crate::OnlineProviderAccountStore,
    states: &crate::SourceStates,
    readiness: &crate::SourceReadiness,
) -> Value {
    resolve_one_live(feature, source_id, lyric_registry, declarations, providers, accounts, states, readiness)
        .and_then(|result| result.pointer("/skipped/0/reason").cloned())
        .unwrap_or(Value::Null)
}

pub fn participant_route_live(
    feature: &str,
    source_id: &str,
    lyric_registry: &mut folia_lyrics::LyricSourceRegistry,
    declarations: &crate::SourceDeclarations,
    providers: &crate::OnlineMusicProviderRegistry,
    accounts: &crate::OnlineProviderAccountStore,
    states: &crate::SourceStates,
    readiness: &crate::SourceReadiness,
) -> Value {
    resolve_one_live(feature, source_id, lyric_registry, declarations, providers, accounts, states, readiness)
        .and_then(|result| result.get("routes").and_then(Value::as_object).and_then(|routes| routes.get(source_id)).cloned())
        .unwrap_or(Value::Null)
}
