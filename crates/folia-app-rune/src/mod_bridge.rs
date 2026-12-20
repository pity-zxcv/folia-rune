use crate::mod_host::ModHostCommand;
use crate::state::{AppState, NavSurface};
use folia_core::{Repeat, Track};
use folia_player::PlayerState;
use std::collections::BTreeMap;

const SNAPSHOT_POSITION_MS: u64 = 100;

#[derive(Clone, PartialEq)]
pub(crate) struct ModSnapshotKey {
    state: PlayerState,
    position: u64,
    duration: u64,
    current: Option<String>,
    queue_revision: u64,
    queue_len: usize,
    queue_current: Option<usize>,
    queue_is_fm: bool,
    volume: u32,
    muted: bool,
    repeat: Repeat,
    liked: bool,
    lyrics: u64,
    settings_revision: u64,
    equalizer: folia_core::EqualizerSettings,
    equalizer_writable: bool,
    theme: Option<folia_core::Theme>,
    daylight: bool,
    theme_override: Option<crate::mod_host::ModThemeOverrideSnapshot>,
    theme_writable: bool,
    mod_names: BTreeMap<String, String>,
}

impl ModSnapshotKey {
    fn queue_length(&self) -> usize {
        // The key itself only needs identity; the shell publishes the exact
        // length through this helper filled by mod_snapshot_key.
        self.queue_len
    }
}

fn lyrics_key(lyrics: Option<&folia_core::Lyrics>) -> u64 {
    use std::hash::{Hash, Hasher};
    let Some(lyrics) = lyrics else { return 0 };
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    lyrics.lines.len().hash(&mut hasher);
    for line in &lyrics.lines {
        line.start.to_bits().hash(&mut hasher);
        line.end.to_bits().hash(&mut hasher);
        line.text.hash(&mut hasher);
        line.translation.hash(&mut hasher);
        line.romanization.hash(&mut hasher);
    }
    hasher.finish()
}

fn same_track(track: &Track, other: &Track) -> bool {
    match (&track.online, &other.online) {
        (Some(one), Some(two)) => one.provider == two.provider && one.id == two.id,
        (Some(_), _) | (_, Some(_)) => false,
        _ => (track.id != 0 && track.id == other.id) || (!track.path.as_os_str().is_empty() && track.path == other.path),
    }
}

impl AppState {
    fn sync_online_source_states(&self) {
        if let Some(host) = self.online.as_ref() {
            host.omni().set_source_states(self.source_states.clone());
        }
    }

    /// Reload persisted mod approvals when their store file changes; the
    /// supervisor itself rate-limits the fingerprint stat to its poll cadence.
    pub(crate) fn pump_mod_runtime(&mut self, now_ms: u64) {
        // Upstream answers an owed but empty page with nothing: an installation carrying no
        // built-in source must not hold third-party source mods back forever.
        let empty_answer_owed = self.mods.as_ref().is_some_and(|mods| mods.snapshot().sources_onboarding_owed)
            && crate::sources_onboarding_ui::onboarding_rows(self).is_empty();
        if empty_answer_owed {
            self.answer_sources_onboarding(&[]);
        }
        self.seed_mod_command_inputs();
        let gate = folia_mods::ModSystemGate {
            mod_system_enabled: self.settings.desktop.mod_system_enabled,
            community_enabled: self.settings.desktop.mod_community_enabled,
        };
        let omni = self.online.as_ref().map(|host| host.omni());
        if let Some(mods) = self.mods.as_mut() {
            // Install completion is event-driven and must not wait for the
            // cheap approval-file fingerprint cadence below.
            mods.pump_install(omni, gate);
            mods.sync_provider_updates(omni);
        }
        if now_ms.saturating_sub(self.mod_runtime_poll_ms) < 5_000 {
            return;
        }
        self.mod_runtime_poll_ms = now_ms;
        self.sync_online_source_states();
        if let Some(mods) = self.mods.as_mut()
            && mods.approvals_changed()
        {
            self.source_states = folia_mods::ApprovalStore::load(self.settings.store.clone()).settings().source_states.clone();
            mods.reload(omni, gate);
        }
    }

    /// Replan runtimes after a live gate change.
    pub(crate) fn reload_mod_runtime(&mut self) {
        let gate = folia_mods::ModSystemGate {
            mod_system_enabled: self.settings.desktop.mod_system_enabled,
            community_enabled: self.settings.desktop.mod_community_enabled,
        };
        let omni = self.online.as_ref().map(|host| host.omni());
        if let Some(mods) = self.mods.as_mut() {
            mods.reload(omni, gate);
        }
    }

    fn seed_mod_command_inputs(&mut self) {
        let commands = self.mods.as_ref().map(|mods| mods.snapshot().commands.clone()).unwrap_or_default();
        for command in commands {
            let stored = self.mod_command_values.get(&command.id).cloned().unwrap_or_default();
            for param in &command.params {
                let type_ = param.get("type").and_then(serde_json::Value::as_str).unwrap_or_default();
                if type_ != "text" && type_ != "color" {
                    continue;
                }
                let Some(key) = param.get("key").and_then(serde_json::Value::as_str) else { continue };
                let edit_key = format!("{}:{key}", command.token);
                if self.mod_command_text_edits.contains_key(&edit_key) {
                    continue;
                }
                let initial = stored
                    .get(key)
                    .and_then(serde_json::Value::as_str)
                    .map(str::to_owned)
                    .unwrap_or_else(|| folia_mods::resolve_folium_param_default(param).as_str().unwrap_or_default().to_owned());
                self.mod_command_text_edits.insert(edit_key, rune::TextEdit::new(initial));
            }
        }
        let sections = self.mods.as_ref().map(|mods| (mods.snapshot().settings_sections.clone(), mods.snapshot().settings_values.clone())).unwrap_or_default();
        for section in sections.0 {
            let values = sections.1.get(&section.id).cloned().unwrap_or(serde_json::Value::Null);
            for param in &section.settings {
                let type_ = param.get("type").and_then(serde_json::Value::as_str).unwrap_or_default();
                if type_ == "secret" {
                    if let Some(key) = param.get("key").and_then(serde_json::Value::as_str) {
                        let edit_key = format!("secret:{}:{key}", section.mod_id);
                        self.mod_command_text_edits.entry(edit_key).or_insert_with(|| rune::TextEdit::new(String::new()));
                    }
                    continue;
                }
                if type_ != "text" && type_ != "color" {
                    continue;
                }
                let Some(key) = param.get("key").and_then(serde_json::Value::as_str) else { continue };
                let edit_key = format!("{}:{key}", section.token);
                if self.mod_command_text_edits.contains_key(&edit_key) {
                    continue;
                }
                let initial = values
                    .get(key)
                    .and_then(serde_json::Value::as_str)
                    .map(str::to_owned)
                    .unwrap_or_else(|| folia_mods::resolve_folium_param_default(param).as_str().unwrap_or_default().to_owned());
                self.mod_command_text_edits.insert(edit_key, rune::TextEdit::new(initial));
            }
        }
    }

    fn mod_gate(&self) -> folia_mods::ModSystemGate {
        folia_mods::ModSystemGate {
            mod_system_enabled: self.settings.desktop.mod_system_enabled,
            community_enabled: self.settings.desktop.mod_community_enabled,
        }
    }

    pub fn mod_reload(&mut self) {
        self.reload_mod_runtime();
    }

    pub fn mod_command_set_value(&mut self, command_id: &str, key: &str, value: serde_json::Value) {
        self.mod_command_values
            .entry(command_id.to_owned())
            .or_default()
            .insert(key.to_owned(), value);
    }

    pub fn mod_command_run(&mut self, command_id: &str, params: &[serde_json::Value]) {
        let stored = self
            .mod_command_values
            .get(command_id)
            .map(|values| serde_json::Value::Object(values.clone().into_iter().collect()))
            .unwrap_or(serde_json::Value::Null);
        let merged = folia_mods::merge_folium_param_values(params, Some(&stored));
        if let Some(mods) = self.mods.as_mut()
            && let Err(error) = mods.run_command(command_id, &merged)
        {
            tracing::warn!(%error, command_id, "Folium command could not be started");
        }
    }

    pub fn mod_setting_set_value(&mut self, section_id: &str, key: &str, value: serde_json::Value) {
        if let Some(mods) = self.mods.as_mut()
            && let Err(error) = mods.set_settings_value(section_id, key, value)
        {
            tracing::warn!(%error, section_id, key, "Folium setting could not be written");
        }
    }

    pub fn mod_setting_reset(&mut self, section_id: &str) {
        if let Some(mods) = self.mods.as_mut()
            && let Err(error) = mods.reset_settings_section(section_id)
        {
            tracing::warn!(%error, section_id, "Folium settings section could not be reset");
        }
    }

