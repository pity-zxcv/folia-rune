//! Queue search — upstream queueSearch.ts + queueSearchIndex.ts evaluated
//! over the linear play queue. Scoring and filtering are upstream-exact;
//! the surface rows and batch mutations build on this evaluation.

use crate::palette_syntax::{parse_command_query, ParsedCommandQuery, QUEUE_SYNTAX_SPEC, SyntaxFacetCandidate, SyntaxSuggestion, build_facet_suggestions};

/// The metadata one queue entry carries — upstream reads SongResult through
/// getProviderSongMetadata; local rust tracks are their own metadata.
pub struct QueueSongMeta {
    pub name: String,
    pub artists: Vec<String>,
    pub album: Option<String>,
}

pub struct QueueSearchEntry {
    pub queue_index: usize,
    pub search_text: String,
    /// (kind, normalized label) — upstream's facet list minus the identity
    /// keys, which only matter for grouping suggestions.
    /// (kind, normalized label, original label) — upstream keeps the display
    /// label beside the normalized key; grouping suggestions needs both.
    pub facets: Vec<(String, String, String)>,
    pub song_name: String,
}

fn normalize(value: &str) -> String {
    crate::palette_search::normalize_search_text(value)
}

/// upstream buildQueueSearchIndex: the one-based position number is part of
/// the search corpus — typing `12` finds the twelfth song.
pub fn build_queue_search_index(metas: &[QueueSongMeta]) -> Vec<QueueSearchEntry> {
    metas
        .iter()
        .enumerate()
        .map(|(queue_index, meta)| {
            let mut parts = vec![(queue_index + 1).to_string(), meta.name.clone()];
            parts.extend(meta.artists.iter().cloned());
            if let Some(album) = &meta.album {
                parts.push(album.clone());
            }
            let mut facets: Vec<(String, String, String)> = meta
                .artists
                .iter()
                .map(|a| ("artist".to_string(), normalize(a), a.clone()))
                .collect();
            if let Some(album) = &meta.album {
                facets.push(("album".to_string(), normalize(album), album.clone()));
            }
            QueueSearchEntry {
                queue_index,
                search_text: normalize(&parts.join(" ")),
                facets,
                song_name: meta.name.clone(),
            }
        })
        .collect()
}

pub struct QueueSearchMatch {
    pub queue_index: usize,
    pub score: f64,
    pub reasons: Vec<String>,
}

pub struct QueueSearchEvaluation {
    pub parsed: ParsedCommandQuery,
    pub matches: Vec<QueueSearchMatch>,
    /// Facet completions — upstream's `suggestions` (flag completions are the
    /// palette shell's job upstream; here too they are generated separately).
    pub suggestions: Vec<SyntaxSuggestion>,
    pub eligible_target_indices: Vec<usize>,
    pub skipped_current_count: usize,
    pub has_meaningful_filter: bool,
}

/// `collectFacetCandidates` — the queue index collapsed into one completion
/// candidate per distinct artist/album, weighted by how many queue entries
/// carry it, the current song's own facets surfaced first.
pub fn collect_facet_candidates(
    index: &[QueueSearchEntry],
    current_facets: &[(String, String)],
) -> Vec<SyntaxFacetCandidate> {
    use std::collections::HashMap;
    struct Group {
        kind: String,
        label: String,
        indices: std::collections::HashSet<usize>,
        is_preferred: bool,
    }
    let mut groups: HashMap<String, Group> = HashMap::new();
    for entry in index {
        for (kind, normalized, label) in &entry.facets {
            let key = format!("{kind}:{normalized}");
            let group = groups.entry(key).or_insert_with(|| Group {
                kind: kind.clone(),
                label: label.clone(),
                indices: std::collections::HashSet::new(),
                is_preferred: false,
            });
            group.indices.insert(entry.queue_index);
            group.is_preferred = group.is_preferred
                || current_facets.iter().any(|(current_kind, current_normalized)| {
                    current_kind == kind && current_normalized == normalized
                });
        }
    }
    groups
        .into_values()
        .map(|group| SyntaxFacetCandidate {
            kind: group.kind,
            label: group.label,
            weight: group.indices.len(),
            is_preferred: group.is_preferred,
        })
        .collect()
}

