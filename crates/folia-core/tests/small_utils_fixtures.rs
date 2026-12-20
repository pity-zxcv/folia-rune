use serde_json::Value;

fn fixture() -> Value {
    serde_json::from_str(include_str!("fixtures/small-utils-fixture.json")).unwrap()
}

#[test]
fn small_utils_match_upstream_fixture() {
    let fixture = fixture();
    let byte_inputs = [
        f64::NAN,
        f64::INFINITY,
        -1.0,
        0.0,
        1.0,
        512.0,
        1023.0,
        1023.995,
        1024.0,
        1536.0,
        1048575.995,
        1048576.0,
        1283456.0,
        1073741824.0,
        1099511627776.0,
    ];
    for (row, input) in fixture["byteSizes"].as_array().unwrap().iter().zip(byte_inputs) {
        assert_eq!(folia_core::format_byte_size(input), row["output"].as_str().unwrap(), "byte input {input}");
    }

    let endpoint_inputs = [
        None,
        None,
        Some(""),
        Some("   "),
        Some("https://api.openai.com/v1"),
        Some(" https://api.openai.com/v1 "),
        Some("http://localhost:11434/v1"),
        Some("https://example.test/a/b?x=1#z"),
        Some("not a url"),
        Some("not a url///"),
        Some("C:\\proxy\\api"),
    ];
    for (row, input) in fixture["endpoints"].as_array().unwrap().iter().zip(endpoint_inputs) {
        assert_eq!(folia_core::open_ai_endpoint_of(input), row["output"].as_str().unwrap(), "endpoint {input:?}");
    }

    let randoms = [0.0, 0.25, 0.5, 0.75, 0.999999, 0.1, 0.9];
    let mut index = 0usize;
    let shuffled = folia_core::shuffled_copy(&[1, 2, 3, 4, 5, 6], || {
        let value = randoms[index % randoms.len()];
        index += 1;
        value
    });
    let expected = fixture["shuffled"].as_array().unwrap().iter().map(|value| value.as_i64().unwrap() as i32).collect::<Vec<_>>();
    assert_eq!(shuffled, expected);
    assert!(folia_core::shuffled_copy::<i32>(&[], || 0.0).is_empty());
    assert_eq!(folia_core::shuffled_copy(&["a"], || 0.9), vec!["a"]);
}
