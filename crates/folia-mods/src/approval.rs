// Digest-bound mod approval persistence. Writing the enabled state is deliberately separate from the native confirmation dialog.

use std::time::SystemTime;

use folia_store::{ModDigestRecord, ModSwitchRecord, ModTrustRecord, ModsSettings, Store, StoreError, iso};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TrustResolution {
    pub enabled: bool,
    /// Files changed after a previous approval; the stale approval has been revoked.
    pub trust_stale: bool,
}

/// File-backed approval records. Every write goes through `folia-store`'s atomic TOML persistence.
pub struct ApprovalStore {
    store: Store,
    settings: ModsSettings,
}

impl ApprovalStore {
    pub fn load(store: Store) -> Self {
        let settings = store.load_or_default::<ModsSettings>();
        Self { store, settings }
    }

    pub fn settings(&self) -> &ModsSettings {
        &self.settings
    }

    pub fn save(&self) -> Result<(), StoreError> {
        self.store.save(&self.settings)
    }

    pub fn trust(&self, mod_id: &str) -> Option<&ModTrustRecord> {
        self.settings.enabled.get(mod_id)
    }

    /// The original trust decision: approval belongs to bytes. A changed digest revokes it immediately,
    /// except for an already-approved development source-tree mod whose approval follows the edit.
    pub fn resolve_trust(
        &mut self,
        mod_id: &str,
        digest: Option<&str>,
        dev_source: bool,
    ) -> Result<TrustResolution, StoreError> {
        let Some(stored) = self.settings.enabled.get(mod_id).cloned() else {
            return Ok(TrustResolution { enabled: false, trust_stale: false });
        };
        if !stored.enabled {
            return Ok(TrustResolution { enabled: false, trust_stale: false });
        }
        if digest.is_some() && stored.digest.as_deref() == digest {
            return Ok(TrustResolution { enabled: true, trust_stale: false });
        }
        if dev_source && digest.is_some() && stored.digest.is_some() {
            self.write_trust(mod_id, true, digest)?;
            return Ok(TrustResolution { enabled: true, trust_stale: false });
        }
        self.write_trust(mod_id, false, None)?;
        Ok(TrustResolution { enabled: false, trust_stale: true })
    }

    /// Called only after the host-owned confirmation path approved these exact bytes.
    pub fn confirm_mod(&mut self, mod_id: &str, digest: &str) -> Result<(), StoreError> {
        self.write_trust(mod_id, true, Some(digest))
    }

    pub fn disable_mod(&mut self, mod_id: &str) -> Result<(), StoreError> {
        self.write_trust(mod_id, false, None)
    }

    fn write_trust(&mut self, mod_id: &str, enabled: bool, digest: Option<&str>) -> Result<(), StoreError> {
        self.settings.enabled.insert(
            mod_id.to_owned(),
            ModTrustRecord {
                enabled,
                digest: if enabled { digest.map(str::to_owned) } else { None },
                confirmed_at: if enabled { Some(iso(SystemTime::now())) } else { None },
            },
        );
        self.save()
    }

    /// Built-in copies are enabled unless the user switched them off; no digest is involved.
    pub fn builtin_enabled(&self, mod_id: &str) -> bool {
        self.settings.builtin.get(mod_id).is_none_or(|record| record.enabled)
    }

    pub fn set_builtin_enabled(&mut self, mod_id: &str, enabled: bool) -> Result<(), StoreError> {
        self.settings
            .builtin
            .insert(mod_id.to_owned(), ModSwitchRecord { enabled, changed_at: Some(iso(SystemTime::now())) });
        self.save()
    }

    pub fn is_override_confirmed(&self, mod_id: &str, digest: Option<&str>) -> bool {
        digest.is_some_and(|digest| self.settings.overrides.get(mod_id).is_some_and(|record| record.digest == digest))
    }

    pub fn write_override(&mut self, mod_id: &str, builtin_id: Option<&str>, digest: Option<&str>) -> Result<(), StoreError> {
        write_digest_record(&mut self.settings.overrides, mod_id, digest);
        self.settings.overridden_builtins.retain(|_, overriding| overriding != mod_id);
        if digest.is_some()
            && let Some(builtin_id) = builtin_id
        {
            self.settings.overridden_builtins.insert(builtin_id.to_owned(), mod_id.to_owned());
        }
        self.save()
    }

    pub fn is_range_override_confirmed(&self, mod_id: &str, digest: Option<&str>) -> bool {
        digest.is_some_and(|digest| {
            self.settings.range_overrides.get(mod_id).is_some_and(|record| record.digest == digest)
        })
    }

    pub fn write_range_override(&mut self, mod_id: &str, digest: Option<&str>) -> Result<(), StoreError> {
        write_digest_record(&mut self.settings.range_overrides, mod_id, digest);
        self.save()
    }

    pub fn source_state(&self, source_id: &str) -> Option<&str> {
        self.settings.source_states.get(source_id).map(String::as_str)
    }

