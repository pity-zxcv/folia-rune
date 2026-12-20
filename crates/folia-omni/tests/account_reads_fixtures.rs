use folia_omni::{
    AccountReads, account_reads_at_home, home_entered_status, should_read_on_window_return, songs_in_play,
};
use serde_json::{Value, json};

fn fixture() -> Value {
    serde_json::from_str(include_str!("fixtures/account-reads-fixture.json")).expect("fixture")
}

#[test]
fn account_reads_match_upstream_hook_fixture() {
    let fixture = fixture();
    let mut account_reads = AccountReads::new();
    let initial_providers = vec![
        json!({"providerId":"netease","requiresAccount":true}),
        json!({"providerId":"qq","requiresAccount":false}),
    ];
    assert_eq!(account_reads.apply_provider_summaries(&initial_providers), vec!["netease".to_owned()]);
    assert!(account_reads_at_home("home", 0));
    assert_eq!(
        home_entered_status("ran out", Some("netease")),
        Some(json!({"type":"error","text":"login.signInRanOut","providerId":"netease"}))
    );
    assert_eq!(fixture[0][1]["reads"], json!([["netease", "start"]]));
    assert_eq!(fixture[0][1]["moments"], json!(["home-entered"]));
    assert_eq!(fixture[0][1]["statuses"], json!([{"type":"error","text":"login.signInRanOut","providerId":"netease"}]));

    let providers = vec![
        json!({"providerId":"netease","requiresAccount":true}),
        json!({"providerId":"qq","requiresAccount":false}),
        json!({"providerId":"kugou","requiresAccount":true}),
    ];
    assert_eq!(account_reads.apply_provider_summaries(&providers), vec!["kugou".to_owned()]);
    assert_eq!(fixture[1][1]["reads"], json!([["netease", "start"], ["kugou", "start"]]));

    assert!(should_read_on_window_return("visible"));
    assert!(!should_read_on_window_return("hidden"));
    assert!(should_read_on_window_return("visible"));
    assert_eq!(fixture[2][1]["moments"], json!(["home-entered", "window-returned"]));
    assert_eq!(fixture[3][1]["moments"], json!(["home-entered", "window-returned"]));
    assert_eq!(fixture[4][1]["moments"], json!(["home-entered", "window-returned", "window-returned"]));

    let first = songs_in_play(Some(&json!({"id":"cur"})), &[json!({"id":"q1"})]);
    let second = songs_in_play(Some(&json!({"id":"cur2"})), &[json!({"id":"q2"})]);
    assert_eq!(
        first.iter().filter_map(|song| song.get("id").and_then(Value::as_str)).collect::<Vec<_>>(),
        vec!["cur", "q1"]
    );
    assert_eq!(
        second.iter().filter_map(|song| song.get("id").and_then(Value::as_str)).collect::<Vec<_>>(),
        vec!["cur2", "q2"]
    );
    assert_eq!(fixture[5][1]["played"], json!([["cur", "q1"], ["cur2", "q2"]]));

    assert!(!account_reads_at_home("settings", 0));
    assert!(!account_reads_at_home("home", 1));
    assert_eq!(fixture[6][1]["momentsAdded"], json!(0));
}
