//! syntax/suggest.ts + format.ts fixture comparison: flag and facet
//! completion generation against upstream executing in node.

use folia_app_rune::palette_syntax::{
    SyntaxFacetCandidate, build_facet_suggestions, build_flag_suggestions, format_command_query,
    parse_command_query, QUEUE_SYNTAX_SPEC,
};
use serde_json::Value;

fn candidates() -> Vec<SyntaxFacetCandidate> {
    [
        ("artist", "Lia", 3, true),
        ("artist", "Bob Dylan", 5, false),
        ("artist", "liane", 2, false),
        ("album", "Xenon", 4, true),
        ("album", "Yellow", 1, false),
        ("album", "xeno paradox", 2, false),
    ]
    .into_iter()
    .map(|(kind, label, weight, preferred)| SyntaxFacetCandidate {
        kind: kind.to_string(),
        label: label.to_string(),
        weight,
        is_preferred: preferred,
    })
    .collect()
}

fn fixture() -> Value {
    serde_json::from_str(include_str!("fixtures/suggest.json")).expect("fixture json")
}

#[test]
fn suggestions_zero_diff() {
    let fixture = fixture();
    let candidates = candidates();
    for case in fixture["cases"].as_array().unwrap() {
        let input = case["input"].as_str().unwrap();
        let parsed = parse_command_query(&QUEUE_SYNTAX_SPEC, input);

        let flags = build_flag_suggestions(&QUEUE_SYNTAX_SPEC, &parsed);
        let expected_flags = case["flags"].as_array().unwrap();
        assert_eq!(flags.len(), expected_flags.len(), "flag count for '{input}'");
        for (got, want) in flags.iter().zip(expected_flags.iter()) {
            assert_eq!(got.id, want["id"].as_str().unwrap(), "flag id for '{input}'");
            assert_eq!(got.replacement, want["replacement"].as_str().unwrap(), "flag replacement for '{input}'");
        }

        let facets = build_facet_suggestions(&parsed, &candidates, 6);
        let expected_facets = case["facets"].as_array().unwrap();
        assert_eq!(facets.len(), expected_facets.len(), "facet count for '{input}': rust {:?} vs upstream {:?}",
            facets.iter().map(|s| &s.id).collect::<Vec<_>>(),
            expected_facets.iter().map(|s| s["id"].as_str()).collect::<Vec<_>>());
        for (got, want) in facets.iter().zip(expected_facets.iter()) {
            assert_eq!(got.id, want["id"].as_str().unwrap(), "facet id for '{input}'");
            assert_eq!(got.replacement, want["replacement"].as_str().unwrap(), "facet replacement for '{input}'");
            assert_eq!(got.count.unwrap() as u64, want["count"].as_u64().unwrap(), "facet count field for '{input}'");
            assert_eq!(got.is_preferred, want["isPreferred"].as_bool().unwrap(), "facet preferred for '{input}'");
        }
    }
}

#[test]
fn format_roundtrip_zero_diff() {
    let fixture = fixture();
    for case in fixture["formats"].as_array().unwrap() {
        let input = &case["in"];
        let result = format_command_query(
            input["flag"].as_str(),
            input["facetKind"].as_str(),
            input["facetValue"].as_str().unwrap_or(""),
            input["text"].as_str().unwrap_or(""),
        );
        assert_eq!(result, case["out"].as_str().unwrap(), "format for {input}");
    }
}
