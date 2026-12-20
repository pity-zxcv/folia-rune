// Folium 2 source ownership: overrides, takeovers, short ids and the legacy data each resolved source may inherit.

use std::collections::BTreeMap;
use std::collections::BTreeSet;

use crate::manifest::{Manifest, satisfies_host_range};
use crate::signature::SignatureStatus;

pub fn third_party_source_id(mod_id: &str, local_id: &str) -> String {
    format!("folium.{mod_id}.{local_id}")
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct TrustedSourceRow {
    pub sources: Vec<String>,
    pub store_keys: Vec<String>,
    pub partitions: Vec<String>,
    pub user_data_dirs: Vec<String>,
    pub native: Vec<String>,
    pub legacy_cache_dirs: Vec<String>,
    pub retired: bool,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SourceLegacy {
    pub store_keys: Vec<String>,
    pub partitions: Vec<String>,
    pub user_data_dirs: Vec<String>,
    pub native: Vec<String>,
    pub own_native: Vec<String>,
    pub cache_dirs: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BuiltinCopy {
    pub manifest: Manifest,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CandidateCopy {
    pub manifest: Manifest,
    pub digest: Option<String>,
    pub signature_status: SignatureStatus,
    pub enabled: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResolvedSource {
    pub local_id: String,
    pub source_id: String,
    pub legacy: Option<SourceLegacy>,
    pub takeover: bool,
    pub keep_for_matching: bool,
    pub off_by_default: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OwnershipRefusal {
    pub reason: String,
    pub detail: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SourceOwnership {
    pub overrides: BTreeMap<String, String>,
    pub refused: BTreeMap<String, OwnershipRefusal>,
    pub pending_override: BTreeMap<String, String>,
    pub sources: BTreeMap<String, Vec<ResolvedSource>>,
    pub notes: BTreeMap<String, Vec<String>>,
    pub broken_install: Vec<String>,
    pub claim_holders: BTreeMap<String, String>,
}

pub struct OwnershipContext<'a> {
    pub host_version: &'a str,
    /// Trusted table row by built-in mod id.
    pub table_rows: &'a BTreeMap<String, TrustedSourceRow>,
    /// Trusted table row by carried short source id.
    pub source_rows: &'a BTreeMap<String, TrustedSourceRow>,
    /// mod id -> approved digest of its override copy.
    pub override_confirmations: &'a BTreeMap<String, String>,
    /// short source id -> mod id whose confirmation made it the takeover holder.
    pub claim_records: &'a BTreeMap<String, String>,
}

fn parse_semver(version: &str) -> Option<(u32, u32, u32)> {
    let mut parts = version.split('.');
    let major = parts.next()?.parse().ok()?;
    let minor = parts.next()?.parse().ok()?;
    let patch = parts.next()?.parse().ok()?;
    if parts.next().is_none() { Some((major, minor, patch)) } else { None }
}

fn newer(candidate: &str, existing: &str) -> bool {
    match (parse_semver(candidate), parse_semver(existing)) {
        (Some(candidate), Some(existing)) => candidate > existing,
        _ => false,
    }
}

fn legacy_of_row(row: &TrustedSourceRow) -> SourceLegacy {
    SourceLegacy {
        store_keys: row.store_keys.clone(),
        partitions: row.partitions.clone(),
        user_data_dirs: row.user_data_dirs.clone(),
        native: row.native.clone(),
        own_native: Vec::new(),
        cache_dirs: row.legacy_cache_dirs.clone(),
    }
}

fn legacy_of_claims(
    manifest: &Manifest,
    claims: &crate::manifest::SourceClaims,
    row: Option<&TrustedSourceRow>,
) -> SourceLegacy {
    SourceLegacy {
        store_keys: claims.store_keys.clone(),
        partitions: claims.partitions.clone(),
        user_data_dirs: claims.user_data_dirs.clone(),
        native: Vec::new(),
        own_native: row
            .map(|row| row.native.iter().filter(|name| manifest.native.contains(name)).cloned().collect())
            .unwrap_or_default(),
        cache_dirs: claims.legacy_cache_dirs.clone(),
    }
}

/// Why a user copy may not replace a built-in copy, or `None` when it may.
pub fn override_refusal(
    builtin: &BuiltinCopy,
    candidate: &CandidateCopy,
    host_version: &str,
    override_confirmed: bool,
) -> Option<&'static str> {
    if candidate.signature_status != SignatureStatus::Verified {
        return Some("override-not-verified");
    }
    if !newer(&candidate.manifest.version, &builtin.manifest.version) {
        return Some("override-not-newer");
    }
    if candidate.manifest.folia.as_deref().is_some_and(|range| !satisfies_host_range(host_version, range)) {
        return Some("override-host-range");
    }
    if !override_confirmed {
        return Some("override-unconfirmed");
    }
    None
}

/// A takeover claim may only reach data the trusted row for the claimed source itself names.
pub fn claim_refusal(
    claims: &crate::manifest::SourceClaims,
    row: Option<&TrustedSourceRow>,
    signature_status: Option<SignatureStatus>,
) -> Option<&'static str> {
    let Some(row) = row else { return Some("claim-unknown-source") };
    let within = |list: &[String], allowed: &[String]| list.iter().all(|item| allowed.contains(item));
    if !within(&claims.store_keys, &row.store_keys)
        || !within(&claims.partitions, &row.partitions)
        || !within(&claims.user_data_dirs, &row.user_data_dirs)
        || !within(&claims.legacy_cache_dirs, &row.legacy_cache_dirs)
    {
        return Some("claim-outside-row");
    }
    if row.retired && signature_status != Some(SignatureStatus::Verified) {
        return Some("claim-not-official");
    }
    None
}

/// Pure port of the ownership decision. Candidates must already be valid manifest copies in scan order.
pub fn resolve_source_ownership(
    builtins: &BTreeMap<String, BuiltinCopy>,
    candidates: &[(String, CandidateCopy)],
    bundled: &[String],
    context: &OwnershipContext<'_>,
) -> SourceOwnership {
    let bundled_ids: BTreeSet<&str> = bundled.iter().map(String::as_str).collect();
    let mut result = SourceOwnership::default();
    let mut builtin_of_short_id = BTreeMap::new();
    for (mod_id, builtin) in builtins {
        if let Some(row) = context.table_rows.get(mod_id) {
            for entry in builtin.manifest.sources.as_deref().unwrap_or(&[]) {
                if row.sources.contains(&entry.id) {
                    builtin_of_short_id.entry(entry.id.clone()).or_insert_with(|| mod_id.clone());
                }
            }
        }
    }
    result.broken_install = bundled
        .iter()
        .filter(|id| bundled_ids.contains(id.as_str()) && !builtin_of_short_id.contains_key(*id))
        .map(|id| id.clone())
        .collect();

    let note = |result: &mut SourceOwnership, mod_id: &str, reason: &str| {
        result.notes.entry(mod_id.to_owned()).or_default().push(reason.to_owned());
    };
    let refuse = |result: &mut SourceOwnership, mod_id: &str, reason: &str, detail: Option<String>| {
        result
            .refused
            .entry(mod_id.to_owned())
            .or_insert_with(|| OwnershipRefusal { reason: reason.to_owned(), detail });
    };

    // Same-id override candidates first.
    for (mod_id, candidate) in candidates {
        let Some(builtin) = builtins.get(mod_id) else { continue };
        let confirmed =
            candidate.digest.as_ref().is_some_and(|digest| context.override_confirmations.get(mod_id) == Some(digest));
        match override_refusal(builtin, candidate, context.host_version, confirmed) {
            None => {
                result.overrides.entry(mod_id.clone()).or_insert_with(|| mod_id.clone());
            }
            Some(reason) => {
                if reason == "override-unconfirmed" {
                    result.pending_override.insert(mod_id.clone(), mod_id.clone());
                }
                refuse(&mut result, mod_id, reason, Some(mod_id.clone()));
            }
        }
    }

    // Claims against carried sources follow the override rule; absent sources are takeovers.
    let mut takeover_candidates: BTreeMap<String, Vec<String>> = BTreeMap::new();
    let mut claimed_override = BTreeMap::new();
    for (mod_id, candidate) in candidates {
        if builtins.contains_key(mod_id) {
            continue;
        }
        for entry in candidate.manifest.sources.as_deref().unwrap_or(&[]) {
            let Some(claims) = &entry.claims else { continue };
            let short_id = &claims.id;
            if bundled_ids.contains(short_id.as_str()) {
                let Some(builtin_id) = builtin_of_short_id.get(short_id) else {
                    refuse(&mut result, mod_id, "bundled-source-missing", Some(short_id.clone()));
                    continue;
                };
                let Some(builtin) = builtins.get(builtin_id) else { continue };
                let confirmed = candidate
                    .digest
                    .as_ref()
                    .is_some_and(|digest| context.override_confirmations.get(mod_id) == Some(digest));
                match override_refusal(builtin, candidate, context.host_version, confirmed) {
                    None => {
                        if !result.overrides.contains_key(builtin_id) {
                            result.overrides.insert(builtin_id.clone(), mod_id.clone());
                            claimed_override.insert(mod_id.clone(), builtin_id.clone());
                        } else {
                            let superseded_by = result.overrides.get(builtin_id).cloned();
                            refuse(&mut result, mod_id, "override-superseded", superseded_by);
                        }
                    }
                    Some(reason) => {
                        if reason == "override-unconfirmed" {
                            result.pending_override.insert(mod_id.clone(), builtin_id.clone());
                        }
                        refuse(&mut result, mod_id, reason, Some(builtin_id.clone()));
                    }
                }
                continue;
            }
            if candidate.signature_status == SignatureStatus::Invalid {
                note(&mut result, mod_id, "claim-signature-invalid");
                continue;
            }
            if let Some(reason) = claim_refusal(claims, context.source_rows.get(short_id), Some(candidate.signature_status)) {
                note(&mut result, mod_id, reason);
                continue;
            }
            takeover_candidates.entry(short_id.clone()).or_default().push(mod_id.clone());
        }
    }

    // One claimant holds one short id: only the claimant whose confirmation is on record.
    let candidate_enabled = |mod_id: &str| {
        candidates
            .iter()
            .find(|(candidate_id, _)| candidate_id == mod_id)
            .is_some_and(|(_, candidate)| candidate.enabled)
    };
    let mut unheld: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for (short_id, mod_ids) in takeover_candidates {
        let live: Vec<String> = mod_ids.into_iter().filter(|mod_id| !result.refused.contains_key(mod_id)).collect();
        let recorded = context.claim_records.get(&short_id);
        let holder = recorded.filter(|recorded| live.contains(*recorded)).cloned();
        if let Some(holder) = holder {
            result.claim_holders.insert(short_id.clone(), holder.clone());
            for mod_id in live.iter().filter(|mod_id| *mod_id != &holder) {
                refuse(&mut result, mod_id, "claim-taken", Some(holder.clone()));
            }
        } else {
            for mod_id in live.iter().filter(|mod_id| candidate_enabled(mod_id)) {
                note(&mut result, mod_id, "claim-unconfirmed");
            }
            unheld.insert(short_id, live.into_iter().filter(|mod_id| !candidate_enabled(mod_id)).collect());
        }
    }

    let describe = |mod_id: &str,
                    manifest: &Manifest,
                    row: Option<&TrustedSourceRow>,
                    keep_for_matching: bool,
                    claims_as_legacy: bool,
                    claim_override_row: Option<&TrustedSourceRow>,
                    result: &SourceOwnership,
                    unheld: &BTreeMap<String, Vec<String>>| {
        manifest
            .sources
            .as_deref()
            .unwrap_or(&[])
            .iter()
            .map(|entry| {
                if row.is_some_and(|row| row.sources.contains(&entry.id)) {
                    return ResolvedSource {
                        local_id: entry.id.clone(),
                        source_id: entry.id.clone(),
                        legacy: row.map(legacy_of_row),
                        takeover: false,
                        keep_for_matching: keep_for_matching && entry.keep_for_matching == Some(true),
                        off_by_default: keep_for_matching && entry.off_by_default == Some(true),
                    };
                }
                if entry
                    .claims
                    .as_ref()
                    .is_some_and(|claims| claim_override_row.is_some_and(|row| row.sources.contains(&claims.id)))
                    && let (Some(claims), Some(row)) = (&entry.claims, claim_override_row)
                {
                    return ResolvedSource {
                        local_id: entry.id.clone(),
                        source_id: claims.id.clone(),
                        legacy: Some(legacy_of_row(row)),
                        takeover: false,
                        keep_for_matching: keep_for_matching && entry.keep_for_matching == Some(true),
                        off_by_default: keep_for_matching && entry.off_by_default == Some(true),
                    };
                }
                let claims_it = entry.claims.as_ref().is_some_and(|claims| {
                    result.claim_holders.get(&claims.id) == Some(&mod_id.to_owned())
                        || unheld.get(&claims.id).is_some_and(|ids| ids.iter().any(|id| id == mod_id))
                });
                if claims_as_legacy
                    && claims_it
                    && let Some(claims) = &entry.claims
                {
                    return ResolvedSource {
                        local_id: entry.id.clone(),
                        source_id: claims.id.clone(),
                        legacy: Some(legacy_of_claims(manifest, claims, context.source_rows.get(&claims.id))),
                        takeover: true,
                        keep_for_matching: false,
                        off_by_default: false,
                    };
                }
                ResolvedSource {
                    local_id: entry.id.clone(),
                    source_id: third_party_source_id(mod_id, &entry.id),
                    legacy: None,
                    takeover: false,
                    keep_for_matching: false,
                    off_by_default: false,
                }
            })
            .collect::<Vec<_>>()
    };

    for (mod_id, builtin) in builtins {
        if builtin.manifest.sources.as_ref().is_some_and(|sources| !sources.is_empty()) {
            result.sources.insert(
                mod_id.clone(),
                describe(
                    mod_id,
                    &builtin.manifest,
                    context.table_rows.get(mod_id),
                    true,
                    false,
                    None,
                    &result,
                    &unheld,
                ),
            );
        }
    }
    for (mod_id, candidate) in candidates {
        if candidate.manifest.sources.as_ref().is_none_or(|sources| sources.is_empty()) {
            continue;
        }
        let replaced_same_id = result.overrides.get(mod_id) == Some(mod_id);
        if builtins.contains_key(mod_id) && !replaced_same_id {
            continue;
        }
        let claim_builtin = claimed_override.get(mod_id);
        result.sources.insert(
            mod_id.clone(),
            describe(
                mod_id,
                &candidate.manifest,
                if replaced_same_id { context.table_rows.get(mod_id) } else { None },
                replaced_same_id || claim_builtin.is_some(),
                true,
                claim_builtin.and_then(|builtin_id| context.table_rows.get(builtin_id)),
                &result,
                &unheld,
            ),
        );
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::manifest::{SourceClaims, SourceDeclaration};

    fn source(id: &str, claims: Option<SourceClaims>) -> SourceDeclaration {
        SourceDeclaration { id: id.to_owned(), claims, ..SourceDeclaration::default() }
    }

    fn manifest(id: &str, version: &str, sources: Vec<SourceDeclaration>) -> Manifest {
        Manifest {
            folium: 2,
            id: id.to_owned(),
            name: id.to_owned(),
            version: version.to_owned(),
            client: Some("client.mjs".to_owned()),
            sources: Some(sources),
            ..Manifest::default()
        }
    }

    fn candidate(
        id: &str,
        version: &str,
        status: SignatureStatus,
        enabled: bool,
        sources: Vec<SourceDeclaration>,
    ) -> CandidateCopy {
        CandidateCopy {
            manifest: manifest(id, version, sources),
            digest: Some(format!("digest-{id}")),
            signature_status: status,
            enabled,
        }
    }

    fn row(id: &str) -> TrustedSourceRow {
        TrustedSourceRow {
            sources: vec![id.to_owned()],
            store_keys: vec!["token".to_owned()],
            ..TrustedSourceRow::default()
        }
    }

    #[test]
    fn third_party_ids_are_namespaced_and_claims_stay_inside_the_trusted_row() {
        assert_eq!(third_party_source_id("mod", "main"), "folium.mod.main");
        let mut claims = SourceClaims { id: "netease".to_owned(), ..SourceClaims::default() };
        let row = row("netease");
        assert_eq!(claim_refusal(&claims, Some(&row), None), None);
        claims.store_keys.push("other".to_owned());
        assert_eq!(claim_refusal(&claims, Some(&row), None), Some("claim-outside-row"));
    }

    #[test]
    fn unsigned_or_unconfirmed_user_copies_do_not_override_builtins() {
        let builtin = BuiltinCopy { manifest: manifest("core", "1.0.0", vec![source("netease", None)]) };
        let mut candidate = candidate("core", "1.1.0", SignatureStatus::Unsigned, true, vec![source("netease", None)]);
        assert_eq!(override_refusal(&builtin, &candidate, "1.0.0", true), Some("override-not-verified"));
        candidate.signature_status = SignatureStatus::Verified;
        assert_eq!(override_refusal(&builtin, &candidate, "1.0.0", false), Some("override-unconfirmed"));
        assert_eq!(override_refusal(&builtin, &candidate, "1.0.0", true), None);
    }

    #[test]
    fn takeover_holder_uses_the_short_id_and_loser_is_refused() {
        let claims = SourceClaims { id: "netease".to_owned(), ..SourceClaims::default() };
        let one =
            candidate("one", "1.0.0", SignatureStatus::Unsigned, true, vec![source("mine", Some(claims.clone()))]);
        let two = candidate("two", "1.0.0", SignatureStatus::Unsigned, false, vec![source("mine", Some(claims))]);
        let candidates = vec![("one".to_owned(), one), ("two".to_owned(), two)];
        let table_rows = BTreeMap::new();
        let source_rows = BTreeMap::from([("netease".to_owned(), row("netease"))]);
        let confirmations = BTreeMap::new();
        let claims_record = BTreeMap::from([("netease".to_owned(), "one".to_owned())]);
        let result = resolve_source_ownership(
            &BTreeMap::new(),
            &candidates,
            &[],
            &OwnershipContext {
                host_version: "1.0.0",
                table_rows: &table_rows,
                source_rows: &source_rows,
                override_confirmations: &confirmations,
                claim_records: &claims_record,
            },
        );
        assert_eq!(result.claim_holders.get("netease"), Some(&"one".to_owned()));
        assert_eq!(result.refused.get("two").map(|refusal| refusal.reason.as_str()), Some("claim-taken"));
        assert_eq!(result.sources["one"][0].source_id, "netease");
        assert!(result.sources["one"][0].takeover);
    }
}
