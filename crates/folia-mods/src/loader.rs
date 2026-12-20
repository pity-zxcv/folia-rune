// The non-executing half of the mod loader: discovery -> trust assessment -> enabled dependency plan.

use std::collections::BTreeMap;

use crate::approval::ApprovalStore;
use crate::dependency::{LoadPlan, resolve_load_plan};
use crate::discovery::{Discovery, ModTier, ModTrust, assess_discovery};
use crate::manifest::{HostRangeClass, Manifest, classify_host_range};
use crate::signature::{SignatureStatus, TrustedKey};
use crate::source_ownership::{BuiltinCopy, CandidateCopy, OwnershipContext, SourceOwnership, resolve_source_ownership};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AlternateCopy {
    pub tier: crate::discovery::ModTier,
    pub version: String,
    pub dir_path: std::path::PathBuf,
    pub signature_status: Option<SignatureStatus>,
    pub reason: Option<String>,
}

/// One row after built-in override substitution. `discovery` is the copy that would execute:
/// for a confirmed override it is the overriding user copy with tier `Override`, while the
/// shadowed or replaced built-in copy remains only as metadata.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PreparedMod {
    pub key: String,
    pub discovery: Discovery,
    pub enabled: bool,
    pub trust_stale: bool,
    pub blocked: Option<String>,
    pub notes: Vec<String>,
    pub shadowed_by: Option<String>,
    pub builtin_id: Option<String>,
    pub alternate: Option<AlternateCopy>,
    pub sources_off: bool,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct LoaderReport {
    /// Dependency resolution over the mods that passed discovery and trust-digest verification.
    pub plan: LoadPlan,
    /// Mods excluded before dependency resolution, with user-presentable reasons.
    pub rejected: BTreeMap<String, Vec<String>>,
    /// Trust facts for ordinary mods. Built-in mods are absent by design: location is their trust tier.
    pub trust: BTreeMap<String, ModTrust>,
    /// Transitional compatibility warnings collected while reading manifests.
    pub warnings: BTreeMap<String, Vec<String>>,
    /// Source ownership resolution for the discovered copies. The non-persisted
    /// planner leaves this empty; the persisted planner fills it before enablement.
    pub ownership: SourceOwnership,
    /// Rows after ownership substitution. Empty for the non-persisted planner.
    pub prepared: BTreeMap<String, PreparedMod>,
}

