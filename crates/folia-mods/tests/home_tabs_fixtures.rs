use folia_mods::FoliumHomeTabs;
use serde_json::{Value, json};

fn fixture() -> Value {
    serde_json::from_str(include_str!("fixtures/hometabs-fixture.json")).expect("fixture")
}

fn state(tabs: &FoliumHomeTabs) -> Value {
    json!({
        "activeId":tabs.active_id(),
        "list":tabs.registry.list().iter().map(|entry| json!({"id":entry.id,"modId":entry.mod_id,"name":entry.name,"def":entry.def})).collect::<Vec<_>>(),
    })
}

fn error_of(result: Result<folia_mods::FoliumRegistryHandle, String>) -> Value {
    match result {
        Ok(handle) => json!({"handle":handle.id}),
        Err(message) => json!({"thrown":message}),
    }
}

#[test]
fn home_tabs_match_upstream_fixture() {
    let fixture = fixture();
    let mut tabs = FoliumHomeTabs::new();
    let validation = vec![
        error_of(tabs.register("m", &json!({"id":"badmount","label":{"en":"x"}}), false)),
        error_of(tabs.register("m", &json!({"id":"badlabel","mount":"function","label":"x"}), true)),
        error_of(tabs.register("m", &json!({"id":"badlabel2","mount":"function","label":[]}), true)),
        error_of(tabs.register("m", &json!({"id":"badlabel3","mount":"function","label":{"en":3}}), true)),
        error_of(tabs.register(
            "m",
            &json!({"id":"badorder","mount":"function","label":{"en":"x"},"order":null}),
            true,
        )),
    ];
    assert_eq!(json!(validation), fixture["validation"]);
    assert_eq!(tabs.select("m:missing"), fixture["selectMissing"].as_bool().expect("bool"));
    assert_eq!(state(&tabs), fixture["before"]);
    let handle = tabs
        .register("m", &json!({"id":"tab","mount":"function","label":{"en":"Tab"},"order":2,"extra":"kept"}), true)
        .expect("register");
    assert_eq!(state(&tabs), fixture["afterRegister"]);
    assert_eq!(tabs.select("m:tab"), fixture["selectValid"].as_bool().expect("bool"));
    assert_eq!(state(&tabs), fixture["afterSelect"]);
    tabs.close();
    assert_eq!(state(&tabs), fixture["afterClose"]);
    tabs.select("m:tab");
    tabs.unregister_handle(&handle);
    assert_eq!(state(&tabs), fixture["afterRemoveActive"]);
}
