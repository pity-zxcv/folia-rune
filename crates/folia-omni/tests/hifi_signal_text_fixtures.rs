use folia_omni::{
    describe_conversion, describe_stage, format_hifi_badge, stage_label, stage_status_label, verdict_description,
    verdict_label, verdict_title,
};
use serde_json::{Value, json};

fn translate(key: &str, params: Value) -> String {
    let mut object = serde_json::Map::new();
    object.insert("key".to_owned(), json!(key));
    if !params.as_object().is_some_and(|params| params.is_empty()) {
        object.insert("params".to_owned(), params);
    }
    serde_json::to_string(&Value::Object(object)).unwrap()
}
fn fmt(sample_rate: Value, bit_depth: Value, channels: Value, sample_format: &str, dsd_rate: Value) -> Value {
    json!({"sampleRate":sample_rate,"bitDepth":bit_depth,"channels":channels,"sampleFormat":sample_format,"dsdRate":dsd_rate})
}
fn base_fmt() -> Value {
    fmt(json!(44100), json!(16), json!(2), "s16", Value::Null)
}
fn stage(id: &str, conversions: &[&str], format: Value, status: &str, detail: Value) -> Value {
    json!({"id":id,"conversions":conversions,"format":format,"status":status,"detail":detail})
}
fn path(verdict: &str, stages: Vec<Value>, system: Value, exclusive: bool) -> Value {
    json!({"verdict":verdict,"stages":stages,"system":system,"output":{"exclusive":exclusive}})
}
fn paths() -> serde_json::Map<String, Value> {
    let normal = path(
        "converted",
        vec![
            stage(
                "source",
                &[],
                fmt(json!(44100), json!(24), json!(2), "flac", Value::Null),
                "passthrough",
                Value::Null,
            ),
            stage(
                "decode",
                &["format"],
                fmt(json!(44100), Value::Null, json!(2), "s32", Value::Null),
                "converted",
                Value::Null,
            ),
            stage("process", &[], Value::Null, "bypassed", json!("93%")),
            stage(
                "output",
                &["format"],
                fmt(json!(44100), Value::Null, json!(2), "s32", Value::Null),
                "converted",
                Value::Null,
            ),
        ],
        Value::Null,
        false,
    );
    let value = path(
        "converted",
        vec![
            stage(
                "decode",
                &["float-to-int"],
                fmt(json!(44100), Value::Null, json!(2), "float", Value::Null),
                "converted",
                Value::Null,
            ),
            stage(
                "output",
                &["float-to-int"],
                fmt(json!(44100), Value::Null, json!(2), "s32", Value::Null),
                "converted",
                Value::Null,
            ),
        ],
        Value::Null,
        false,
    );
    let system_report = json!({"checks":[
        {"id":"rate","ok":false,"detail":"44100 → 48000"},{"id":"filters","ok":false,"detail":"EasyEffects"},
        {"id":"streamVolume","ok":false,"detail":"87%"},{"id":"deviceVolume","ok":null,"detail":null},
        {"id":"otherStreams","ok":true,"detail":null}
    ],"deviceRate":48000});
    let shared_virtual = path(
        "shared-mixer",
        vec![stage("output", &[], base_fmt(), "converted", Value::Null)],
        json!({"checks":[{"id":"rate","ok":false,"detail":"unknown"}],"deviceRate":null}),
        true,
    );
    let shared_pipewire = path(
        "shared-mixer",
        vec![stage("output", &["shared-mixer"], base_fmt(), "converted", Value::Null)],
        system_report,
        false,
    );
    let unknown_rate = path(
        "shared-mixer",
        vec![stage("output", &[], base_fmt(), "converted", Value::Null)],
        json!({"checks":[],"deviceRate":null}),
        false,
    );
    let dop = path(
        "dop",
        vec![
            stage(
                "source",
                &[],
                fmt(Value::Null, Value::Null, json!(2), "dsd", json!(2822400)),
                "passthrough",
                Value::Null,
            ),
            stage(
                "output",
                &["dop"],
                fmt(json!(352800), Value::Null, json!(2), "s32", json!(2822400)),
                "converted",
                Value::Null,
            ),
        ],
        Value::Null,
        true,
    );
    json!({"normal":normal,"value":value,"sharedVirtual":shared_virtual,"sharedPipewire":shared_pipewire,"unknownRate":unknown_rate,"dop":dop}).as_object().unwrap().clone()
}

#[test]
fn hifi_signal_text_matches_upstream_fixture() {
    let fixture: Value = serde_json::from_str(include_str!("fixtures/hifi-signaltext-fixture.json")).unwrap();
    let paths = paths();
    for row in fixture["labels"].as_array().unwrap() {
        let input = row["input"].as_str().unwrap();
        assert_eq!(verdict_label(input, &translate), row["label"].as_str().unwrap());
        assert_eq!(verdict_title(input, &translate), row["title"].as_str().unwrap());
    }
    for row in fixture["stageLabels"].as_array().unwrap() {
        assert_eq!(stage_label(row["input"].as_str().unwrap(), &translate), row["out"].as_str().unwrap());
    }
    for row in fixture["statusLabels"].as_array().unwrap() {
        assert_eq!(stage_status_label(row["input"].as_str().unwrap(), &translate), row["out"].as_str().unwrap());
    }
    for row in fixture["descriptions"].as_array().unwrap() {
        let platform = row["platform"].as_str();
        assert_eq!(
            verdict_description(&paths[row["name"].as_str().unwrap()], &translate, platform),
            row["out"].as_str().unwrap(),
            "description"
        );
    }
    for row in fixture["badges"].as_array().unwrap() {
        assert_eq!(
            format_hifi_badge(
                &paths[row["name"].as_str().unwrap()],
                &translate,
                row["options"].get("deferred").and_then(Value::as_bool) == Some(true)
            ),
            row["out"],
            "badge"
        );
    }
    let shared = &paths["sharedPipewire"];
    for row in fixture["conversions"].as_array().unwrap() {
        assert_eq!(
            describe_conversion(row["conversion"].as_str().unwrap(), shared, &translate, row["stageId"].as_str()),
            row["out"].as_str().unwrap(),
            "conversion"
        );
    }
    for row in fixture["conversionNormal"].as_array().unwrap() {
        assert_eq!(
            describe_conversion(row["conversion"].as_str().unwrap(), &paths["normal"], &translate, None),
            row["out"].as_str().unwrap()
        );
    }
    for row in fixture["stages"].as_array().unwrap() {
        let path = &paths[row["name"].as_str().unwrap()];
        let stage = path["stages"]
            .as_array()
            .unwrap()
            .iter()
            .find(|stage| {
                stage["id"].as_str() == row["stage"].as_str() && stage["status"].as_str() == row["status"].as_str()
            })
            .unwrap();
        assert_eq!(describe_stage(stage, path, row["origin"].as_str(), &translate, Some("linux")), row["out"], "stage");
    }
}