/// Builds a load plan without executing any mod. `is_enabled` is the caller's enabled/approved decision;
/// this function deliberately does not treat an official signature as approval. Disabled roots are omitted,
/// while disabled dependencies are dependency-resolution failures, matching the original loader contract.
pub fn plan_mod_load<F>(
    discoveries: &BTreeMap<String, Discovery>,
    roots: Option<&[String]>,
    source: &str,
    is_enabled: F,
    keys: &[TrustedKey],
    revoked_digests: &[String],
) -> LoaderReport
where
    F: Fn(&str) -> bool,
{
    let mut report = LoaderReport::default();
    let mut manifests: BTreeMap<String, Manifest> = BTreeMap::new();
    for (key, discovery) in discoveries {
        if !discovery.warnings.is_empty() {
            report.warnings.insert(key.clone(), discovery.warnings.clone());
        }
        if !discovery.usable() {
            if !discovery.validation_errors.is_empty() {
                report.rejected.insert(key.clone(), discovery.validation_errors.clone());
            }
            continue;
        }
        let Some(manifest) = &discovery.manifest else { continue };
        if discovery.tier != ModTier::Builtin {
            match assess_discovery(discovery, keys, revoked_digests) {
                Some(trust) => {
                    if let Err(error) = &trust.trust_digest {
                        report
                            .rejected
                            .entry(key.clone())
                            .or_default()
                            .push(format!("mod content is unverifiable: {error}"));
                        continue;
                    }
                    report.trust.insert(manifest.id.clone(), trust);
                }
                None => {
                    report.rejected.entry(key.clone()).or_default().push("mod content is unverifiable".to_owned());
                    continue;
                }
            }
        }
        manifests.insert(manifest.id.clone(), manifest.clone());
    }

    let enabled_roots: Vec<String> = match roots {
        Some(roots) => roots.iter().filter(|id| manifests.contains_key(*id) && is_enabled(id)).cloned().collect(),
        None => manifests.keys().filter(|id| is_enabled(id)).cloned().collect(),
    };
    report.plan = resolve_load_plan(&manifests, Some(&enabled_roots), source, is_enabled);
    report
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ModSystemGate {
    pub mod_system_enabled: bool,
    pub community_enabled: bool,
}

/// The real enablement decision over persisted approvals. Ordinary mods run only when the stored approval
/// still matches their current trust digest; repo-tier development mods keep the original rebind exemption.
/// Community-off admits only verified official source mods from user/resources folders. This still executes nothing.
pub fn plan_persisted_mod_load(
    discoveries: &BTreeMap<String, Discovery>,
    approvals: &mut ApprovalStore,
    gate: ModSystemGate,
    host_version: &str,
    roots: Option<&[String]>,
    source: &str,
    keys: &[TrustedKey],
    revoked_digests: &[String],
) -> Result<LoaderReport, folia_store::StoreError> {
    plan_persisted_mod_load_with_builtins(
        discoveries,
        &BTreeMap::new(),
        approvals,
        gate,
        host_version,
        roots,
        source,
        keys,
        revoked_digests,
    )
}

/// The persisted planner with built-in copies read apart, as upstream `readBuiltinManifests` does:
/// a user copy with a built-in id is an override candidate rather than a duplicate.
pub fn plan_persisted_mod_load_with_builtins(
    discoveries: &BTreeMap<String, Discovery>,
    builtin_discoveries: &BTreeMap<String, Discovery>,
    approvals: &mut ApprovalStore,
    gate: ModSystemGate,
    host_version: &str,
    roots: Option<&[String]>,
    source: &str,
    keys: &[TrustedKey],
    revoked_digests: &[String],
) -> Result<LoaderReport, folia_store::StoreError> {
    if !gate.mod_system_enabled {
        return Ok(LoaderReport::default());
    }

    struct CandidateFact {
        key: String,
        digest: Option<String>,
        signature_status: SignatureStatus,
        enabled: bool,
        trust_stale: bool,
        community_blocked: bool,
    }

    let mut builtins = BTreeMap::new();
    let mut builtin_copy_discoveries = BTreeMap::new();
    let mut candidate_discoveries = BTreeMap::new();
    let mut ownership_candidates = Vec::new();
    let mut facts = BTreeMap::new();
    for discovery in builtin_discoveries.values().chain(discoveries.values()).filter(|discovery| discovery.usable()) {
        let Some(manifest) = &discovery.manifest else { continue };
        if discovery.tier == ModTier::Builtin {
            builtins.insert(manifest.id.clone(), BuiltinCopy { manifest: manifest.clone() });
            builtin_copy_discoveries.insert(manifest.id.clone(), discovery.clone());
            continue;
        }
        candidate_discoveries.insert(manifest.id.clone(), discovery.clone());
        let trust = assess_discovery(discovery, keys, revoked_digests);
        let digest = trust.as_ref().and_then(|trust| trust.trust_digest.as_ref().ok()).map(|digest| digest.to_owned());
        let resolution = approvals.resolve_trust(&manifest.id, digest.as_deref(), discovery.tier == ModTier::Repo)?;
        let signature_status = trust.as_ref().map(|trust| trust.signature.status).unwrap_or(SignatureStatus::Unsigned);
        let community_gated = matches!(discovery.tier, ModTier::User | ModTier::Resources);
        let official_source = signature_status == SignatureStatus::Verified && manifest.is_source_mod();
        let community_blocked = community_gated && !gate.community_enabled && !official_source;
        facts.insert(
            manifest.id.clone(),
            CandidateFact {
                key: discovery.key.clone(),
                digest: digest.clone(),
                signature_status,
                enabled: resolution.enabled,
                trust_stale: resolution.trust_stale,
                community_blocked,
            },
        );
        if !community_blocked {
            ownership_candidates.push((
                manifest.id.clone(),
                CandidateCopy {
                    manifest: manifest.clone(),
                    digest,
                    signature_status,
                    enabled: resolution.enabled,
                },
            ));
        }
    }

    let table_rows = crate::trusted_rows_by_mod();
    let source_rows = crate::trusted_rows_by_source();
    let override_confirmations = approvals
        .settings()
        .overrides
        .iter()
        .map(|(mod_id, record)| (mod_id.clone(), record.digest.clone()))
        .collect::<BTreeMap<_, _>>();
    let claim_records = approvals.settings().source_claims.clone();
    let bundled = crate::builtin_source_ids().into_iter().map(str::to_owned).collect::<Vec<_>>();
    let ownership = resolve_source_ownership(
        &builtins,
        &ownership_candidates,
        &bundled,
        &OwnershipContext {
            host_version,
            table_rows: &table_rows,
            source_rows: &source_rows,
            override_confirmations: &override_confirmations,
            claim_records: &claim_records,
        },
    );
    for (short_id, holder) in &ownership.claim_holders {
        if approvals.claim_holder(short_id) != Some(holder.as_str()) {
            approvals.set_claim_holder(short_id, holder)?;
        }
    }

    let source_states_of = |manifest: &Manifest, tier: ModTier| -> Vec<&str> {
        if let Some(resolved) = ownership.sources.get(&manifest.id) {
            return resolved
                .iter()
                .map(|source| {
                    let stored = approvals
                        .source_state(&source.source_id)
                        .filter(|state| matches!(*state, "enabled" | "matching" | "disabled"));
                    crate::source_state_or_default(stored, source.off_by_default)
                })
                .collect::<Vec<_>>();
        }
        manifest
            .sources
            .as_ref()
            .map(|sources| {
                sources
                    .iter()
                    .map(|source| {
                        let host_id = crate::default_source_host_id(tier, manifest, &source.id);
                        let stored = approvals
                            .source_state(&host_id)
                            .filter(|state| matches!(*state, "enabled" | "matching" | "disabled"));
                        crate::source_state_or_default(stored, source.off_by_default == Some(true))
                    })
                    .collect::<Vec<_>>()
            })
            .unwrap_or_default()
    };
    let sources_off = |manifest: &Manifest, tier: ModTier| {
        manifest.sources.as_ref().is_some_and(|sources| !sources.is_empty())
            && crate::source_mode_of(&source_states_of(manifest, tier)) == crate::SourceMode::Off
    };
    let refusal_text = |refusal: &crate::source_ownership::OwnershipRefusal| {
        refusal
            .detail
            .as_ref()
            .map(|detail| format!("{}:{detail}", refusal.reason))
            .unwrap_or_else(|| refusal.reason.clone())
    };

    let mut prepared = BTreeMap::new();
    for (mod_id, builtin_discovery) in &builtin_copy_discoveries {
        let Some(builtin_manifest) = builtin_discovery.manifest.as_ref() else { continue };
        let overriding = ownership.overrides.get(mod_id);
        if overriding == Some(mod_id) {
            if let Some(candidate) = candidate_discoveries.get(mod_id) {
                let mut discovery = candidate.clone();
                discovery.tier = ModTier::Override;
                prepared.insert(
                    mod_id.clone(),
                    PreparedMod {
                        key: mod_id.clone(),
                        sources_off: sources_off(&discovery.manifest.clone().unwrap(), ModTier::Override),
                        discovery,
                        enabled: approvals.builtin_enabled(mod_id),
                        trust_stale: false,
                        blocked: None,
                        notes: ownership.notes.get(mod_id).cloned().unwrap_or_default(),
                        shadowed_by: None,
                        builtin_id: Some(mod_id.clone()),
                        alternate: Some(AlternateCopy {
                            tier: ModTier::Builtin,
                            version: builtin_manifest.version.clone(),
                            dir_path: builtin_discovery.dir_path.clone(),
                            signature_status: None,
                            reason: None,
                        }),
                    },
                );
                continue;
            }
        }
        let same_id_candidate = candidate_discoveries.get(mod_id);
        let shadowed_by = overriding.filter(|overriding| *overriding != mod_id).cloned();
        prepared.insert(
            mod_id.clone(),
            PreparedMod {
                key: mod_id.clone(),
                discovery: builtin_discovery.clone(),
                enabled: approvals.builtin_enabled(mod_id),
                trust_stale: false,
                blocked: None,
                notes: ownership.notes.get(mod_id).cloned().unwrap_or_default(),
                shadowed_by,
                builtin_id: Some(mod_id.clone()),
                alternate: same_id_candidate.map(|candidate| {
                    let fact = facts.get(mod_id);
                    AlternateCopy {
                        tier: candidate.tier,
                        version: candidate.manifest.as_ref().map(|manifest| manifest.version.clone()).unwrap_or_default(),
                        dir_path: candidate.dir_path.clone(),
                        signature_status: fact.map(|fact| fact.signature_status),
                        reason: ownership.refused.get(mod_id).map(|refusal| refusal.reason.clone()),
                    }
                }),
                sources_off: sources_off(builtin_manifest, ModTier::Builtin),
            },
        );
    }
    for (mod_id, candidate) in &candidate_discoveries {
        if builtin_copy_discoveries.contains_key(mod_id) {
            continue;
        }
        let Some(manifest) = candidate.manifest.as_ref() else { continue };
        let fact = facts.get(mod_id);
        let overriding = ownership.overrides.iter().find(|(_, by)| *by == mod_id).map(|(builtin, _)| builtin.clone());
        let mut discovery = candidate.clone();
        if overriding.is_some() {
            discovery.tier = ModTier::Override;
        }
        let blocked = if fact.is_some_and(|fact| fact.community_blocked) {
            Some("community-off".to_owned())
        } else {
            ownership.refused.get(mod_id).map(|refusal| refusal_text(refusal))
        };
        prepared.insert(
            mod_id.clone(),
            PreparedMod {
                key: discovery.key.clone(),
                sources_off: sources_off(manifest, discovery.tier),
                discovery,
                enabled: overriding
                    .as_ref()
                    .map(|builtin_id| approvals.builtin_enabled(builtin_id))
                    .unwrap_or_else(|| fact.is_some_and(|fact| fact.enabled)),
                trust_stale: if overriding.is_some() { false } else { fact.is_some_and(|fact| fact.trust_stale) },
                blocked,
                notes: ownership.notes.get(mod_id).cloned().unwrap_or_default(),
                shadowed_by: None,
                builtin_id: overriding,
                alternate: None,
            },
        );
    }

    let mut enabled = BTreeMap::new();
    let mut community_blocked = Vec::new();
    let mut host_range_blocked = Vec::new();
    let mut ownership_blocked = Vec::new();
    let mut prepared_discoveries = BTreeMap::new();
    let awaiting_sources_answer = approvals.sources_onboarding_owed();
    for (mod_id, entry) in &prepared {
        prepared_discoveries.insert(mod_id.clone(), entry.discovery.clone());
        let Some(manifest) = entry.discovery.manifest.as_ref() else { continue };
        let fact = facts.get(&manifest.id);
        let mut is_enabled = entry.enabled && entry.blocked.is_none() && entry.shadowed_by.is_none() && !entry.sources_off;
        if awaiting_sources_answer && manifest.sources.as_ref().is_some_and(|sources| !sources.is_empty()) {
            is_enabled = false;
        }
        if entry.blocked.as_deref() == Some("community-off") {
            community_blocked.push((entry.key.clone(), manifest.id.clone()));
        } else if entry.blocked.is_some() {
            ownership_blocked.push((entry.key.clone(), entry.blocked.clone().unwrap_or_default()));
        }
        if entry.discovery.tier != ModTier::Builtin
            && let Some(range) = manifest.folia.as_deref()
        {
            let range_state = classify_host_range(host_version, range);
            if range_state != HostRangeClass::Ok {
                let overridden = range_state == HostRangeClass::Expired
                    && fact.is_some_and(|fact| {
                        approvals.is_range_override_confirmed(&manifest.id, fact.digest.as_deref())
                    });
                if !overridden {
                    is_enabled = false;
                    let error = if range_state == HostRangeClass::Expired { "host-range-expired" } else { "host-version-mismatch" };
                    host_range_blocked.push((entry.key.clone(), error.to_owned()));
                }
            }
        }
        enabled.insert(manifest.id.clone(), is_enabled);
    }
    let mut report = plan_mod_load(
        &prepared_discoveries,
        roots,
        source,
        |mod_id| enabled.get(mod_id).copied().unwrap_or(false),
        keys,
        revoked_digests,
    );
    report.ownership = ownership;
    report.prepared = prepared;
    for (key, _) in community_blocked {
        report.rejected.entry(key).or_default().push("community-off".to_owned());
    }
    for (key, error) in host_range_blocked {
        report.rejected.entry(key).or_default().push(error);
    }
    for (key, error) in ownership_blocked {
        report.rejected.entry(key).or_default().push(error);
    }
    Ok(report)
}

#[cfg(test)]
mod tests {
    use std::error::Error;
    use std::fs;
    use std::path::{Path, PathBuf};
    use std::time::{SystemTime, UNIX_EPOCH};

    use super::*;
    use crate::approval::ApprovalStore;
    use crate::digest::compute_trust_digest;
    use crate::discovery::{ModTier, ScanDirectory, discover_mods};
    use crate::signature::builtin_trusted_keys;

    type TestResult = Result<(), Box<dyn Error>>;

    fn write_mod(root: &Path, folder: &str, id: &str, depends: &str) -> Result<(), Box<dyn Error>> {
        let dir = root.join(folder);
        fs::create_dir_all(&dir)?;
        let depends_json = if depends.is_empty() { "[]".to_owned() } else { format!(r#"["{depends}"]"#) };
        fs::write(
            dir.join("mod.json"),
            format!(
                r#"{{"folium":1,"id":"{id}","name":"{id}","version":"1.0.0","client":"client.mjs","depends":{depends_json}}}"#
            ),
        )?;
        fs::write(dir.join("client.mjs"), "export {};\n")?;
        Ok(())
    }

    #[test]
    fn plans_valid_unsigned_mods_and_rejects_broken_ones() -> TestResult {
        let unique = SystemTime::now().duration_since(UNIX_EPOCH)?.as_nanos();
        let root: PathBuf = std::env::temp_dir().join(format!("folia-mods-loader-{}-{unique}", std::process::id()));
        write_mod(&root, "base", "base", "")?;
        write_mod(&root, "feature", "feature", "base")?;
        fs::create_dir_all(root.join("broken"))?;
        fs::write(root.join("broken/mod.json"), "not json")?;

        let discoveries = discover_mods(&[ScanDirectory::new(&root, ModTier::User)]);
        let report = plan_mod_load(&discoveries, None, "test", |_| true, builtin_trusted_keys(), &[]);
        assert_eq!(report.plan.order, vec!["base", "feature"]);
        assert!(report.plan.failures.is_empty());
        assert!(report.rejected.contains_key("broken"));
        assert_eq!(report.trust.len(), 2);

        let disabled = plan_mod_load(&discoveries, None, "test", |id| id != "base", builtin_trusted_keys(), &[]);
        assert_eq!(disabled.plan.order, Vec::<String>::new());
        assert!(disabled.plan.failures.contains_key("feature"));
        let _ = fs::remove_dir_all(root);
        Ok(())
    }
    #[test]
    fn owed_sources_onboarding_holds_source_mods_until_answered() -> TestResult {
        let unique = SystemTime::now().duration_since(UNIX_EPOCH)?.as_nanos();
        let root: PathBuf = std::env::temp_dir().join(format!("folia-mods-onboarding-{}-{unique}", std::process::id()));
        let dir = root.join("source");
        fs::create_dir_all(&dir)?;
        fs::write(
            dir.join("mod.json"),
            r#"{"folium":2,"id":"source","name":"source","version":"1.0.0","client":"client.mjs","sources":[{"id":"main","name":"Main","requires":["search@1"]}]}"#,
        )?;
        fs::write(dir.join("client.mjs"), "export {};\n")?;
        let discoveries = discover_mods(&[ScanDirectory::new(&root, ModTier::User)]);
        let backing = folia_store::Store::at(root.join("config"));
        let mut approvals = ApprovalStore::load(backing);
        approvals.initialize_sources_onboarding(true)?;
        let digest = compute_trust_digest(&dir)?;
        approvals.confirm_mod("source", &digest)?;
        let gate = ModSystemGate { mod_system_enabled: true, community_enabled: true };

        let owed = plan_persisted_mod_load(&discoveries, &mut approvals, gate, "0.8.4", None, "test", builtin_trusted_keys(), &[])?;
        assert!(owed.plan.order.is_empty());
        assert!(approvals.sources_onboarding_owed());

        approvals.complete_sources_onboarding()?;
        let answered = plan_persisted_mod_load(&discoveries, &mut approvals, gate, "0.8.4", None, "test", builtin_trusted_keys(), &[])?;
        assert_eq!(answered.plan.order, vec!["source"]);
        let _ = fs::remove_dir_all(root);
        Ok(())
    }

    #[test]
    fn persisted_approval_controls_loading_and_content_changes_revoke_it() -> TestResult {
        let unique = SystemTime::now().duration_since(UNIX_EPOCH)?.as_nanos();
        let root: PathBuf = std::env::temp_dir().join(format!("folia-mods-persisted-{}-{unique}", std::process::id()));
        write_mod(&root, "base", "base", "")?;
        write_mod(&root, "feature", "feature", "base")?;
        let discoveries = discover_mods(&[ScanDirectory::new(&root, ModTier::User)]);
        let backing = folia_store::Store::at(root.join("config"));
        let mut approvals = ApprovalStore::load(backing);
        let gate = ModSystemGate { mod_system_enabled: true, community_enabled: true };

        let unapproved =
            plan_persisted_mod_load(&discoveries, &mut approvals, gate, "0.8.4", None, "test", builtin_trusted_keys(), &[])?;
        assert!(unapproved.plan.order.is_empty());
        for id in ["base", "feature"] {
            let discovery = discoveries.get(id).ok_or("discovery missing")?;
            approvals.confirm_mod(id, &compute_trust_digest(&discovery.dir_path)?)?;
        }
        let approved =
            plan_persisted_mod_load(&discoveries, &mut approvals, gate, "0.8.4", None, "test", builtin_trusted_keys(), &[])?;
        assert_eq!(approved.plan.order, vec!["base", "feature"]);

        fs::write(
            root.join("base/client.mjs"),
            "export const changed = true;
",
        )?;
        let changed =
            plan_persisted_mod_load(&discoveries, &mut approvals, gate, "0.8.4", None, "test", builtin_trusted_keys(), &[])?;
        assert!(changed.plan.order.is_empty());
        assert!(changed.plan.failures.contains_key("feature"));
        let _ = fs::remove_dir_all(root);
        Ok(())
    }

    #[test]
    fn host_ranges_block_unless_an_expired_range_digest_is_confirmed() -> TestResult {
        let unique = SystemTime::now().duration_since(UNIX_EPOCH)?.as_nanos();
        let root: PathBuf = std::env::temp_dir().join(format!("folia-mods-range-{}-{unique}", std::process::id()));
        let dir = root.join("ranged");
        fs::create_dir_all(&dir)?;
        fs::write(
            dir.join("mod.json"),
            r#"{"folium":1,"id":"ranged","name":"ranged","version":"1.0.0","client":"client.mjs","folia":"<0.8.0","depends":[]}"#,
        )?;
        fs::write(dir.join("client.mjs"), "export {};\n")?;
        let discoveries = discover_mods(&[ScanDirectory::new(&root, ModTier::User)]);
        let backing = folia_store::Store::at(root.join("config"));
        let mut approvals = ApprovalStore::load(backing);
        let discovery = discoveries.get("ranged").ok_or("discovery missing")?;
        let digest = compute_trust_digest(&discovery.dir_path)?;
        approvals.confirm_mod("ranged", &digest)?;
        let gate = ModSystemGate { mod_system_enabled: true, community_enabled: true };

        let blocked = plan_persisted_mod_load(&discoveries, &mut approvals, gate, "0.8.4", None, "test", builtin_trusted_keys(), &[])?;
        assert!(blocked.plan.order.is_empty());
        assert!(blocked.rejected.values().flatten().any(|reason| reason == "host-range-expired"));

        approvals.write_range_override("ranged", Some(&digest))?;
        let allowed = plan_persisted_mod_load(&discoveries, &mut approvals, gate, "0.8.4", None, "test", builtin_trusted_keys(), &[])?;
        assert_eq!(allowed.plan.order, vec!["ranged"]);

        approvals.write_range_override("ranged", None)?;
        fs::write(
            dir.join("mod.json"),
            r#"{"folium":1,"id":"ranged","name":"ranged","version":"1.0.0","client":"client.mjs","folia":">=0.9.0","depends":[]}"#,
        )?;
        let discoveries = discover_mods(&[ScanDirectory::new(&root, ModTier::User)]);
        let discovery = discoveries.get("ranged").ok_or("discovery missing")?;
        let digest = compute_trust_digest(&discovery.dir_path)?;
        approvals.confirm_mod("ranged", &digest)?;
        approvals.write_range_override("ranged", Some(&digest))?;
        let mismatch = plan_persisted_mod_load(&discoveries, &mut approvals, gate, "0.8.4", None, "test", builtin_trusted_keys(), &[])?;
        assert!(mismatch.plan.order.is_empty());
        assert!(mismatch.rejected.values().flatten().any(|reason| reason == "host-version-mismatch"));
        assert!(!mismatch.rejected.values().flatten().any(|reason| reason == "host-range-expired"));
        let _ = fs::remove_dir_all(root);
        Ok(())
    }

    #[test]
    fn source_mode_off_blocks_the_mod_and_matching_keeps_it() -> TestResult {
        let unique = SystemTime::now().duration_since(UNIX_EPOCH)?.as_nanos();
        let root: PathBuf = std::env::temp_dir().join(format!("folia-mods-source-state-{}-{unique}", std::process::id()));
        let dir = root.join("sourceful");
        fs::create_dir_all(&dir)?;
        fs::write(
            dir.join("mod.json"),
            r#"{"folium":2,"id":"sourceful","name":"sourceful","version":"1.0.0","client":"client.mjs","sources":[{"id":"main","name":"Main","requires":["search@1"]},{"id":"seed","name":"Seed","requires":["search@1"],"offByDefault":true}],"depends":[]}"#,
        )?;
        fs::write(dir.join("client.mjs"), "export {};\n")?;
        let discoveries = discover_mods(&[ScanDirectory::new(&root, ModTier::User)]);
        let backing = folia_store::Store::at(root.join("config"));
        let mut approvals = ApprovalStore::load(backing);
        let discovery = discoveries.get("sourceful").ok_or("discovery missing")?;
        approvals.confirm_mod("sourceful", &compute_trust_digest(&discovery.dir_path)?)?;
        let gate = ModSystemGate { mod_system_enabled: true, community_enabled: true };

        let main = "folium.sourceful.main";
        let seed = "folium.sourceful.seed";
        let first = plan_persisted_mod_load(&discoveries, &mut approvals, gate, "0.8.4", None, "test", builtin_trusted_keys(), &[])?;
        assert_eq!(first.plan.order, vec!["sourceful"]);

        approvals.set_source_state(main, "disabled")?;
        approvals.set_source_state(seed, "disabled")?;
        // Both sources are now off; a third-party manifest's offByDefault is not
        // ownership-resolved as a default (that field belongs to built-in copies upstream).
        let blocked = plan_persisted_mod_load(&discoveries, &mut approvals, gate, "0.8.4", None, "test", builtin_trusted_keys(), &[])?;
        assert!(blocked.plan.order.is_empty());

        approvals.set_source_state(seed, "matching")?;
        let matching = plan_persisted_mod_load(&discoveries, &mut approvals, gate, "0.8.4", None, "test", builtin_trusted_keys(), &[])?;
        assert_eq!(matching.plan.order, vec!["sourceful"]);
        let _ = fs::remove_dir_all(root);
        Ok(())
    }

    #[test]
    fn ownership_resolves_a_confirmed_takeover_to_the_short_source_id() -> TestResult {
        let unique = SystemTime::now().duration_since(UNIX_EPOCH)?.as_nanos();
        let root: PathBuf = std::env::temp_dir().join(format!("folia-mods-takeover-{}-{unique}", std::process::id()));
        let dir = root.join("replacement");
        fs::create_dir_all(&dir)?;
        fs::write(
            dir.join("mod.json"),
            r#"{"folium":2,"id":"replacement","name":"replacement","version":"1.0.0","client":"client.mjs","sources":[{"id":"main","name":"Main","requires":["search@1"],"claims":{"id":"netease","storeKeys":[],"partitions":[],"userDataDirs":[]}}],"depends":[]}"#,
        )?;
        fs::write(dir.join("client.mjs"), "export {};\n")?;
        let discoveries = discover_mods(&[ScanDirectory::new(&root, ModTier::User)]);
        let backing = folia_store::Store::at(root.join("config"));
        let mut approvals = ApprovalStore::load(backing);
        let discovery = discoveries.get("replacement").ok_or("discovery missing")?;
        approvals.confirm_mod("replacement", &compute_trust_digest(&discovery.dir_path)?)?;
        approvals.set_claim_holder("netease", "replacement")?;
        let gate = ModSystemGate { mod_system_enabled: true, community_enabled: true };

        let held = plan_persisted_mod_load(&discoveries, &mut approvals, gate, "0.8.4", None, "test", builtin_trusted_keys(), &[])?;
        assert_eq!(held.plan.order, vec!["replacement"]);
        assert_eq!(held.ownership.claim_holders.get("netease"), Some(&"replacement".to_owned()));
        assert_eq!(held.ownership.sources["replacement"][0].source_id, "netease");
        assert!(held.ownership.sources["replacement"][0].takeover);

        approvals.set_source_state("netease", "disabled")?;
        let off = plan_persisted_mod_load(&discoveries, &mut approvals, gate, "0.8.4", None, "test", builtin_trusted_keys(), &[])?;
        assert!(off.plan.order.is_empty());
        let _ = fs::remove_dir_all(root);
        Ok(())
    }

    #[test]
    fn community_gate_blocks_unsigned_user_mods() -> TestResult {
        let unique = SystemTime::now().duration_since(UNIX_EPOCH)?.as_nanos();
        let root: PathBuf = std::env::temp_dir().join(format!("folia-mods-community-{}-{unique}", std::process::id()));
        write_mod(&root, "base", "base", "")?;
        let discoveries = discover_mods(&[ScanDirectory::new(&root, ModTier::User)]);
        let backing = folia_store::Store::at(root.join("config"));
        let mut approvals = ApprovalStore::load(backing);
        let discovery = discoveries.get("base").ok_or("discovery missing")?;
        approvals.confirm_mod("base", &compute_trust_digest(&discovery.dir_path)?)?;
        let gate = ModSystemGate { mod_system_enabled: true, community_enabled: false };
        let report =
            plan_persisted_mod_load(&discoveries, &mut approvals, gate, "0.8.4", None, "test", builtin_trusted_keys(), &[])?;
        assert!(report.plan.order.is_empty());
        assert!(report.rejected.values().flatten().any(|reason| reason == "community-off"));
        let _ = fs::remove_dir_all(root);
        Ok(())
    }
    fn copy_dir(source: &Path, target: &Path) -> Result<(), Box<dyn Error>> {
        for entry in walkdir::WalkDir::new(source) {
            let entry = entry?;
            let relative = entry.path().strip_prefix(source)?;
            let destination = target.join(relative);
            if entry.file_type().is_dir() {
                fs::create_dir_all(destination)?;
            } else if entry.file_type().is_file() {
                if let Some(parent) = destination.parent() {
                    fs::create_dir_all(parent)?;
                }
                fs::copy(entry.path(), destination)?;
            }
        }
        Ok(())
    }

    #[test]
    fn confirmed_same_id_override_substitutes_the_builtin_copy() -> TestResult {
        let unique = SystemTime::now().duration_since(UNIX_EPOCH)?.as_nanos();
        let root: PathBuf = std::env::temp_dir().join(format!("folia-mods-override-{}-{unique}", std::process::id()));
        let user_root = root.join("user");
        let builtin_root = root.join("builtin");
        let mod_id = "more-progress-buttons";
        let builtin_dir = builtin_root.join(mod_id);
        fs::create_dir_all(&builtin_dir)?;
        fs::write(
            builtin_dir.join("mod.json"),
            r#"{"folium":1,"id":"more-progress-buttons","name":"built-in copy","version":"0.9.0","client":"client.mjs","depends":[]}"#,
        )?;
        fs::write(builtin_dir.join("client.mjs"), "export const builtin = true;
")?;
        copy_dir(&Path::new(env!("CARGO_MANIFEST_DIR")).join("fixtures").join(mod_id), &user_root.join(mod_id))?;

        let discoveries = discover_mods(&[ScanDirectory::new(&user_root, ModTier::User)]);
        let builtin_discoveries = discover_mods(&[ScanDirectory::new(&builtin_root, ModTier::Builtin)]);
        let backing = folia_store::Store::at(root.join("config"));
        let mut approvals = ApprovalStore::load(backing);
        let digest = compute_trust_digest(&user_root.join(mod_id))?;
        let gate = ModSystemGate { mod_system_enabled: true, community_enabled: true };

        let unconfirmed = plan_persisted_mod_load_with_builtins(
            &discoveries,
            &builtin_discoveries,
            &mut approvals,
            gate,
            "0.8.4",
            None,
            "test",
            builtin_trusted_keys(),
            &[],
        )?;
        let builtin_row = unconfirmed.prepared.get(mod_id).ok_or("built-in row missing")?;
        assert_eq!(builtin_row.discovery.tier, ModTier::Builtin);
        assert_eq!(builtin_row.discovery.dir_path, builtin_dir);
        assert_eq!(unconfirmed.ownership.pending_override.get(mod_id), Some(&mod_id.to_owned()));
        assert_eq!(builtin_row.alternate.as_ref().and_then(|alternate| alternate.reason.as_deref()), Some("override-unconfirmed"));

        approvals.write_override(mod_id, Some(mod_id), Some(&digest))?;
        let confirmed = plan_persisted_mod_load_with_builtins(
            &discoveries,
            &builtin_discoveries,
            &mut approvals,
            gate,
            "0.8.4",
            None,
            "test",
            builtin_trusted_keys(),
            &[],
        )?;
        let override_row = confirmed.prepared.get(mod_id).ok_or("override row missing")?;
        assert_eq!(confirmed.ownership.overrides.get(mod_id), Some(&mod_id.to_owned()));
        assert_eq!(override_row.discovery.tier, ModTier::Override);
        assert_eq!(override_row.discovery.dir_path, user_root.join(mod_id));
        assert_eq!(override_row.discovery.manifest.as_ref().map(|manifest| manifest.version.as_str()), Some("1.0.0"));
        assert_eq!(override_row.alternate.as_ref().map(|alternate| alternate.version.as_str()), Some("0.9.0"));
        assert_eq!(confirmed.plan.order, vec![mod_id.to_owned()]);
        assert!(confirmed.plan.failures.is_empty());
        let _ = fs::remove_dir_all(root);
        Ok(())
    }


}