    pub fn mod_secret_set_value(&mut self, mod_id: &str, key: &str, value: Option<String>) -> bool {
        if let Some(mods) = self.mods.as_mut() {
            match mods.set_secret_value(mod_id, key, value) {
                Ok(()) => true,
                Err(error) => {
                    tracing::warn!(%error, mod_id, key, "Folium secret could not be written");
                    false
                }
            }
        } else {
            false
        }
    }

    pub fn mod_market_refresh(&mut self, force: bool) {
        if let Some(mods) = self.mods.as_mut()
            && let Err(error) = mods.refresh_market_catalog(force)
        {
            tracing::warn!(%error, "mod market catalog refresh failed");
        }
    }

    pub fn mod_market_install(&mut self, mod_id: &str) {
        let gate = self.mod_gate();
        if let Some(mods) = self.mods.as_mut()
            && let Err(error) = mods.install_market_mod(mod_id, gate)
        {
            tracing::warn!(%error, mod_id, "mod market install failed");
        }
    }

    pub fn mod_detail_tab_set(&mut self, tab: &str) {
        self.mod_detail_tab = tab.to_owned();
    }

    pub fn mod_market_tab_set(&mut self, tab: &str) {
        self.mod_market_tab = tab.to_owned();
    }

    pub fn mod_market_detail_toggle(&mut self, mod_id: &str) {
        if self.mod_market_detail.as_deref() == Some(mod_id) {
            self.mod_market_detail = None;
            return;
        }
        self.mod_market_detail = Some(mod_id.to_owned());
        if let Some(mods) = self.mods.as_mut()
            && let Err(error) = mods.request_market_readme(mod_id)
        {
            tracing::warn!(%error, mod_id, "mod market readme failed");
        }
    }

    pub fn mod_market_update_all(&mut self) {
        let gate = self.mod_gate();
        let Some(ids) = self.mods.as_ref().map(|mods| mods.market_update_ids(gate.community_enabled)) else { return };
        if let Some(mods) = self.mods.as_mut() {
            mods.update_all_market_mods(&ids, gate);
        }
    }

    /// Upstream accepts a zip dropped onto the mods list. The settings row exposes
    /// the same package install through the platform file picker, and the page's
    /// drop target below takes files dragged in from Explorer; both end at the
    /// same install path, as upstream's picker and drop do.
    pub fn mod_install_zip_pick(&mut self) {
        let Some(path) = rfd::FileDialog::new()
            .set_title(self.i18n.t("mods.view.installZip"))
            .add_filter("Mod zip", &["zip"])
            .pick_file()
        else {
            return;
        };
        self.install_zip_path(&path);
    }

    /// Files dropped on the mods page from another app. As upstream's drop
    /// handler, only zips count — rune's `accepts_extensions` filter already
    /// keeps other files out of the drop, the extension check here is the
    /// same case-insensitive guard upstream runs on `file.name` — and the
    /// first zip installs, as upstream takes `files[0]`.
    pub fn mod_install_zip_drop(&mut self, paths: &[std::path::PathBuf]) {
        let Some(path) = paths
            .iter()
            .find(|path| path.extension().is_some_and(|ext| ext.eq_ignore_ascii_case("zip")))
        else {
            return;
        };
        self.install_zip_path(path);
    }

    fn install_zip_path(&mut self, path: &std::path::Path) {
        let gate = self.mod_gate();
        if let Some(mods) = self.mods.as_mut()
            && let Err(error) = mods.install_zip(gate, path)
        {
            tracing::warn!(%error, path = %path.display(), "mod zip install failed");
        }
    }

    pub fn mod_open_directory(&mut self) {
        let Some(mods) = self.mods.as_ref() else { return };
        let directory = mods.user_mods_dir();
        if let Err(error) = std::fs::create_dir_all(&directory).and_then(|_| open::that_detached(&directory)) {
            tracing::warn!(%error, path = %directory.display(), "could not open mods directory");
        }
    }

    pub fn mod_enable_request(&mut self, id: &str) {
        if let Some(mods) = self.mods.as_mut()
            && let Err(error) = mods.request_enable(id)
        {
            tracing::warn!(%error, mod_id = id, "mod enable request failed");
        }
    }

    pub fn mod_enable_cancel(&mut self) {
        if let Some(mods) = self.mods.as_mut() {
            mods.cancel_enable();
        }
    }

