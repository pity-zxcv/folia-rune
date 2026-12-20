use folia_mods::{project_folium_login_diagnostics, project_folium_login_form, project_folium_login_methods, project_folium_login_texts, project_folium_old_kept_account, project_folium_setup};
use serde_json::{Value, json};

fn key(value: &Value, field: &str) -> Option<String> {
    value.as_str().filter(|value| !value.is_empty()).map(|value| format!("k:{field}:{value}"))
}

#[test]
fn auth_adapter_matches_upstream_fixture() {
    let fixture: Value = serde_json::from_str(include_str!("fixtures/auth-adapter-fixture.json")).expect("fixture");
    let texts = json!({"title":"Sign in","note":"Note","caseNotes":{"cookie":"Cookie note","qr":""}});
    assert_eq!(project_folium_login_texts(&texts, key), fixture["texts"]);
    let methods = json!([
        {"id":"qr","label":"QR","icon":"./icons/qr.png","note":"Scan","preferred":true},
        {"id":"web","label":"Web","icon":"https://x.test/icon.png"},
        {"id":"data","label":"Data","icon":"data:image/png;base64,x"},
        {"id":"bad","label":"Bad","icon":"../secret.png"},
        {"id":"empty","label":"Empty","icon":""},
        null
    ]);
    assert_eq!(json!(project_folium_login_methods("demo", &methods, key)), fixture["methods"]);
    let form = json!({
        "fields":[
            {"key":"u","type":"text","label":"User","placeholder":"Name","required":true},
            {"key":"p","type":"password","label":"Password"},
            {"key":"bad","type":"hidden","label":"Hidden"},
            null
        ],
        "submitLabel":"Submit","note":"Form note","errors":{"bad":"Bad login","empty":""}
    });
    assert_eq!(project_folium_login_form(&form, key), fixture["form"]);
    let setup = json!({
        "title":"Setup","note":"Setup note",
        "steps":[
            {"id":"s1","title":"Step","note":"Step note","state":"done","detail":"detail","secret":{"label":"Secret","saved":true},"actions":[
                {"id":"a","label":"Action","kind":"run","primary":true},{"id":"bad","label":"Bad","kind":"bad"},null
            ]},
            {"id":"s2","title":"Todo","state":"badstate"},null
        ],
        "complete":true,"message":{"text":"Done","tone":"ok"}
    });
    assert_eq!(project_folium_setup(&setup, key).unwrap(), fixture["setup"]);
    let diagnostics = json!([
        {"label":"one","value":"value"},{"label":"num","value":2},{"label":"bool","value":true},
        {"label":"obj","value":{"x":1}},null,{"label":"","value":"x"}
    ]);
    assert_eq!(json!(project_folium_login_diagnostics(&diagnostics)), fixture["diagnostics"]);
    let old = json!({"user":{"id":7,"nickname":"User"},"collections":[{"id":"c","type":"playlist","name":"C"},null],"likedSongIds":["a",2,null]});
    assert_eq!(project_folium_old_kept_account("host", &old).unwrap(), fixture["old"]);
}