/// upstream evaluateQueueSearch verbatim: facet filter first, then the free
/// text substring against the corpus, score by position.
pub fn evaluate_queue_search(
    index: &[QueueSearchEntry],
    current_queue_index: Option<usize>,
    current_facets: &[(String, String)],
    input: &str,
) -> QueueSearchEvaluation {
    let parsed = parse_command_query(&QUEUE_SYNTAX_SPEC, input);
    // upstream: parsed.facetValue || parsed.facetDraft || '' — first truthy.
    let raw_facet_draft = if !parsed.facet_value.is_empty() {
        parsed.facet_value.clone()
    } else {
        parsed.facet_draft.clone().unwrap_or_default()
    };
    let facet_draft = normalize(&raw_facet_draft);
    let normalized_text = normalize(&parsed.text);

    let mut matches: Vec<QueueSearchMatch> = index
        .iter()
        .filter_map(|entry| {
            let mut reasons: Vec<String> = Vec::new();
            let facet_matches = if parsed.is_bare_facet {
                // A bare `@` means "same artist or album as the current song".
                reasons = entry
                    .facets
                    .iter()
                    .filter(|(kind, normalized, _)| {
                        current_facets.iter().any(|(ck, cn)| ck == kind && cn == normalized)
                    })
                    .map(|(kind, _, _)| kind.clone())
                    .collect();
                reasons.dedup();
                !reasons.is_empty()
            } else if parsed.facet_draft.is_some() {
                let matching: Vec<&(String, String, String)> = entry
                    .facets
                    .iter()
                    .filter(|(kind, label, _original)| {
                        parsed.facet_kind.as_ref().is_none_or(|k| kind == k) && label.contains(&facet_draft)
                    })
                    .collect();
                reasons = matching.iter().map(|(kind, _, _)| kind.clone()).collect();
                reasons.dedup();
                !matching.is_empty()
            } else {
                true
            };

            if !facet_matches || (!normalized_text.is_empty() && !entry.search_text.contains(&normalized_text)) {
                return None;
            }

            let starts_with_text = !normalized_text.is_empty()
                && (normalize(&entry.song_name).starts_with(&normalized_text)
                    || (entry.queue_index + 1).to_string().starts_with(&normalized_text));
            Some(QueueSearchMatch {
                queue_index: entry.queue_index,
                score: (if starts_with_text { 120.0 } else { 100.0 }) - entry.queue_index as f64,
                reasons,
            })
        })
        .collect();
    matches.sort_by(|a, b| b.score.partial_cmp(&a.score).unwrap_or(std::cmp::Ordering::Equal));

    let target_indices: Vec<usize> = matches.iter().map(|m| m.queue_index).collect();
    let eligible: Vec<usize> =
        target_indices.iter().copied().filter(|index| Some(*index) != current_queue_index).collect();

    let suggestions = build_facet_suggestions(&parsed, &collect_facet_candidates(index, current_facets), 6);

    QueueSearchEvaluation {
        skipped_current_count: target_indices.len() - eligible.len(),
        suggestions,
        eligible_target_indices: eligible,
        has_meaningful_filter: !normalized_text.is_empty() || parsed.facet_draft.is_some(),
        parsed,
        matches,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn meta(name: &str, artist: &str, album: &str) -> QueueSongMeta {
        QueueSongMeta {
            name: name.to_string(),
            artists: vec![artist.to_string()],
            album: if album.is_empty() { None } else { Some(album.to_string()) },
        }
    }

    #[test]
    fn position_number_finds_the_row() {
        let metas = vec![meta("alpha", "a1", "x"), meta("beta", "a2", "y"), meta("gamma", "a1", "x")];
        let index = build_queue_search_index(&metas);
        let eval = evaluate_queue_search(&index, None, &[], "3");
        assert!(eval.matches.iter().any(|m| m.queue_index == 2));
    }

    #[test]
    fn facet_draft_filters_by_artist() {
        let metas = vec![meta("alpha", "lia", "x"), meta("beta", "bob", "y")];
        let index = build_queue_search_index(&metas);
        let eval = evaluate_queue_search(&index, None, &[], "@artist:lia");
        assert_eq!(eval.matches.len(), 1);
        assert_eq!(eval.matches[0].queue_index, 0);
    }

    #[test]
    fn free_text_substring() {
        let metas = vec![meta("alpha", "lia", "x"), meta("beta", "bob", "y")];
        let index = build_queue_search_index(&metas);
        let eval = evaluate_queue_search(&index, None, &[], "bet");
        assert_eq!(eval.matches.len(), 1);
        assert_eq!(eval.matches[0].queue_index, 1);
    }

    #[test]
    fn current_index_excluded_from_eligible() {
        let metas = vec![meta("alpha", "lia", "x"), meta("beta", "lia", "y")];
        let index = build_queue_search_index(&metas);
        let eval = evaluate_queue_search(&index, Some(0), &[], "lia");
        assert!(!eval.eligible_target_indices.contains(&0));
        assert!(eval.eligible_target_indices.contains(&1));
        assert_eq!(eval.skipped_current_count, 1);
    }
}