    /// Fresh profiles owe the first-start sources page once. Like upstream, the record is written only
    /// when the profile was judged fresh before anything wrote its stores; an existing profile never gets it.
    pub fn initialize_sources_onboarding(&mut self, fresh_profile: bool) -> Result<(), StoreError> {
        if fresh_profile && self.settings.sources_onboarding.is_none() {
            self.settings.sources_onboarding = Some("pending".to_owned());
            self.save()?;
        }
        Ok(())
    }

    pub fn sources_onboarding_owed(&self) -> bool {
        self.settings.sources_onboarding.as_deref() == Some("pending")
    }

    pub fn complete_sources_onboarding(&mut self) -> Result<(), StoreError> {
        if self.sources_onboarding_owed() {
            self.settings.sources_onboarding = Some("done".to_owned());
            self.save()?;
        }
        Ok(())
    }

    /// Writes exactly one state. Onboarding uses this for its batch and then records the answer once.
    pub fn write_source_state(&mut self, source_id: &str, state: &str) -> Result<(), StoreError> {
        if matches!(state, "enabled" | "matching" | "disabled") {
            self.settings.source_states.insert(source_id.to_owned(), state.to_owned());
        } else {
            self.settings.source_states.remove(source_id);
        }
        self.save()
    }

    /// A switch made while the first-start page is still owed counts as its answer, as upstream does.
    pub fn set_source_state(&mut self, source_id: &str, state: &str) -> Result<(), StoreError> {
        self.write_source_state(source_id, state)?;
        self.complete_sources_onboarding()
    }

    pub fn claim_holder(&self, short_source_id: &str) -> Option<&str> {
        self.settings.source_claims.get(short_source_id).map(String::as_str)
    }

    pub fn set_claim_holder(&mut self, short_source_id: &str, mod_id: &str) -> Result<(), StoreError> {
        self.settings.source_claims.insert(short_source_id.to_owned(), mod_id.to_owned());
        self.save()
    }
}

fn write_digest_record(
    records: &mut std::collections::BTreeMap<String, ModDigestRecord>,
    mod_id: &str,
    digest: Option<&str>,
) {
    if let Some(digest) = digest {
        records.insert(
            mod_id.to_owned(),
            ModDigestRecord { digest: digest.to_owned(), confirmed_at: Some(iso(SystemTime::now())) },
        );
    } else {
        records.remove(mod_id);
    }
}

#[cfg(test)]
mod tests {
    use std::error::Error;
    use std::time::{SystemTime, UNIX_EPOCH};

    use super::*;

    type TestResult = Result<(), Box<dyn Error>>;

    fn store() -> Result<Store, Box<dyn Error>> {
        let unique = SystemTime::now().duration_since(UNIX_EPOCH)?.as_nanos();
        Ok(Store::at(std::env::temp_dir().join(format!("folia-mods-approval-{}-{unique}", std::process::id()))))
    }

    #[test]
    fn approval_is_bound_to_the_digest_and_survives_reload() -> TestResult {
        let backing = store()?;
        let mut approvals = ApprovalStore::load(backing.clone());
        assert!(!approvals.resolve_trust("mod", Some("sha256:a"), false)?.enabled);
        approvals.confirm_mod("mod", "sha256:a")?;
        assert!(approvals.resolve_trust("mod", Some("sha256:a"), false)?.enabled);

        let mut reloaded = ApprovalStore::load(backing.clone());
        assert!(reloaded.resolve_trust("mod", Some("sha256:a"), false)?.enabled);
        let changed = reloaded.resolve_trust("mod", Some("sha256:b"), false)?;
        assert!(!changed.enabled);
        assert!(changed.trust_stale);
        assert!(!reloaded.resolve_trust("mod", Some("sha256:b"), false)?.enabled);
        let _ = std::fs::remove_dir_all(backing.dir());
        Ok(())
    }

    #[test]
    fn development_source_rebinds_but_builtin_and_override_rules_are_distinct() -> TestResult {
        let backing = store()?;
        let mut approvals = ApprovalStore::load(backing.clone());
        approvals.confirm_mod("dev", "sha256:a")?;
        assert!(approvals.resolve_trust("dev", Some("sha256:b"), true)?.enabled);

        assert!(approvals.builtin_enabled("builtin"));
        approvals.set_builtin_enabled("builtin", false)?;
        assert!(!approvals.builtin_enabled("builtin"));

        assert!(!approvals.is_override_confirmed("builtin", Some("sha256:o")));
        approvals.write_override("builtin", Some("builtin"), Some("sha256:o"))?;
        assert!(approvals.is_override_confirmed("builtin", Some("sha256:o")));
        assert!(!approvals.is_override_confirmed("builtin", Some("sha256:p")));
        assert_eq!(approvals.settings().overridden_builtins.get("builtin").map(String::as_str), Some("builtin"));

        approvals.initialize_sources_onboarding(true)?;
        assert!(approvals.sources_onboarding_owed());
        approvals.set_source_state("kugou", "enabled")?;
        assert!(!approvals.sources_onboarding_owed());
        let _ = std::fs::remove_dir_all(backing.dir());
        Ok(())
    }
}
