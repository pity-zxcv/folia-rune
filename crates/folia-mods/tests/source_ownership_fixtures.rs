use std::collections::BTreeMap;

use folia_mods::{
    BuiltinCopy, CandidateCopy, Manifest, OwnershipContext, ResolvedSource, SignatureStatus, SourceClaims, SourceDeclaration,
    SourceLegacy, SourceOwnership, builtin_mod_of_source, builtin_source_ids, builtin_source_row, resolve_source_ownership,
    trusted_rows_by_mod, trusted_rows_by_source,
};
use serde_json::{Value, json};

fn text(value: &str) -> folia_mods::LocalizedText {
    folia_mods::LocalizedText::Text(value.to_owned())
}

fn manifest(id: &str, sources: Vec<SourceDeclaration>, version: &str) -> Manifest {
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

fn row_claims(short_id: &str) -> SourceClaims {
    let row = builtin_source_row(builtin_mod_of_source(short_id).unwrap()).unwrap();
    SourceClaims {
        id: short_id.to_owned(),
        store_keys: row.store_keys.iter().map(|value| (*value).to_owned()).collect(),
        partitions: row.partitions.iter().map(|value| (*value).to_owned()).collect(),
        user_data_dirs: row.user_data_dirs.iter().map(|value| (*value).to_owned()).collect(),
        legacy_cache_dirs: Vec::new(),
    }
}

fn source_entry(id: &str, name: &str, claims: Option<SourceClaims>) -> SourceDeclaration {
    SourceDeclaration { id: id.to_owned(), name: Some(text(name)), claims, ..SourceDeclaration::default() }
}

fn builtin(id: &str) -> (String, BuiltinCopy) {
    let source_id = builtin_source_row(id).and_then(|row| row.sources.first()).copied().unwrap_or(id);
    (id.to_owned(), BuiltinCopy { manifest: manifest(id, vec![source_entry(source_id, id, None)], "1.0.0") })
}

fn candidate(id: &str, status: SignatureStatus, enabled: bool, claims: Option<&str>, sources: Option<Vec<SourceDeclaration>>) -> (String, CandidateCopy) {
    let entries = sources.unwrap_or_else(|| {
        let local = if claims.is_some() {
            "main".to_owned()
        } else {
            builtin_source_row(id).and_then(|row| row.sources.first()).copied().unwrap_or("main").to_owned()
        };
        vec![source_entry(&local, id, claims.map(row_claims))]
    });
    (
        id.to_owned(),
        CandidateCopy {
            manifest: manifest(id, entries, "2.0.0"),
            digest: Some(format!("sha256:{id}")),
            signature_status: status,
            enabled,
        },
    )
}

fn legacy_json(legacy: &SourceLegacy, takeover: bool) -> Value {
    let mut value = json!({
        "storeKeys": legacy.store_keys,
        "partitions": legacy.partitions,
        "userDataDirs": legacy.user_data_dirs,
        "native": legacy.native,
    });
    if takeover {
        value["ownNative"] = json!(legacy.own_native);
    }
    if !legacy.cache_dirs.is_empty() {
        value["cacheDirs"] = json!(legacy.cache_dirs);
    }
    value
}

fn source_json(source: &ResolvedSource) -> Value {
    json!({
        "localId": source.local_id,
        "sourceId": source.source_id,
        "legacy": source.legacy.as_ref().map(|legacy| legacy_json(legacy, source.takeover)).unwrap_or(Value::Null),
        "takeover": source.takeover,
        "keepForMatching": source.keep_for_matching,
        "offByDefault": source.off_by_default,
    })
}

fn object(map: &BTreeMap<String, String>) -> Value {
    map.iter().map(|(key, value)| (key.clone(), json!(value))).collect()
}

fn ownership_json(result: &SourceOwnership) -> Value {
    json!({
        "overrides": object(&result.overrides),
        "refused": result.refused.iter().map(|(key, refusal)| (key.clone(), json!({"reason": refusal.reason, "detail": refusal.detail}))).collect::<serde_json::Map<_, _>>(),
        "pendingOverride": object(&result.pending_override),
        "sources": result.sources.iter().map(|(key, sources)| (key.clone(), json!(sources.iter().map(source_json).collect::<Vec<_>>()))).collect::<serde_json::Map<_, _>>(),
        "notes": result.notes.iter().map(|(key, notes)| (key.clone(), json!(notes))).collect::<serde_json::Map<_, _>>(),
        "brokenInstall": result.broken_install,
        "claimHolders": object(&result.claim_holders),
    })
}

fn resolve(
    builtins: &[(String, BuiltinCopy)],
    candidates: &[(String, CandidateCopy)],
    bundled: &[&str],
    confirmed: &[&str],
    claims: &[(&str, &str)],
) -> SourceOwnership {
    let builtins = builtins.iter().cloned().collect::<BTreeMap<_, _>>();
    let table_rows = trusted_rows_by_mod();
    let source_rows = trusted_rows_by_source();
    let confirmations = candidates
        .iter()
        .filter(|(id, candidate)| confirmed.contains(&id.as_str()))
        .filter_map(|(id, candidate)| candidate.digest.clone().map(|digest| (id.clone(), digest)))
        .collect();
    let claim_records = claims.iter().map(|(source, holder)| ((*source).to_owned(), (*holder).to_owned())).collect();
    resolve_source_ownership(
        &builtins,
        candidates,
        &bundled.iter().map(|id| (*id).to_owned()).collect::<Vec<_>>(),
        &OwnershipContext {
            host_version: "0.8.0",
            table_rows: &table_rows,
            source_rows: &source_rows,
            override_confirmations: &confirmations,
            claim_records: &claim_records,
        },
    )
}

fn carried() -> Vec<(String, BuiltinCopy)> {
    builtin_source_ids().iter().map(|id| builtin(builtin_mod_of_source(id).unwrap())).collect()
}

fn archived(status: SignatureStatus) -> (String, CandidateCopy) {
    candidate(
        "qishui",
        status,
        true,
        None,
        Some(vec![source_entry("qishui", "Qishui", Some(row_claims("qishui")))]),
    )
}

#[test]
fn ownership_matches_upstream_fixture() {
    let fixture: Value = serde_json::from_str(include_str!("fixtures/source-ownership-fixture.json")).unwrap();
    let all_carried = builtin_source_ids();
    let carried = carried();
    let cases: Vec<(&str, SourceOwnership)> = vec![
        ("overrideConfirmed", resolve(&[builtin("qq")], &[candidate("qq", SignatureStatus::Verified, true, None, None)], &all_carried, &["qq"], &[])),
        ("overrideUnconfirmed", resolve(&[builtin("qq")], &[candidate("qq", SignatureStatus::Verified, true, None, None)], &all_carried, &[], &[])),
        (
            "externalTakeoverHeld",
            resolve(&carried, &[candidate("folium-netease", SignatureStatus::Unsigned, true, Some("netease"), None)], &all_carried, &[], &[("netease", "folium-netease")]),
        ),
        ("externalTakeoverUnconfirmed", resolve(&carried, &[candidate("folium-netease", SignatureStatus::Unsigned, true, Some("netease"), None)], &all_carried, &[], &[])),
        ("retiredVerifiedHeld", resolve(&carried, &[archived(SignatureStatus::Verified)], &all_carried, &[], &[("qishui", "qishui")])),
        ("retiredUnsigned", resolve(&carried, &[archived(SignatureStatus::Unsigned)], &all_carried, &[], &[("qishui", "qishui")])),
        ("invalidSignature", resolve(&[], &[candidate("qq-community", SignatureStatus::Invalid, true, Some("qq"), None)], &[], &[], &[])),
        (
            "claimOutside",
            resolve(
                &[],
                &[candidate(
                    "greedy",
                    SignatureStatus::Unsigned,
                    true,
                    None,
                    Some(vec![source_entry(
                        "main",
                        "x",
                        Some(SourceClaims {
                            store_keys: vec!["KUGOU_API_SESSION_V2".to_owned(), "QQ_API_AUTH_SESSION_V1".to_owned()],
                            ..row_claims("kugou")
                        }),
                    )]),
                )],
                &[],
                &[],
                &[],
            ),
        ),
        (
            "claimTaken",
            resolve(
                &[],
                &[
                    candidate("aaa", SignatureStatus::Unsigned, true, Some("qq"), None),
                    candidate("bbb", SignatureStatus::Unsigned, true, Some("qq"), None),
                ],
                &[],
                &[],
                &[("qq", "bbb")],
            ),
        ),
        ("bundledMissing", resolve(&[], &[candidate("qq-community", SignatureStatus::Verified, true, Some("qq"), None)], &["qq"], &["qq-community"], &[])),
        ("carriedOverride", resolve(&[builtin("qq")], &[candidate("qq-community", SignatureStatus::Verified, true, Some("qq"), None)], &["qq"], &["qq-community"], &[])),
    ];
    for (name, result) in cases {
        assert_eq!(ownership_json(&result), fixture[name], "{name}");
    }
}