    pub fn mod_enable_confirm(&mut self, id: &str) {
        // Upstream's enable confirmation is native and main-process owned on purpose: a loaded
        // mod shares the renderer, so a dialog drawn there could be spoofed. The rust shell's mods
        // cannot draw at all, but the chrome still carries the decision upstream's way — the OS
        // dialog is the only path that writes the "enabled" trust record; the in-app expander only
        // explains. The copy is the same upstream copy the expander shows.
        let decision = {
            let Some(mods) = self.mods.as_ref() else { return };
            let snapshot = mods.snapshot();
            let pending = snapshot.pending_enable.clone().filter(|pending| pending.id == id);
            let summary = snapshot.rows.iter().find(|row| row.id == id).cloned();
            match (pending, summary) {
                (Some(pending), Some(summary)) => {
                    let mut detail = String::new();
                    detail.push_str(&self.i18n.format("mods.confirm.message", &[("name", &summary.name), ("id", &summary.id)]));
                    detail.push('\n');
                    let signature_copy = match (summary.signature_status.as_deref(), &summary.signature_key) {
                        (Some("verified"), Some(key)) => self.i18n.format("mods.view.signatureVerified", &[("key", key)]),
                        (Some("beta"), Some(key)) => self.i18n.format("mods.view.signatureBeta", &[("key", key)]),
                        (Some("invalid"), _) => self.i18n.t("mods.view.signatureInvalid").to_owned(),
                        (Some("unsigned"), _) => self.i18n.t("mods.view.signatureUnsigned").to_owned(),
                        _ => self.i18n.t("mods.view.signatureBuiltin").to_owned(),
                    };
                    detail.push_str(&signature_copy);
                    detail.push('\n');
                    if summary.permissions.is_empty() {
                        detail.push_str(&self.i18n.t("mods.view.noPermissions"));
                    } else {
                        for line in crate::settings_ui::mod_permission_lines(self, &summary.permissions) {
                            detail.push_str("
• ");
                            detail.push_str(&line);
                        }
                    }
                    if !summary.embed_origins.is_empty() {
                        detail.push_str(&format!("
{}: {}", self.i18n.t("mods.view.embedHeading"), summary.embed_origins.join(", ")));
                    }
                    detail.push('\n');
                    detail.push('\n');
                    detail.push_str(&self.i18n.t("mods.confirm.risk"));
                    detail.push('\n');
                    detail.push_str(&self.i18n.format("mods.view.digest", &[("digest", &folia_mods::short_digest(&pending.digest))]));
                    let title = self.i18n.t("mods.confirm.title").to_owned();
                    let answer = rfd::MessageDialog::new()
                        .set_level(rfd::MessageLevel::Warning)
                        .set_title(&title)
                        .set_description(&detail)
                        .set_buttons(rfd::MessageButtons::YesNo)
                        .show();
                    Some(matches!(answer, rfd::MessageDialogResult::Yes))
                }
                _ => None,
            }
        };
        let Some(accepted) = decision else { return };
        if !accepted {
            self.mod_enable_cancel();
            return;
        }
        let gate = self.mod_gate();
        let omni = self.online.as_ref().map(|host| host.omni());
        if let Some(mods) = self.mods.as_mut()
            && let Err(error) = mods.confirm_enable(omni, gate, id)
        {
            tracing::warn!(%error, mod_id = id, "mod enable confirmation failed");
        }
    }

    pub fn mod_enable_builtin(&mut self, id: &str) {
        let gate = self.mod_gate();
        let omni = self.online.as_ref().map(|host| host.omni());
        if let Some(mods) = self.mods.as_mut()
            && let Err(error) = mods.enable_builtin(omni, gate, id)
        {
            tracing::warn!(%error, mod_id = id, "built-in mod enable failed");
        }
    }

    pub fn mod_disable(&mut self, id: &str) {
        let gate = self.mod_gate();
        let omni = self.online.as_ref().map(|host| host.omni());
        if let Some(mods) = self.mods.as_mut()
            && let Err(error) = mods.disable_mod(omni, gate, id)
        {
            tracing::warn!(%error, mod_id = id, "mod disable failed");
        }
    }

    pub fn mod_range_override_request(&mut self, ids: &[String]) {
        if let Some(mods) = self.mods.as_mut() {
            mods.request_range_override(ids);
        }
    }

    pub fn mod_range_override_cancel(&mut self) {
        if let Some(mods) = self.mods.as_mut() {
            mods.cancel_range_override();
        }
    }

    pub fn mod_range_override_confirm(&mut self) {
        let gate = self.mod_gate();
        let omni = self.online.as_ref().map(|host| host.omni());
        if let Some(mods) = self.mods.as_mut()
            && let Err(error) = mods.confirm_range_override(omni, gate)
        {
            tracing::warn!(%error, "expired-range override confirmation failed");
        }
    }

    pub fn mod_range_override_revoke(&mut self, id: &str) {
        let gate = self.mod_gate();
        let omni = self.online.as_ref().map(|host| host.omni());
        if let Some(mods) = self.mods.as_mut()
            && let Err(error) = mods.revoke_range_override(omni, gate, id)
        {
            tracing::warn!(%error, mod_id = id, "expired-range override revoke failed");
        }
    }

    pub fn mod_switch_on(&mut self, id: &str, on: bool) {
        let gate = self.mod_gate();
        let omni = self.online.as_ref().map(|host| host.omni());
        if let Some(mods) = self.mods.as_mut()
            && let Err(error) = mods.switch_mod_on(omni, gate, id, on)
        {
            tracing::warn!(%error, mod_id = id, on, "mod switch failed");
        }
    }

    pub fn mod_toggle_selection_mode(&mut self) {
        self.mods_selection_mode = !self.mods_selection_mode;
        self.mods_checked_ids.clear();
    }

    pub fn mod_toggle_checked(&mut self, mod_id: &str) {
        if !self.mods_checked_ids.remove(mod_id) {
            self.mods_checked_ids.insert(mod_id.to_owned());
        }
    }

    /// Upstream `applyBatch`: rows already in the requested state are left alone so switching a
    /// source mod does not erase the per-source states. Checked rows stay checked afterwards.
    pub fn mod_apply_batch(&mut self, enabled: bool) {
        let ids = self.mods_checked_ids.iter().cloned().collect::<Vec<_>>();
        for id in ids {
            let already = self
                .mods
                .as_ref()
                .and_then(|mods| mods.snapshot().rows.iter().find(|row| row.id == id))
                .is_some_and(|row| (row.enabled && !row.sources_off) == enabled);
            if already {
                continue;
            }
            self.mod_switch_on_queued(&id, enabled);
        }
    }

    pub fn mod_switch_on_queued(&mut self, id: &str, on: bool) {
        let gate = self.mod_gate();
        let omni = self.online.as_ref().map(|host| host.omni());
        if let Some(mods) = self.mods.as_mut()
            && let Err(error) = mods.switch_mod_on_queued(omni, gate, id, on)
        {
            tracing::warn!(%error, mod_id = id, on, "mod switch failed");
        }
    }

    pub fn mod_set_source_state(&mut self, source_id: &str, state: &str) {
        let gate = self.mod_gate();
        let omni = self.online.as_ref().map(|host| host.omni());
        let mut switched = false;
        if let Some(mods) = self.mods.as_mut() {
            match mods.set_source_state(omni, gate, source_id, state) {
                Ok(()) => switched = true,
                Err(error) => tracing::warn!(%error, source_id, state, "mod source state switch failed"),
            }
        }
        if switched {
            if state == "enabled" {
                self.source_states.remove(source_id);
            } else {
                self.source_states.insert(source_id.to_owned(), state.to_owned());
            }
            self.sync_online_source_states();
        }
    }

    /// Host-registered native platforms are not Folium mods yet. Upstream still stores their interface
    /// state in the same source-state table; disabling one only hides/stops interface use and never
    /// stops the host's own registration work.
    pub fn set_host_source_state(&mut self, source_id: &str, state: &str) {
        if !matches!(state, "enabled" | "matching" | "disabled") {
            tracing::warn!(source_id, state, "host source state switch failed");
            return;
        }
        if state == "matching" && !crate::settings_ui::host_source_can_match_only(source_id) {
            tracing::warn!(source_id, state, "host source state switch failed");
            return;
        }
        let mut approvals = folia_mods::ApprovalStore::load(self.settings.store.clone());
        if let Err(error) = approvals.set_source_state(source_id, state) {
            tracing::warn!(%error, source_id, state, "host source state switch failed");
            return;
        }
        if state == "enabled" {
            self.source_states.remove(source_id);
        } else {
            self.source_states.insert(source_id.to_owned(), state.to_owned());
        }
        self.sync_online_source_states();
    }

    pub fn answer_sources_onboarding(&mut self, choices: &[(String, String)]) {
        let gate = self.mod_gate();
        let omni = self.online.as_ref().map(|host| host.omni());
        let host_rows = self
            .online
            .as_ref()
            .map(|host| {
                host.omni()
                    .providers()
                    .into_iter()
                    .filter(|(id, _)| !host.omni().has_dynamic_provider(id))
                    .map(|(id, _)| (id.to_owned(), crate::settings_ui::host_source_can_match_only(id)))
                    .collect::<Vec<_>>()
            })
            .unwrap_or_default();
        let answered = if let Some(mods) = self.mods.as_mut() {
            mods.answer_sources_onboarding(omni, gate, choices, &host_rows)
        } else {
            Err("sources-onboarding-not-owed".to_owned())
        };
        match answered {
            Ok(()) => {
                self.source_states = folia_mods::ApprovalStore::load(self.settings.store.clone()).settings().source_states.clone();
                self.sync_online_source_states();
            }
            Err(error) => tracing::warn!(%error, "sources onboarding answer failed"),
        }
    }

    pub fn toggle_sources_onboarding(&mut self, source_id: &str) {
        if !self.sources_onboarding_ticked.remove(source_id) {
            self.sources_onboarding_ticked.insert(source_id.to_owned());
        }
    }

    /// Upstream closes the start prompt as answered however it is dismissed; ticks are local
    /// until this single handoff. The session latch prevents a refused answer from reopening
    /// immediately, while the persisted owed state still asks again next start.
    pub fn close_sources_onboarding(&mut self, choices: &[(String, String)]) {
        self.sources_onboarding_dismissed_this_run = true;
        self.answer_sources_onboarding(choices);
        self.sources_onboarding_ticked.clear();
    }

    pub fn mod_confirm_override(&mut self, mod_id: &str) {
        if let Some(mods) = self.mods.as_mut()
            && let Err(error) = mods.request_override_confirmation(mod_id)
        {
            tracing::warn!(%error, mod_id, "mod override confirmation could not be shown");
        }
    }

    pub fn mod_override_confirm_cancel(&mut self) {
        if let Some(mods) = self.mods.as_mut() {
            mods.cancel_override_confirmation();
        }
    }

    pub fn mod_override_confirm_accept(&mut self) {
        let gate = self.mod_gate();
        let omni = self.online.as_ref().map(|host| host.omni());
        if let Some(mods) = self.mods.as_mut()
            && let Err(error) = mods.confirm_override(omni, gate)
        {
            tracing::warn!(%error, "mod override confirmation failed");
        }
    }

    pub fn mod_assign_source_claim(&mut self, source_id: &str, mod_id: &str) {
        let gate = self.mod_gate();
        if let Some(mods) = self.mods.as_mut()
            && let Err(error) = mods.request_assign_source_claim(gate, source_id, mod_id)
        {
            tracing::warn!(%error, source_id, mod_id, "source claim assignment failed");
        }
    }

    pub fn mod_uninstall_request(&mut self, id: &str) {
        if let Some(mods) = self.mods.as_mut()
            && let Err(error) = mods.request_uninstall(id)
        {
            tracing::warn!(%error, mod_id = id, "mod uninstall request failed");
        }
    }

    pub fn mod_uninstall_cancel(&mut self) {
        if let Some(mods) = self.mods.as_mut() {
            mods.cancel_uninstall();
        }
    }

    pub fn mod_uninstall_confirm(&mut self, id: &str) {
        let omni = self.online.as_ref().map(|host| host.omni());
        if let Some(mods) = self.mods.as_mut()
            && let Err(error) = mods.confirm_uninstall(omni, id)
        {
            tracing::warn!(%error, mod_id = id, "mod uninstall confirmation failed");
        }
    }

    fn mod_queue_track(&self, index: usize) -> Track {
        self.queue_tracks
            .get(index)
            .cloned()
            .or_else(|| {
                let id = self.queue.get(index)?;
                self.library_tracks.iter().find(|track| track.id == *id).cloned()
            })
            .unwrap_or_default()
    }

    fn mod_snapshot_key(&self) -> ModSnapshotKey {
        let status = self.playback.status();
        ModSnapshotKey {
            state: status.state,
            position: status.position.to_bits(),
            duration: status.duration.to_bits(),
            current: self.playback.current().map(|track| {
                track.online.as_ref().map(|online| format!("online:{}:{}", online.provider, online.id))
                    .or_else(|| (!track.path.as_os_str().is_empty()).then(|| format!("path:{}", track.path.display())))
                    .unwrap_or_else(|| format!("id:{}:{}:{}", track.id, track.title, track.artist.as_deref().unwrap_or("")))
            }),
            queue_revision: self.queue_revision,
            queue_len: self.queue.len(),
            queue_current: self.queue_index,
            queue_is_fm: false,
            volume: self.settings.playback.volume.to_bits(),
            muted: self.settings.playback.muted,
            repeat: self.settings.playback.repeat,
            liked: self.current_liked.unwrap_or(false),
            lyrics: lyrics_key(self.playback.lyrics_snapshot()),
            settings_revision: self.settings_revision,
            equalizer: self.settings.audio.equalizer.clone(),
            equalizer_writable: self.settings_open != Some(crate::settings_ui::SettingsSection::Playback),
            theme: Some(self.config.theme.clone()),
            daylight: self.config.daylight,
            theme_override: self.mod_theme_override.clone(),
            theme_writable: !(self.song_theme.prefer_custom && self.settings.theme.custom_dual_theme.is_some()),
            mod_names: self.mods.as_ref().map(|mods| mods.snapshot().rows.iter().map(|row| (row.id.clone(), row.name.clone())).collect()).unwrap_or_default(),
        }
    }

    /// Publish the read-only playback snapshot mod worker threads inspect.
    /// Discrete changes publish immediately; a moving position republishes at
    /// upstream's 10 Hz shell-poll cadence rather than every animation frame.
    pub(crate) fn sync_mod_host_snapshot(&mut self, now_ms: u64) {
        self.sync_mod_theme_override();
        self.sync_equalizer_mod_curve_suspension();
        let Some(mods) = self.mods.as_ref() else { return };
        let key = self.mod_snapshot_key();
        let Some(previous) = self.mod_snapshot_key.clone() else {
            self.publish_mod_host_snapshot(now_ms);
            return;
        };
        if previous == key {
            return;
        }
        let only_position = ModSnapshotKey { position: previous.position, ..key } == previous;
        if only_position && now_ms.saturating_sub(self.mod_snapshot_ms) < SNAPSHOT_POSITION_MS {
            return;
        }
        let _ = mods;
        self.publish_mod_host_snapshot(now_ms);
    }

    pub(crate) fn publish_mod_host_snapshot(&mut self, now_ms: u64) {
        let previous_key = self.mod_snapshot_key.clone();
        let Some(mods) = self.mods.as_ref() else { return };
        let bridge = mods.host_bridge();
        let mod_names = mods.snapshot().rows.iter().map(|row| (row.id.clone(), row.name.clone())).collect::<BTreeMap<_, _>>();
        let language = self.i18n.language().code().to_owned();
        let status = *self.playback.status();
        let current = self.playback.current().cloned();
        let queue = (0..self.queue.len()).map(|index| self.mod_queue_track(index)).collect::<Vec<_>>();
        let queue_current = self.queue_index;
        let queue_revision = self.queue_revision;
        let volume = self.settings.playback.volume;
        let muted = self.settings.playback.muted;
        let repeat = self.settings.playback.repeat;
        let liked = self.current_liked.unwrap_or(false);
        let can_like = current.is_some();
        let lyrics = self.playback.lyrics_snapshot().cloned();
        let lyrics_key = lyrics_key(lyrics.as_ref());
        self.sync_equalizer_mod_curve_suspension();
        let equalizer = self.settings.audio.equalizer.clone();
        let equalizer_writable = self.settings_open != Some(crate::settings_ui::SettingsSection::Playback);
        let equalizer_event = equalizer.clone();
        let visualizer = self.mod_visualizer_snapshot();
        let visualizer_for_event = visualizer.clone();
        let previous_theme = bridge.snapshot().theme.clone().map(|theme| (theme, bridge.snapshot().daylight));
        let theme = Some(self.config.theme.clone());
        let daylight = self.config.daylight;
        let theme_override = self.mod_theme_override.clone();
        let theme_override_for_event = theme_override.clone();
        let theme_writable = !(self.song_theme.prefer_custom && self.settings.theme.custom_dual_theme.is_some());
        self.mod_snapshot_ms = now_ms;
        let key = self.mod_snapshot_key();
        self.mod_snapshot_key = Some(key.clone());
        let current_for_event = current.clone();
        let lyrics_for_event = lyrics.clone();
        let theme_for_event = theme.clone();
        bridge.publish(move |snapshot| {
            snapshot.state = Some(status.state);
            snapshot.position = status.position;
            snapshot.position_wall_clock_ms = now_ms;
            snapshot.duration = status.duration;
            snapshot.current = current;
            snapshot.queue = queue;
            snapshot.queue_current = queue_current;
            snapshot.queue_revision = queue_revision;
            snapshot.queue_is_fm = false;
            snapshot.volume = volume;
            snapshot.muted = muted;
            snapshot.repeat = repeat;
            snapshot.liked = liked;
            snapshot.can_like = can_like;
            if snapshot.lyrics_key != lyrics_key {
                snapshot.lyrics = lyrics;
                snapshot.lyrics_key = lyrics_key;
            }
            snapshot.visualizer = visualizer;
            snapshot.equalizer = equalizer;
            snapshot.equalizer_writable = equalizer_writable;
            snapshot.theme = theme;
            snapshot.daylight = daylight;
            snapshot.theme_override = theme_override;
            snapshot.theme_writable = theme_writable;
            snapshot.mod_names = mod_names;
            snapshot.language = language;
        });
        if let Some(previous) = previous_key {
            let mut events: Vec<(&str, serde_json::Value)> = Vec::new();
            let user_origin = serde_json::json!({"kind":"user","modId":null});
            let current_signatures = Self::visualizer_event_signatures(&visualizer_for_event);
            if !self.mod_visualizer_values_primed {
                for (signature_key, signature) in &current_signatures {
                    if signature_key != "mode" && signature_key != "animationIntensity" {
                        self.mod_visualizer_task_events.prime(signature_key, signature.clone());
                    }
                }
                self.mod_visualizer_last_values = current_signatures.clone();
                self.mod_visualizer_values_primed = true;
            } else {
                let mod_task_emissions = self
                    .mod_visualizer_task_events
                    .flush(|signature_key| current_signatures.get(signature_key).cloned());
                let mut mod_task_origins = std::collections::BTreeMap::new();
                for emission in mod_task_emissions {
                    mod_task_origins.insert(emission.key, emission.origin);
                }
                for (signature_key, signature) in &current_signatures {
                    if signature_key == "mode" || signature_key == "animationIntensity" {
                        continue;
                    }
                    if self.mod_visualizer_last_values.get(signature_key) == Some(signature) {
                        continue;
                    }
                    let origin = mod_task_origins.get(signature_key).cloned().unwrap_or_else(|| user_origin.clone());
                    match signature_key.as_str() {
                        "renderQuality" => events.push(("visualizer.renderQualityChanged", serde_json::json!({
                            "quality": crate::mod_host::published_render_quality_json(visualizer_for_event.render_quality),
                            "origin": origin,
                        }))),
                        "beatEffects" => events.push(("visualizer.beatEffectsChanged", serde_json::json!({
                            "state": crate::mod_host::published_beat_effects_json(&visualizer_for_event.smart_beat),
                            "origin": origin,
                        }))),
                        "background" => events.push(("visualizer.backgroundChanged", serde_json::json!({
                            "background": visualizer_for_event.background.clone(),
                            "origin": origin,
                        }))),
                        _ => if let Some(mode) = signature_key.strip_prefix("tuning:")
                            && let Ok(tuning) = crate::mod_host::published_tuning_json(&visualizer_for_event, mode)
                        {
                            events.push(("visualizer.tuningChanged", serde_json::json!({
                                "mode": mode,
                                "tuning": tuning,
                                "origin": origin,
                            })));
                        },
                    }
                }
                if self.mod_visualizer_last_values.get("mode") != current_signatures.get("mode") {
                    let origin = self
                        .pending_visualizer_mode_origin
                        .take()
                        .map(|mod_id| serde_json::json!({"kind":"mod","modId":mod_id}))
                        .unwrap_or_else(|| user_origin.clone());
                    events.push(("visualizer.modeChanged", serde_json::json!({"mode":visualizer_for_event.mode.clone(),"origin":origin})));
                } else {
                    self.pending_visualizer_mode_origin = None;
                }
                if self.mod_visualizer_last_values.get("animationIntensity") != current_signatures.get("animationIntensity") {
                    let origin = self
                        .pending_visualizer_intensity_origin
                        .take()
                        .map(|mod_id| serde_json::json!({"kind":"mod","modId":mod_id}))
                        .unwrap_or_else(|| user_origin.clone());
                    events.push(("visualizer.animationIntensityChanged", serde_json::json!({
                        "intensity": crate::mod_host::published_animation_intensity_name(visualizer_for_event.animation_intensity),
                        "origin": origin,
                    })));
                } else {
                    self.pending_visualizer_intensity_origin = None;
                }
                self.mod_visualizer_last_values = current_signatures;
            }
            if previous.current != key.current {
                events.push(("playback.songChanged", serde_json::json!({"song":current_for_event.as_ref().map(crate::mod_host::track_json).unwrap_or(serde_json::Value::Null)})));
            }
            if previous.state != key.state {
                let state = match key.state {
                    PlayerState::Playing => "playing",
                    PlayerState::Paused => "paused",
                    _ => "stopped",
                };
                events.push(("playback.stateChanged", serde_json::json!({"state":state})));
            }
            if previous.lyrics != key.lyrics && !self.suppress_next_mod_lyrics_event {
                let lines = lyrics_for_event.as_ref().map(|lyrics| lyrics.lines.iter().map(crate::mod_host::line_json).collect::<Vec<_>>()).unwrap_or_default();
                events.push(("lyrics.loaded", serde_json::json!({
                    "song":current_for_event.as_ref().map(crate::mod_host::track_json).unwrap_or(serde_json::Value::Null),
                    "lines":lines,
                })));
            }
            if previous.volume != key.volume || previous.muted != key.muted {
                events.push(("playback.volumeChanged", serde_json::json!({"volume":volume,"muted":muted})));
            }
            if previous.repeat != key.repeat {
                let mode = match repeat { Repeat::Off => "off", Repeat::All => "all", Repeat::One => "one" };
                events.push(("playback.loopModeChanged", serde_json::json!({"mode":mode})));
            }
            if let Some(mods) = self.mods.as_mut() {
                self.suppress_next_mod_lyrics_event = false;
        for (name, event) in events {
                    mods.emit_event(name, event);
                }
            }
            if previous.queue_revision != key.queue_revision || previous.queue_current != key.queue_current || previous.queue_is_fm != key.queue_is_fm {
                let pending_writer = self.mod_queue_writer.take();
                let writer = pending_writer.filter(|(revision, _)| *revision == key.queue_revision).map(|(_, writer)| writer);
                let length = key.queue_length();
                let current_index = key.queue_current.map(|index| index as i64).unwrap_or(-1);
                let version = format!("q-{}-{}", key.queue_revision, if key.queue_is_fm { "fm" } else { "queue" });
                if let Some(mods) = self.mods.as_mut() {
                    mods.emit_event_per_mod("playback.queueChanged", &move |mod_id| serde_json::json!({
                        "length":length,
                        "currentIndex":current_index,
                        "version":version,
                        "byThisMod":writer.as_deref() == Some(mod_id),
                    }));
                }
            }
        }
        if previous_theme.is_some() && previous_theme != theme_for_event.clone().map(|theme| (theme, daylight))
            && let Some(theme) = theme_for_event.as_ref()
            && let Some(mods) = self.mods.as_mut()
        {
            mods.emit_event("theme.changed", serde_json::json!({"theme":crate::mod_host::theme_json(theme, daylight)}));
        }
        let state = crate::mod_host::equalizer_state_json(&equalizer_event, equalizer_writable);
        let changed = self.equalizer_event_state.as_ref() != Some(&state);
        if changed && self.equalizer_event_state.is_some() {
            let only_writable = self.equalizer_event_state.as_ref().is_some_and(|previous| {
                let mut compare = previous.clone();
                if let Some(object) = compare.as_object_mut() {
                    object.insert("writable".to_owned(), serde_json::Value::Bool(equalizer_writable));
                }
                compare == state
            });
            let origins = std::mem::take(&mut self.pending_equalizer_origins);
            let origin = origins.iter().rev().find(|(kind, _)| kind != "host").cloned().or_else(|| origins.first().cloned()).unwrap_or_else(|| {
                if only_writable { ("host".to_owned(), None) } else { ("user".to_owned(), None) }
            });
            if let Some(mods) = self.mods.as_mut() {
                mods.emit_event("equalizer.changed", serde_json::json!({
                    "state": state.clone(),
                    "origin": {"kind": origin.0, "modId": origin.1},
                }));
            }
        } else {
            self.pending_equalizer_origins.clear();
        }
        self.equalizer_event_state = Some(state);

        let override_state = crate::mod_host::theme_override_json(theme_override_for_event.as_ref(), theme_writable);
        let signature = override_state.to_string();
        if self.mod_theme_override_event_state.is_none() {
            self.mod_theme_override_event_state = Some(signature);
            self.pending_theme_override_origins.clear();
        } else if self.mod_theme_override_event_state.as_deref() != Some(signature.as_str()) {
            let origins = std::mem::take(&mut self.pending_theme_override_origins);
            let origin = origins
                .iter()
                .rev()
                .find(|(kind, _)| kind != "host")
                .cloned()
                .unwrap_or_else(|| ("host".to_owned(), None));
            if let Some(mods) = self.mods.as_mut() {
                mods.emit_event("theme.overrideChanged", serde_json::json!({
                    "override": override_state,
                    "origin": {"kind": origin.0, "modId": origin.1},
                }));
            }
            self.mod_theme_override_event_state = Some(signature);
        } else {
            self.pending_theme_override_origins.clear();
        }
    }

    fn mod_visualizer_snapshot(&self) -> crate::mod_host::ModVisualizerSnapshot {
        let modes = folia_visualizer::folium_metadata::metadata().modes.iter().map(|mode| {
            let tuning = mode.tuning.iter().map(|(key, info)| {
                let mut row = serde_json::Map::new();
                row.insert("type".to_owned(), serde_json::json!(info.kind));
                if info.kind == "number" {
                    row.insert("min".to_owned(), serde_json::json!(info.min.unwrap_or(0.0)));
                    row.insert("max".to_owned(), serde_json::json!(info.max.unwrap_or(0.0)));
                    row.insert("step".to_owned(), info.step.map_or(serde_json::Value::Null, |step| serde_json::json!(step)));
                } else if info.kind == "choice" {
                    row.insert("options".to_owned(), serde_json::json!(info.options));
                }
                row.insert("defaultValue".to_owned(), info.default_value.clone());
                (key.clone(), serde_json::Value::Object(row))
            }).collect::<serde_json::Map<_, _>>();
            let beat_effects = mode.beat_effects.iter().map(|effect| serde_json::json!({
                "id": effect.id,
                "mode": mode.id,
                "label": self.i18n.t(&effect.name_key),
                "source": effect.source,
                "parts": effect.parts.iter().map(|part| serde_json::json!({
                    "key": part.key,
                    "label": self.i18n.t(&part.name_key),
                })).collect::<Vec<_>>(),
            })).collect::<Vec<_>>();
            serde_json::json!({
                "id": mode.id,
                "label": self.i18n.t(&mode.label_key),
                "kind": "builtin",
                "tuning": tuning,
                "beatEffects": beat_effects,
            })
        }).collect::<Vec<_>>();
        let backgrounds = folia_visualizer::folium_metadata::metadata().backgrounds.iter().map(|background| {
            let translated = self.i18n.t(&background.label_key);
            let label = if translated.is_empty() || translated == background.label_key { background.label_fallback.as_str() } else { translated };
            serde_json::json!({"id":background.id,"label":label,"kind":"builtin"})
        }).collect::<Vec<_>>();
        crate::mod_host::ModVisualizerSnapshot {
            render_quality: self.settings.graphics.lyric_render_quality,
            mode: self.settings.appearance.visualizer.clone(),
            random_per_song: self.settings.appearance.visualizer_random_per_song,
            tuning_tables: self.settings.visualizer_tables().clone(),
            smart_beat: self.settings.smart_beat().clone(),
            background: folia_visualizer::Background::resolve(self.settings.appearance.stored_background_mode()).id().to_owned(),
            animation_intensity: self.settings.appearance.animation_intensity,
            modes,
            backgrounds,
        }
    }

    /// Recompute the runtime-only hold of a mod equalizer curve from the installed
    /// mod list. As upstream, the bit is never persisted: a restart computes it again.
    fn sync_equalizer_mod_curve_suspension(&mut self) {
        let Some(curve) = self.settings.audio.equalizer.mod_curve.clone() else {
            if self.settings.audio.equalizer.mod_curve_suspended {
                self.settings.audio.equalizer.mod_curve_suspended = false;
            }
            return;
        };
        let enabled = self.mods.as_ref().is_some_and(|mods| {
            mods.snapshot().rows.iter().any(|row| row.id == curve.mod_id && row.enabled)
        });
        let suspended = !enabled;
        if self.settings.audio.equalizer.mod_curve_suspended != suspended {
            self.settings.audio.equalizer.mod_curve_suspended = suspended;
            self.note_equalizer_origin("host", None);
        }
    }

    /// Apply the queued mutations mod workers posted since the previous frame.
    /// Reads intentionally observe the next published snapshot, as upstream.
    pub(crate) fn drain_mod_host_commands(&mut self) {
        let commands = self.mods.as_ref().map(|mods| mods.host_bridge().drain_commands()).unwrap_or_default();
        for command in commands {
            self.mod_host_command(command);
        }
    }

    fn mod_host_command(&mut self, command: ModHostCommand) {
        match command {
            ModHostCommand::Play => self.resume_playback(),
            ModHostCommand::Pause => self.pause_playback(),
            ModHostCommand::Toggle => {
                if let Some(engine) = self.engine.as_mut() {
                    if self.playback.current().is_some() {
                        engine.toggle(&self.playback);
                    }
                } else {
                    let mut status = *self.playback.status();
                    status.state = if status.state == PlayerState::Playing { PlayerState::Paused } else { PlayerState::Playing };
                    self.playback.apply_status(status);
                }
            }
            ModHostCommand::Seek(position) | ModHostCommand::SeekToLyricTime(position) => {
                // Folium's lyric clock is position + lyric_offset, so a lyric
                // time lands at lyric time minus that offset. `Seek` carries
                // playback time already; the conversion is a no-op for it only
                // when the offset is zero. The command variants are therefore
                // split before the shared seek below.
                let position = if matches!(command, ModHostCommand::SeekToLyricTime(_)) { position - self.playback.lyric_offset } else { position };
                let position = position.max(0.0);
                if let Some(engine) = self.engine.as_mut() {
                    engine.seek_to(position);
                } else {
                    let mut status = *self.playback.status();
                    status.position = position;
                    self.playback.apply_status(status);
                }
                self.emit_mod_playback_seeked(position);
            }
            ModHostCommand::Next => self.advance_queue(true),
            ModHostCommand::Previous => self.advance_queue(false),
            ModHostCommand::SetVolume(volume) => self.set_volume(volume),
            ModHostCommand::SetMuted(muted) => {
                if self.settings.playback.muted != muted {
                    self.toggle_mute();
                }
            }
            ModHostCommand::SetLoopMode(mode) => {
                self.settings.playback.repeat = mode;
                self.loop_mode = match mode {
                    Repeat::Off => folia_ui_rune::slots::LoopMode::Off,
                    Repeat::All => folia_ui_rune::slots::LoopMode::All,
                    Repeat::One => folia_ui_rune::slots::LoopMode::One,
                };
                self.settings.save_playback();
            }
            ModHostCommand::ShuffleQueue => self.shuffle_queue(),
            ModHostCommand::ToggleLike => self.toggle_liked(),
            ModHostCommand::PlaySong(track) => self.mod_play_inserted_now(track),
            ModHostCommand::EnqueueSong(track) => {
                self.mod_insert_queue(vec![track], false);
            }
            ModHostCommand::PlayQueueItem(index) => self.play_queue_position(index),
            ModHostCommand::RemoveFromQueue(mut indexes) => {
                indexes.sort_unstable_by(|a, b| b.cmp(a));
                for index in indexes {
                    self.queue_batch_remove(&[index]);
                }
            }
            ModHostCommand::ClearQueue => self.clear_queue(),
            ModHostCommand::ReplaceQueue(mod_id, tracks) => {
                self.mod_replace_queue(tracks);
                self.mod_queue_writer = Some((self.queue_revision, mod_id));
            }
            ModHostCommand::InsertIntoQueue(tracks, next) => {
                self.mod_insert_queue(tracks, next);
            }
            ModHostCommand::Toast(message, kind, duration) => {
                if kind.as_deref() == Some("error") {
                    tracing::warn!(%message, "folium toast");
                } else {
                    tracing::info!(%message, "folium toast");
                }
                let mut toast = folia_store::StatusMessage::new(kind.as_deref().unwrap_or("info"), &message);
                toast.duration_ms = duration.filter(|duration| *duration > 0);
                self.status_messages.set_message(Some(toast));
            }
            ModHostCommand::OpenPlayerPanel(_tab) => {
                if self.playback.current().is_some() {
                    self.nav = NavSurface::Player;
                }
            }
            ModHostCommand::OpenHomeTab(_tab_id) => {
                self.open_collection();
            }
            ModHostCommand::Navigate(target) => {
                if target.contains("lattice") || target.contains("wall") {
                    self.open_lattice();
                } else if target.contains("library") || target.contains("collection") || target.contains("home") {
                    self.open_collection();
                } else if target.contains("player") || target.contains("playing") {
                    self.nav = NavSurface::Player;
                }
            }
            ModHostCommand::OpenVolume => {}
            ModHostCommand::Back => {
                if self.nav == NavSurface::Collection {
                    self.close_collection();
                }
            }
            ModHostCommand::RefreshLyrics => self.refresh_mod_transformed_lyrics(),
            ModHostCommand::SetVisualizerMode(mod_id, id) => {
                self.settings.appearance.visualizer_random_per_song = false;
                self.set_visualizer_style(&id);
                self.pending_visualizer_mode_origin = Some(mod_id);
            }
            ModHostCommand::SetVisualizerTuning(mod_id, mode, patch) => {
                if let Some(style) = folia_visualizer::Style::from_id(&mode) {
                    let manifest = style.manifest();
                    let mut values = self.settings.tuning_of(style);
                    let mut patch = patch;
                    if mode == "partita" {
                        let held_min = values.number(manifest, "staggerMin") as f64;
                        let held_max = values.number(manifest, "staggerMax") as f64;
                        let min = patch.get("staggerMin").and_then(serde_json::Value::as_f64);
                        let max = patch.get("staggerMax").and_then(serde_json::Value::as_f64);
                        // partita/tuning.ts modPatch: moving one end past the other takes that end along;
                        // when both are sent, the tuning merge itself orders them.
                        if min.is_some_and(|min| max.is_none() && min > held_max) {
                            patch.insert("staggerMax".to_owned(), serde_json::json!(min.unwrap_or_default()));
                        } else if max.is_some_and(|max| min.is_none() && max < held_min) {
                            patch.insert("staggerMin".to_owned(), serde_json::json!(max.unwrap_or_default()));
                        }
                        if let (Some(min), Some(max)) = (
                            patch.get("staggerMin").and_then(serde_json::Value::as_f64),
                            patch.get("staggerMax").and_then(serde_json::Value::as_f64),
                        ) && min > max
                        {
                            patch.insert("staggerMin".to_owned(), serde_json::json!(max));
                            patch.insert("staggerMax".to_owned(), serde_json::json!(min));
                        }
                    }
                    for (key, value) in &patch {
                        if let Some(number) = value.as_f64() {
                            values.set_number(manifest, key, number as f32);
                        } else if let Some(on) = value.as_bool() {
                            values.set_flag(manifest, key, on);
                        } else if let Some(choice) = value.as_str() {
                            values.set_choice(manifest, key, choice);
                        }
                    }
                    self.settings.visualizer.insert_style(manifest.storage_key, values.to_table(manifest), manifest.older_keys);
                    self.settings.save_visualizer();
                    self.apply_settings_to_config();
                    self.mod_visualizer_task_events.note_change(
                        &folia_mods::folium_tuning_event_key(&mode),
                        serde_json::json!({"kind":"mod","modId":mod_id}),
                    );
                }
            }
            ModHostCommand::SetBeatEffects(mod_id, patch) => {
                self.settings.apply_smart_beat_effect_patch(&patch);
                self.apply_settings_to_config();
                self.mod_visualizer_task_events.note_change("beatEffects", serde_json::json!({"kind":"mod","modId":mod_id}));
            }
            ModHostCommand::SetBackground(mod_id, id) => {
                self.set_background_mode(&id);
                self.mod_visualizer_task_events.note_change("background", serde_json::json!({"kind":"mod","modId":mod_id}));
            }
            ModHostCommand::SetAnimationIntensity(mod_id, intensity) => {
                self.settings.appearance.animation_intensity = intensity;
                self.settings.save_appearance();
                self.apply_settings_to_config();
                self.pending_visualizer_intensity_origin = Some(mod_id);
            }
            ModHostCommand::SetRenderQuality(mod_id, quality) => {
                self.settings.graphics.lyric_render_quality = quality;
                self.settings.save_graphics();
                self.mod_visualizer_task_events.note_change("renderQuality", serde_json::json!({"kind":"mod","modId":mod_id}));
            }
            ModHostCommand::SetEqualizerMode(mod_id, kind, id) => {
                let valid = (kind == "preset" && folia_core::preset(&id).is_some()) || (kind == "custom" && matches!(id.as_str(), "custom1" | "custom2"));
                let origin_before = self.audio_equalizer_change_origin.clone();
                if valid {
                    let eq = &mut self.settings.audio.equalizer;
                    if kind == "preset" && let Some(preset) = folia_core::preset(&id) {
                        eq.preset = id.clone();
                        eq.gains = preset.gains;
                        eq.effects = preset.effects;
                    } else if kind == "custom" {
                        let index = if id == "custom2" { 1 } else { 0 };
                        let slot = eq.custom_slots[index];
                        eq.preset = id.clone();
                        eq.gains = slot.gains;
                        eq.effects = slot.effects;
                    }
                    eq.mod_curve = None;
                    eq.mod_curve_suspended = false;
                    self.settings.save_audio();
                    self.note_equalizer_origin("mod", Some(mod_id.clone()));
                    if origin_before != ("mod".to_owned(), Some(mod_id.clone())) {
                        let mod_name = self.mods.as_ref().and_then(|mods| mods.snapshot().rows.iter().find(|row| row.id == mod_id).map(|row| row.name.clone())).unwrap_or_else(|| mod_id.clone());
                        let mode_name = self.i18n.t(&format!("ui.equalizerPreset.{id}")).to_string();
                        let text = self.i18n.format("notifications.equalizerModMode", &[("mod", &mod_name), ("mode", &mode_name)]);
                        self.status_messages.set_message(Some(folia_store::StatusMessage::new("info", &text)));
                    }
                }
            }
            ModHostCommand::ApplyEqualizerCurve(mod_id, gains) => {
                let origin_before = self.audio_equalizer_change_origin.clone();
                let name = self.mods.as_ref().and_then(|mods| mods.snapshot().rows.iter().find(|row| row.id == mod_id).map(|row| row.name.clone())).unwrap_or_else(|| mod_id.clone());
                let eq = &mut self.settings.audio.equalizer;
                eq.mod_curve = Some(folia_core::EqualizerModCurve {
                    mod_id: mod_id.clone(),
                    mod_name: name.clone(),
                    gains: folia_core::EqualizerSettings::normalized_mod_curve_gains(&gains),
                    base_preset: eq.preset.clone(),
                    base_gains: eq.gains,
                    base_effects: eq.effects,
                });
                eq.mod_curve_suspended = false;
                self.settings.save_audio();
                self.note_equalizer_origin("mod", Some(mod_id.clone()));
                if origin_before != ("mod".to_owned(), Some(mod_id.clone())) {
                    let text = self.i18n.format("notifications.equalizerModCurve", &[("mod", &name)]);
                    self.status_messages.set_message(Some(folia_store::StatusMessage::new("info", &text)));
                }
            }
            ModHostCommand::ReleaseEqualizerCurve(mod_id) => {
                if self.settings.audio.equalizer.mod_curve.as_ref().is_some_and(|curve| curve.mod_id == mod_id) {
                    self.settings.audio.equalizer.mod_curve = None;
                    self.settings.audio.equalizer.mod_curve_suspended = false;
                    self.settings.save_audio();
                    self.note_equalizer_origin("mod", Some(mod_id));
                }
            }
            ModHostCommand::ApplyThemeOverride(mod_id, theme) => {
                let previous_owner = self.mod_theme_override.as_ref().map(|override_| override_.mod_id.clone());
                let mod_name = self.mods.as_ref().and_then(|mods| mods.snapshot().rows.iter().find(|row| row.id == mod_id).map(|row| row.name.clone())).unwrap_or_else(|| mod_id.clone());
                let override_ = crate::mod_host::ModThemeOverrideSnapshot { mod_id: mod_id.clone(), mod_name: mod_name.clone(), theme };
                let owner_changed = previous_owner.as_deref() != Some(mod_id.as_str());
                self.mod_theme_override = Some(override_.clone());
                self.refresh_scene_theme();
                if owner_changed {
                    self.note_theme_override_origin("mod", Some(mod_id.clone()));
                    let text = self.i18n.format("notifications.themeModOverride", &[("mod", &mod_name)]);
                    self.status_messages.set_message(Some(folia_store::StatusMessage::new("info", &text)));
                }
            }
            ModHostCommand::ReleaseThemeOverride(mod_id) => {
                if self.mod_theme_override.as_ref().is_some_and(|override_| override_.mod_id == mod_id) {
                    self.mod_theme_override = None;
                    self.refresh_scene_theme();
                    self.note_theme_override_origin("mod", Some(mod_id.clone()));
                }
            }
        }
    }

    /// A mod's theme ends when the mod is disabled or removed; a reload keeps it.
    fn sync_mod_theme_override(&mut self) {
        let Some(owner) = self.mod_theme_override.as_ref().map(|override_| override_.mod_id.clone()) else { return };
        let enabled = self.mods.as_ref().is_some_and(|mods| mods.snapshot().rows.iter().any(|row| row.id == owner && row.enabled));
        if enabled { return }
        self.mod_theme_override = None;
        self.refresh_scene_theme();
        self.note_theme_override_origin("host", None);
    }

    /// Any theme the user chooses themselves ends a mod's layer, as upstream's
    /// endThemeOverrideForUserChoice.
    pub(crate) fn end_mod_theme_override_for_user_choice(&mut self) {
        if self.mod_theme_override.is_none() { return }
        self.mod_theme_override = None;
        self.refresh_scene_theme();
        self.note_theme_override_origin("user", None);
    }

    pub(crate) fn emit_mod_playback_seeked(&mut self, position: f64) {
        if let Some(mods) = self.mods.as_mut() {
            mods.emit_event("playback.seeked", serde_json::json!({"position":position}));
        }
    }

    fn visualizer_event_signatures(visualizer: &crate::mod_host::ModVisualizerSnapshot) -> std::collections::BTreeMap<String, String> {
        let mut out = std::collections::BTreeMap::new();
        out.insert("mode".to_owned(), visualizer.mode.clone());
        out.insert(
            "animationIntensity".to_owned(),
            crate::mod_host::published_animation_intensity_name(visualizer.animation_intensity).to_owned(),
        );
        out.insert("renderQuality".to_owned(), crate::mod_host::published_render_quality_json(visualizer.render_quality).to_string());
        out.insert("beatEffects".to_owned(), crate::mod_host::published_beat_effects_json(&visualizer.smart_beat).to_string());
        out.insert("background".to_owned(), visualizer.background.clone());
        for mode in &folia_visualizer::folium_metadata::metadata().modes {
            if mode.tuning.is_empty() {
                continue;
            }
            if let Ok(tuning) = crate::mod_host::published_tuning_json(visualizer, &mode.id) {
                out.insert(folia_mods::folium_tuning_event_key(&mode.id), tuning.to_string());
            }
        }
        out
    }

    fn note_theme_override_origin(&mut self, kind: &str, mod_id: Option<String>) {
        self.pending_theme_override_origins.push((kind.to_owned(), mod_id));
    }

    fn emit_mod_visualizer_event(&mut self, name: &str, event: serde_json::Value) {
        if let Some(mods) = self.mods.as_mut() {
            mods.emit_event(name, event);
        }
    }

    fn replace_queue_rows(&mut self, rows: Vec<Track>) {
        if self.queue_undo.is_none() {
            self.queue_undo = Some((self.queue.clone(), self.queue_tracks.clone(), self.queue_index));
        }
        self.queue = rows.iter().map(|track| track.id).collect();
        self.queue_tracks = rows;
        self.queue_revision = self.queue_revision.wrapping_add(1);
    }

    fn mod_replace_queue(&mut self, tracks: Vec<Track>) {
        let playing = self.playback.current().cloned();
        let current = playing.as_ref().and_then(|playing| tracks.iter().position(|track| same_track(track, playing)));
        self.replace_queue_rows(tracks);
        self.queue_index = current;
    }

    /// `Queue::append` / `Queue::insert_next` for full song rows. Incoming
    /// copies already queued move with the insertion, the playing song is
    /// never duplicated, and the current row keeps its identity by position.
    fn mod_insert_queue(&mut self, incoming: Vec<Track>, next: bool) {
        let current_song = self.playback.current().cloned();
        let mut targets: Vec<Track> = Vec::new();
        for item in incoming {
            let is_current = current_song.as_ref().is_some_and(|current| same_track(current, &item));
            if !is_current && !targets.iter().any(|target| same_track(target, &item)) {
                targets.push(item);
            }
        }
        if targets.is_empty() {
            return;
        }
        let current = self.queue_index;
        let rows = (0..self.queue.len()).map(|index| self.mod_queue_track(index)).collect::<Vec<_>>();
        let mut kept = Vec::with_capacity(rows.len() + targets.len());
        let mut next_current = None;
        for (index, item) in rows.into_iter().enumerate() {
            if Some(index) == current {
                next_current = Some(kept.len());
            } else if targets.iter().any(|target| same_track(target, &item)) {
                continue;
            }
            kept.push(item);
        }
        if next {
            let at = next_current.map_or(0, |index| index + 1);
            let tail = kept.split_off(at.min(kept.len()));
            kept.extend(targets);
            kept.extend(tail);
        } else {
            kept.extend(targets);
        }
        self.replace_queue_rows(kept);
        self.queue_index = next_current;
    }

    /// Upstream `play_inserted_now`: an already queued song jumps in place;
    /// otherwise it is inserted after the current row and selected.
    pub(crate) fn mod_play_inserted_now(&mut self, track: Track) {
        if let Some(index) = (0..self.queue.len()).find(|index| same_track(&self.mod_queue_track(*index), &track)) {
            self.play_queue_position(index);
            return;
        }
        self.mod_insert_queue(vec![track.clone()], true);
        let Some(index) = (0..self.queue.len()).find(|index| same_track(&self.mod_queue_track(*index), &track)) else {
            return;
        };
        self.queue_index = Some(index);
        self.play_queue_current();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use folia_core::OnlineId;
    use folia_shell_rune::shared::ShellShared;

    fn online_track(id: &str, title: &str) -> Track {
        let online = OnlineId { provider: "fixture".to_owned(), id: id.to_owned() };
        Track {
            id: online.track_id(),
            title: title.to_owned(),
            duration: 100.0,
            online: Some(online),
            ..Track::default()
        }
    }

    fn state() -> AppState {
        AppState::new(ShellShared::new())
    }

    #[test]
    fn insert_next_keeps_full_online_rows_parallel_to_queue_ids() {
        let mut state = state();
        let one = online_track("one", "one");
        let two = online_track("two", "two");
        let inserted = online_track("inserted", "inserted");
        state.mod_replace_queue(vec![one.clone(), two.clone()]);
        state.queue_index = Some(0);
        state.playback.set_track(Some(one));
        let revision = state.queue_revision;

        state.mod_insert_queue(vec![inserted.clone()], true);

        assert_eq!(state.queue.len(), 3);
        assert_eq!(state.queue_tracks.len(), 3);
        assert_eq!(state.queue_tracks[1].online.as_ref().map(|online| online.id.as_str()), Some("inserted"));
        assert!(state.queue_revision > revision);
    }

    #[test]
    fn play_inserted_now_selects_online_song_without_library_membership() {
        let mut state = state();
        let queued = online_track("queued", "queued");
        let inserted = online_track("new", "new");
        state.mod_replace_queue(vec![queued]);
        state.queue_index = Some(0);

        state.mod_play_inserted_now(inserted.clone());

        assert_eq!(state.queue_index, Some(1));
        assert_eq!(state.playback.current().map(|track| track.id), Some(inserted.id));
    }

    #[test]
    fn replace_queue_repins_current_by_online_identity() {
        let mut state = state();
        let first = online_track("same", "first title");
        let replacement = online_track("same", "replacement title");
        state.playback.set_track(Some(first));

        state.mod_replace_queue(vec![online_track("other", "other"), replacement]);

        assert_eq!(state.queue_index, Some(1));
    }

    #[test]
    fn snapshot_keys_distinguish_online_songs_with_zero_local_ids() {
        let mut state = state();
        state.playback.set_track(Some(Track { id: 0, title: "zero".to_owned(), online: Some(OnlineId { provider: "fixture".to_owned(), id: "one".to_owned() }), ..Track::default() }));
        let one = state.mod_snapshot_key();
        state.playback.set_track(Some(Track { id: 0, title: "zero".to_owned(), online: Some(OnlineId { provider: "fixture".to_owned(), id: "two".to_owned() }), ..Track::default() }));
        assert_ne!(one.current, state.mod_snapshot_key().current);
    }

    #[test]
    fn lyric_time_seeks_convert_through_the_track_offset() {
        let mut state = state();
        state.playback.lyric_offset = 1.5;
        state.mod_host_command(ModHostCommand::SeekToLyricTime(10.0));
        assert_eq!(state.playback.status().position, 8.5);
        state.mod_host_command(ModHostCommand::Seek(10.0));
        assert_eq!(state.playback.status().position, 10.0);
    }

    #[test]
    fn accepted_replace_queue_remembers_its_writer_for_one_event() {
        let mut state = state();
        let revision = state.queue_revision;
        state.mod_host_command(ModHostCommand::ReplaceQueue("writer.mod".to_owned(), vec![online_track("one", "one")]));
        assert_eq!(state.mod_queue_writer, Some((revision + 1, "writer.mod".to_owned())));
    }

    #[test]
    fn mod_visualizer_writes_enter_the_upstream_event_batch() {
        let mut state = state();
        state.mod_host_command(ModHostCommand::SetBackground("writer.mod".to_owned(), "monet".to_owned()));
        assert!(state.mod_visualizer_task_events.flush_queued());
        state.mod_host_command(ModHostCommand::SetVisualizerMode("writer.mod".to_owned(), "tempera".to_owned()));
        assert_eq!(state.pending_visualizer_mode_origin.as_deref(), Some("writer.mod"));
    }

    #[test]
    fn partita_mod_tuning_takes_the_crossed_end_along() {
        let mut state = state();
        let mut patch = std::collections::BTreeMap::new();
        patch.insert("staggerMin".to_owned(), serde_json::json!(120.0));
        state.mod_host_command(ModHostCommand::SetVisualizerTuning("writer.mod".to_owned(), "partita".to_owned(), patch));
        let style = folia_visualizer::Style::from_id("partita").unwrap();
        let values = state.settings.tuning_of(style);
        let manifest = style.manifest();
        assert_eq!(values.number(manifest, "staggerMin"), 120.0);
        assert_eq!(values.number(manifest, "staggerMax"), 120.0);

        let mut patch = std::collections::BTreeMap::new();
        patch.insert("staggerMax".to_owned(), serde_json::json!(10.0));
        state.mod_host_command(ModHostCommand::SetVisualizerTuning("writer.mod".to_owned(), "partita".to_owned(), patch));
        let values = state.settings.tuning_of(style);
        assert_eq!(values.number(manifest, "staggerMin"), 10.0);
        assert_eq!(values.number(manifest, "staggerMax"), 10.0);
    }

    #[test]
    fn folium_toast_enters_the_status_stack() {
        let mut state = state();
        state.mod_host_command(ModHostCommand::Toast("hello".to_owned(), Some("success".to_owned()), Some(1200)));
        let snapshot = state.status_messages.snapshot();
        assert_eq!(snapshot.entries.len(), 1);
        assert_eq!(snapshot.entries[0].message.kind, "success");
        assert_eq!(snapshot.entries[0].message.text, "hello");
        assert_eq!(snapshot.entries[0].message.duration_ms, Some(1200));
    }

    #[test]
    fn status_toast_expires_after_its_duration() {
        let mut state = state();
        state.mod_host_command(ModHostCommand::Toast("hello".to_owned(), None, Some(1)));
        state.pump_status_messages();
        let entry = state.status_messages.snapshot().entries[0].clone();
        state.status_message_clocks.insert(
            entry.key.clone(),
            (entry.revision, std::time::Instant::now() - std::time::Duration::from_millis(5)),
        );
        state.pump_status_messages();
        assert!(state.status_messages.snapshot().entries.is_empty());
    }

    #[test]
    fn equalizer_takeover_is_announced_once_per_owning_mod() {
        let mut state = state();
        state.mod_host_command(ModHostCommand::ApplyEqualizerCurve("eq.mod".to_owned(), [1.0; 10]));
        let snapshot = state.status_messages.snapshot();
        assert_eq!(snapshot.entries.len(), 1);
        assert!(snapshot.entries[0].message.text.contains("eq.mod"));
        let revision = snapshot.entries[0].revision;
        state.mod_host_command(ModHostCommand::ApplyEqualizerCurve("eq.mod".to_owned(), [2.0; 10]));
        let snapshot = state.status_messages.snapshot();
        assert_eq!(snapshot.entries.len(), 1);
        assert_eq!(snapshot.entries[0].revision, revision);
    }

    #[test]
    fn append_moves_existing_copy_to_the_tail_once() {
        let mut state = state();
        let one = online_track("one", "one");
        let two = online_track("two", "two");
        let three = online_track("three", "three");
        state.mod_replace_queue(vec![one.clone(), two.clone(), three.clone()]);
        state.queue_index = Some(0);
        state.playback.set_track(Some(one.clone()));

        state.mod_insert_queue(vec![two.clone(), two.clone()], false);

        let ids = state.queue_tracks.iter().filter_map(|track| track.online.as_ref()).map(|online| online.id.as_str()).collect::<Vec<_>>();
        assert_eq!(ids, vec!["one", "three", "two"]);
    }
}
