// Folium mod trust persistence: enablement is bound to the exact content digest the user approved.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::Domain;

/// One ordinary mod's digest-bound approval. Absent means never approved; `enabled: false` means off.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct ModTrustRecord {
    pub enabled: bool,
    pub digest: Option<String>,
    pub confirmed_at: Option<String>,
}

/// A built-in mod's plain switch. No record means enabled; it is not bound to a digest because the installation vouches for it.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct ModSwitchRecord {
    pub enabled: bool,
    pub changed_at: Option<String>,
}

/// A one-copy confirmation keyed by content digest: a built-in override, or permission to try an expired host range.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct ModDigestRecord {
    pub digest: String,
    pub confirmed_at: Option<String>,
}

/// Persisted Folium mod trust. The maps replace the original flat per-mod store keys without changing their semantics.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct ModsSettings {
    /// Ordinary folder mods: digest-bound enablement.
    pub enabled: BTreeMap<String, ModTrustRecord>,
    /// Built-in mod switches, enabled unless explicitly false.
    pub builtin: BTreeMap<String, ModSwitchRecord>,
    /// Confirmed signed newer copies that may replace a built-in mod.
    pub overrides: BTreeMap<String, ModDigestRecord>,
    /// Built-in mod id -> user mod id whose confirmed copy replaces it. Upstream keeps this
    /// besides the digest approval because the pre-window built-in-only pass must not start a
    /// replaced copy before user mods are read.
    pub overridden_builtins: BTreeMap<String, String>,
    /// Digest-bound permission to try mods whose `folia` range has expired.
    pub range_overrides: BTreeMap<String, ModDigestRecord>,
    /// Short source id -> mod id that the user's takeover confirmation made its holder.
    pub source_claims: BTreeMap<String, String>,
    /// Resolved source id -> enabled/matching/disabled. Absent means enabled,
    /// except a manifest source marked offByDefault.
    pub source_states: BTreeMap<String, String>,
    /// `pending` while a fresh profile still owes the first-start sources answer; `done` once
    /// answered (including implicitly by switching any one source). Absent means an existing profile.
    pub sources_onboarding: Option<String>,
}

impl Domain for ModsSettings {
    const FILE: &'static str = "mods.toml";
    const SCHEMA_VERSION: u32 = 1;
}
