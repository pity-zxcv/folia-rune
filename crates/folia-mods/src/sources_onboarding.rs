use crate::external_sources::held_by_row;
use serde_json::{Value,json};

/// Built-in source rows listed by the first-start sources page: host/builtin/override, never takeovers.
pub fn pick_onboarding_sources(rows:&[Value])->Vec<Value>{
    rows.iter().filter(|row|{
        !row.get("takeover").and_then(Value::as_bool).unwrap_or(false)
            && matches!(row.get("tier").and_then(Value::as_str),Some("host"|"builtin"|"override"))
    }).map(|row|json!({
        "sourceId":row.get("sourceId").cloned().unwrap_or(Value::Null),
        "name":row.get("name").cloned().unwrap_or(Value::Null),
        "keepForMatching":row.get("keepForMatching").and_then(Value::as_bool).unwrap_or(false),
        "enableNotice":row.get("enableNotice").cloned().unwrap_or(Value::Null),
    })).collect()
}

/// External rows with an Awesome-Folia entry that no source row holds, in upstream object order.
pub fn pick_onboarding_external_sources(external_sources:&Value,rows:&[Value])->Vec<Value>{
    external_sources.as_object().map(|object|object.iter().filter_map(|(source_id,external)|{
        let awesome=external.get("awesome").and_then(Value::as_str)?;
        (!held_by_row(rows,source_id)).then(||json!({"sourceId":source_id,"awesome":awesome}))
    }).collect()).unwrap_or_default()
}

/// Ticked means enabled; unticked keep-for-matching means matching; every other unticked source is disabled.
pub fn resolve_sources_onboarding_choices(sources:&[Value],ticked:&[String])->Value{
    let mut out=serde_json::Map::new();
    for source in sources{
        let Some(id)=source.get("sourceId").and_then(Value::as_str)else{continue};
        let state=if ticked.iter().any(|tick|tick==id){"enabled"}else if source.get("keepForMatching").and_then(Value::as_bool).unwrap_or(false){"matching"}else{"disabled"};
        out.insert(id.to_owned(),json!(state));
    }
    Value::Object(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn upstream_fixture_matches_choice_mapping() {
        let fixture: Value = serde_json::from_str(include_str!("../tests/fixtures/sources-onboarding-fixture.json")).unwrap();
        let source = |source_id: &str, keep: bool| json!({"sourceId": source_id, "keepForMatching": keep});
        let make_ticked = |ids: &[&str]| ids.iter().map(|id| (*id).to_owned()).collect::<Vec<_>>();
        let run = |sources: &[Value], ticked: &[&str]| resolve_sources_onboarding_choices(sources, &make_ticked(ticked));
        assert_eq!(
            run(&[source("kugou", false), source("qq", true), source("bodian", false)], &["kugou"]),
            fixture["mixed"],
        );
        assert_eq!(run(&[source("kugou", false), source("qq", true)], &[]), fixture["allUnticked"]);
        assert_eq!(run(&[source("kugou", false), source("qq", true)], &["kugou", "qq"]), fixture["allTicked"]);
        assert_eq!(run(&[], &["kugou"]), fixture["empty"]);
    }
}
