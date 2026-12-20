use std::sync::{Arc, Mutex};

use folia_omni::SourceDeclarations;
use serde_json::{Value, json};

fn pair_list(declarations: &SourceDeclarations) -> Value {
    declarations.list().iter().map(|(id, declaration)| json!([id, declaration])).collect()
}

#[test]
fn source_declarations_match_upstream_fixture() {
    let fixture: Value = serde_json::from_str(include_str!("fixtures/source-declarations-fixture.json")).unwrap();
    let mut declarations = SourceDeclarations::default();
    let events = Arc::new(Mutex::new(Vec::<String>::new()));
    let listener_events = events.clone();
    let listener_token = declarations.subscribe(Box::new(move || {
        let mut events = listener_events.lock().unwrap();
        let len = events.len();
        events.push(format!("heard{len}"));
    }));
    let mut trace = Vec::new();
    macro_rules! snap {
        ($label:literal) => {{
            trace.push(json!({
                "label":$label,
                "netease":declarations.get("netease").cloned().unwrap_or(Value::Null),
                "qq":declarations.get("qq").cloned().unwrap_or(Value::Null),
                "list":pair_list(&declarations),
                "events":events.lock().unwrap().clone(),
            }));
        }};
    }

    snap!("initial");
    let declaration_a = json!({"checksAvailability":false,"search":{"access":"anonymous"}});
    let undeclare_a = declarations.declare("netease", declaration_a.clone());
    snap!("declareNetease");
    let undeclare_b = declarations.declare("qq", json!({"checksAvailability":true}));
    snap!("declareQq");
    let replacement = json!({"checksAvailability":true,"lyrics":{"access":"account","crossSource":null}});
    let undeclare_replacement = declarations.declare("netease", replacement);
    snap!("redeclareNetease");
    declarations.undeclare("netease", undeclare_a);
    snap!("staleUndeclareDoesNothing");
    declarations.undeclare("netease", undeclare_replacement);
    snap!("currentUndeclareRemoves");
    declarations.undeclare("qq", undeclare_b);
    snap!("qqRemoved");
    declarations.unsubscribe(listener_token);
    declarations.declare("netease", declaration_a);
    snap!("afterUnsubscribe");

    assert_eq!(json!(trace), fixture);
}
