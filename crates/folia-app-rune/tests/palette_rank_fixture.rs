//! Fixture verification of the palette ranking port: upstream's own
//! rankCommands/commandSearchIndex/fuzzyScore ran under node against a
//! synthetic command set (palette_fixture.cjs, verbatim copies in
//! palette_shim); the rust port must reproduce every case exactly.

use folia_app_rune::palette::{PaletteCommand, PaletteCommandId};
use folia_app_rune::palette_search::rank_commands_upstream;

fn leak(value: &str) -> &'static str {
    Box::leak(value.to_string().into_boxed_str())
}

#[test]
fn ranking_matches_upstream() {
    let raw = include_str!("fixtures/palette_rank_expected.json");
    let json: serde_json::Value = serde_json::from_str(raw).unwrap();

    // Synthetic commands as upstream-shaped PaletteCommands. The rust enum
    // id is irrelevant to scoring — upstream_id is the identity here.
    let commands: Vec<&'static PaletteCommand> = json["commands"]
        .as_array()
        .unwrap()
        .iter()
        .map(|c| {
            let keywords: Vec<&'static str> =
                c["keywords"].as_array().map(|a| a.iter().map(|k| leak(k.as_str().unwrap())).collect()).unwrap_or_default();
            let command = PaletteCommand {
                id: PaletteCommandId::ToggleLoop,
                upstream_id: leak(c["id"].as_str().unwrap()),
                title: leak(c["title"].as_str().unwrap()),
                description: leak(c["description"].as_str().unwrap_or("")),
                keywords: Box::leak(keywords.into_boxed_slice()),
                execute_shortcut: None,
                requires_input: c["requiresInput"].as_bool().unwrap_or(false),
            };
            Box::leak(Box::new(command)) as &'static PaletteCommand
        })
        .collect();

    let mut failures = 0;
    for case in json["cases"].as_array().unwrap() {
        let query = case["query"].as_str().unwrap();
        let recents: Vec<String> =
            case["recents"].as_array().unwrap().iter().map(|r| r.as_str().unwrap().to_string()).collect();
        let freq: std::collections::HashMap<String, f64> = case["freq"]
            .as_object()
            .unwrap()
            .iter()
            .map(|(k, v)| (k.clone(), v.as_f64().unwrap()))
            .collect();

        let actual = rank_commands_upstream(query, &commands, &recents, "en", &freq);
        let expected = case["matches"].as_array().unwrap();

        let actual_ids: Vec<&str> = actual.iter().map(|m| m.command.upstream_id).collect();
        let expected_ids: Vec<&str> = expected.iter().map(|m| m["id"].as_str().unwrap()).collect();
        if actual_ids != expected_ids {
            failures += 1;
            eprintln!("ORDER query={query:?} recents={recents:?} freq={freq:?}\n  upstream: {expected_ids:?}\n  rust:     {actual_ids:?}");
            continue;
        }
        for (m, e) in actual.iter().zip(expected.iter()) {
            let e_score = e["score"].as_f64().unwrap();
            if (m.score - e_score).abs() > 1e-9 {
                failures += 1;
                eprintln!("SCORE query={query:?} id={}: upstream {e_score} rust {}", m.command.upstream_id, m.score);
            }
            if let Some(e_input) = e["input"].as_str() {
                if m.input != e_input {
                    failures += 1;
                    eprintln!("INPUT query={query:?} id={}: upstream {e_input:?} rust {:?}", m.command.upstream_id, m.input);
                }
            }
        }
    }
    assert_eq!(failures, 0, "{failures} ranking mismatches");
}
