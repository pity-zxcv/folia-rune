use folia_ui_rune::bravais::{
    BravaisLayerRegistration, BravaisLayerSlot, BravaisStageState, LibrarySuiteId,
    resolve_current_layer, resolve_library_layer_presentation,
};
use serde_json::Value;

fn fixture() -> Value {
    let raw = include_str!("bravaisStageStoreFixture.json");
    serde_json::from_str(raw).expect("valid json")
}

fn parse_suite(s: &str) -> LibrarySuiteId {
    LibrarySuiteId::from_str_opt(s).unwrap_or_else(|| panic!("unknown suite {s}"))
}

#[test]
fn stage_store_and_library_presentation_match() {
    let f = fixture();
    let steps = &f["steps"];

    let mut s: BravaisStageState<String> = BravaisStageState::default();
    s.register(BravaisLayerSlot::Home, 1, "home:1".into());
    assert_eq!(s.home.as_ref().unwrap().token, steps["step1"]["home"]["token"].as_u64().unwrap());
    assert_eq!(s.home.as_ref().unwrap().layer, steps["step1"]["home"]["key"].as_str().unwrap());
    assert!(s.top.is_none());

    s.register(BravaisLayerSlot::Top, 2, "col:1".into());
    assert_eq!(s.top.as_ref().unwrap().token, steps["step2"]["top"]["token"].as_u64().unwrap());
    assert_eq!(s.top.as_ref().unwrap().layer, steps["step2"]["top"]["key"].as_str().unwrap());

    s.register(BravaisLayerSlot::Top, 3, "col:2".into());
    s.release(BravaisLayerSlot::Top, 2);
    assert_eq!(s.top.as_ref().unwrap().token, steps["step3"]["topToken"].as_u64().unwrap());
    assert_eq!(s.top.as_ref().unwrap().layer, steps["step3"]["topKey"].as_str().unwrap());

    s.release(BravaisLayerSlot::Top, 3);
    assert!(s.top.is_none());
    assert!(steps["step4"]["top"].is_null());

    s.register(BravaisLayerSlot::Home, 1, "home:2".into());
    assert_eq!(s.home.as_ref().unwrap().token, steps["step5"]["homeToken"].as_u64().unwrap());
    assert_eq!(s.home.as_ref().unwrap().layer, steps["step5"]["homeKey"].as_str().unwrap());

    let home1 = BravaisLayerRegistration {
        token: 1,
        layer: "home:1".to_string(),
    };
    let top1 = BravaisLayerRegistration {
        token: 2,
        layer: "col:1".to_string(),
    };
    let prev = "prev".to_string();

    for c in f["resolveCases"].as_array().unwrap() {
        let depth = c["depth"].as_u64().unwrap() as usize;
        let home = if c["hasHome"].as_bool().unwrap() { Some(&home1) } else { None };
        let top = if c["hasTop"].as_bool().unwrap() { Some(&top1) } else { None };
        let previous = if c["hasPrev"].as_bool().unwrap() { Some(&prev) } else { None };
        let (layer, owned) = resolve_current_layer(depth, home, top, previous);
        assert_eq!(layer.map(String::as_str), c["layerKey"].as_str());
        assert_eq!(owned, c["owned"].as_bool().unwrap());
    }

    for c in f["presentationCases"].as_array().unwrap() {
        let inp = &c["input"];
        let got = resolve_library_layer_presentation(
            inp["hasOpenLayer"].as_bool().unwrap(),
            inp["stageSuiteId"].as_str().map(parse_suite),
            parse_suite(inp["layerSuiteId"].as_str().unwrap()),
        );
        let w = &c["output"];
        assert_eq!(got.show_backdrop, w["showBackdrop"].as_bool().unwrap());
        assert_eq!(got.hide_home, w["hideHome"].as_bool().unwrap());
    }
}
