use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};

use crate::repository_io::{
    SyncRepositoryError, SyncRepositoryHost, fetch_remote_settings_if_newer, fetch_remote_sync_state,
    list_all_remote_theme_records, merge_local_themes_into_records, push_missing_local_themes_to_remote,
    push_remote_settings, push_sync_library_bundle_to_remote, save_sync_library_bundle_to_local_cache,
};
use crate::{
    SYNC_SCHEMA_VERSION, SyncLibraryExportBundle, SyncProviderConfig, SyncRemoteState, SyncRuntimeStatus,
    SyncStatusState, build_synced_settings_record, is_sync_configured, parse_sync_library_export_bundle,
    plan_apply_synced_visual_settings,
};

fn now_iso() -> String {
    chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Millis, true)
}

fn status(state: SyncStatusState, last_sync_at: Option<String>, last_error: Option<String>) -> SyncRuntimeStatus {
    SyncRuntimeStatus { state, last_sync_at, last_error }
}

/// Coordinator-specific host hooks. Cache/registry/watermark storage comes from `SyncRepositoryHost`;
/// these hooks are the settings-store, localStorage, status-store and DOM-event boundaries upstream reads directly.
pub trait SyncCoordinatorHost: SyncRepositoryHost {
    fn sync_config(&mut self) -> Option<SyncProviderConfig>;
    fn local_settings_updated_at(&mut self) -> Option<String>;
    fn set_local_settings_updated_at(&mut self, updated_at: &str);
    fn read_syncable_settings_state(&mut self) -> Value;
    fn apply_synced_settings_ops(&mut self, ops: &[crate::SyncedSettingsApplyOp]);
    fn set_applying_remote_settings(&mut self, applying: bool);
    fn set_sync_status(&mut self, status: SyncRuntimeStatus);
    fn dispatch_themes_synced_event(&mut self);
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct SyncNowOptions {
    pub sync_themes: Option<bool>,
    pub apply_remote_settings: bool,
    pub push_settings: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SyncNowResult {
    pub uploaded_theme_count: usize,
    pub downloaded_theme_count: usize,
    pub checked_local_theme_count: usize,
    pub diff_bucket_count: usize,
    pub skipped_remote_theme_scan: bool,
    pub applied_remote_settings: bool,
    pub pushed_local_settings: bool,
}

pub async fn test_sync_provider_connection(config: &SyncProviderConfig) -> bool {
    let client = crate::SyncClient::new(config.clone());
    let Ok(response) = client.test_connection().await else { return false };
    response.ok && client.get_remote_state().await.ok().flatten().is_some()
}

fn apply_remote_settings<H: SyncCoordinatorHost>(
    host: &mut H,
    settings: &crate::SyncedVisualSettings,
    updated_at: &str,
) {
    host.set_applying_remote_settings(true);
    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let _state = host.read_syncable_settings_state();
        let ops = plan_apply_synced_visual_settings(settings);
        host.apply_synced_settings_ops(&ops);
        host.set_local_settings_updated_at(updated_at);
    }));
    host.set_applying_remote_settings(false);
    if let Err(payload) = result {
        std::panic::resume_unwind(payload);
    }
}

pub async fn pull_remote_visual_settings<H: SyncCoordinatorHost>(
    host: &mut H,
    remote_state: Option<&SyncRemoteState>,
) -> Result<bool, SyncRepositoryError> {
    let Some(config) = host.sync_config().filter(|config| is_sync_configured(config)) else { return Ok(false) };
    let local_updated_at = host.local_settings_updated_at();
    let Some(remote_settings) =
        fetch_remote_settings_if_newer(&config, local_updated_at.as_deref(), remote_state).await?
    else {
        return Ok(false);
    };

    apply_remote_settings(host, &remote_settings.data, &remote_settings.updated_at);
    Ok(true)
}

async fn push_current_settings<H: SyncCoordinatorHost>(host: &mut H) -> Result<bool, SyncRepositoryError> {
    let Some(config) = host.sync_config().filter(|config| is_sync_configured(config)) else { return Ok(false) };
    let updated_at = now_iso();
    let state = host.read_syncable_settings_state();
    let record = build_synced_settings_record(&state, &updated_at);
    host.set_local_settings_updated_at(&updated_at);
    push_remote_settings(&config, &record, host).await?;
    Ok(true)
}

struct SyncingReset {
    flag: Arc<AtomicBool>,
}

impl Drop for SyncingReset {
    fn drop(&mut self) {
        self.flag.store(false, Ordering::SeqCst);
    }
}

async fn sync_now_inner<H: SyncCoordinatorHost>(
    host: &mut H,
    config: &SyncProviderConfig,
    options: SyncNowOptions,
) -> Result<SyncNowResult, SyncRepositoryError> {
    let remote_state = fetch_remote_sync_state(config).await?;
    let mut theme_sync_result = crate::ThemeSyncPlanOutput {
        uploaded_count: 0,
        downloaded_count: 0,
        checked_local_theme_count: 0,
        diff_bucket_count: 0,
        skipped_remote_theme_scan: true,
        diff_bucket_ids: Vec::new(),
        upload_batches: Vec::new(),
        downloads: Vec::new(),
        registry_upserts: Vec::new(),
        watermark_write: None,
    };
    if options.sync_themes.unwrap_or(true) {
        theme_sync_result = push_missing_local_themes_to_remote(config, host, Some(remote_state.clone())).await?;
    }

    let mut applied_remote_settings = false;
    let mut pushed_local_settings = false;
    if options.apply_remote_settings {
        applied_remote_settings = pull_remote_visual_settings(host, Some(&remote_state)).await?;
    }
    if options.push_settings {
        pushed_local_settings = push_current_settings(host).await?;
    }
    host.set_sync_status(status(SyncStatusState::Success, Some(now_iso()), None));
    let summary = SyncNowResult {
        uploaded_theme_count: theme_sync_result.uploaded_count,
        downloaded_theme_count: theme_sync_result.downloaded_count,
        checked_local_theme_count: theme_sync_result.checked_local_theme_count,
        diff_bucket_count: theme_sync_result.diff_bucket_count,
        skipped_remote_theme_scan: theme_sync_result.skipped_remote_theme_scan,
        applied_remote_settings,
        pushed_local_settings,
    };
    if summary.downloaded_theme_count > 0 {
        host.dispatch_themes_synced_event();
    }
    Ok(summary)
}

/// `syncNow`. The reentrancy token is explicit because safe Rust normally prevents the concurrent
/// re-entry upstream must guard against by mutation of shared module state.
pub async fn sync_now<H: SyncCoordinatorHost>(
    host: &mut H,
    options: SyncNowOptions,
    syncing: Arc<AtomicBool>,
) -> Option<SyncNowResult> {
    if syncing.swap(true, Ordering::SeqCst) {
        return None;
    }
    let _reset = SyncingReset { flag: syncing };
    let Some(config) = host.sync_config().filter(|config| is_sync_configured(config)) else { return None };
    host.set_sync_status(status(SyncStatusState::Syncing, None, None));
    match sync_now_inner(host, &config, options).await {
        Ok(summary) => Some(summary),
        Err(error) => {
            host.set_sync_status(status(SyncStatusState::Error, None, Some(error.to_string())));
            None
        }
    }
}

/// Startup initialization performs the same fire-and-forget default sync upstream starts. In Rust the
/// caller owns the task spawn; awaiting this function is the body of that task.
pub async fn initialize_sync_coordinator<H: SyncCoordinatorHost>(
    host: &mut H,
    syncing: Arc<AtomicBool>,
) -> Option<SyncNowResult> {
    sync_now(host, SyncNowOptions::default(), syncing).await
}

pub async fn export_sync_library_bundle<H: SyncCoordinatorHost>(
    host: &mut H,
) -> Result<SyncLibraryExportBundle, SyncRepositoryError> {
    host.set_sync_status(status(SyncStatusState::Syncing, None, None));
    let result: Result<SyncLibraryExportBundle, SyncRepositoryError> = async {
        let state = host.read_syncable_settings_state();
        let settings = build_synced_settings_record(&state, &now_iso());
        let exported_at = now_iso();
        let remote_themes = if let Some(config) = host.sync_config().filter(|config| is_sync_configured(config)) {
            list_all_remote_theme_records(&config).await?
        } else {
            Vec::new()
        };
        let themes = merge_local_themes_into_records(host, &remote_themes);
        let bundle = SyncLibraryExportBundle {
            kind: "folia-sync-export".to_owned(),
            schema_version: SYNC_SCHEMA_VERSION,
            exported_at: exported_at.clone(),
            settings: Some(settings),
            themes,
        };
        host.set_sync_status(status(SyncStatusState::Success, Some(exported_at), None));
        Ok(bundle)
    }
    .await;
    if result.is_err() {
        host.set_sync_status(status(
            SyncStatusState::Error,
            None,
            result.as_ref().err().map(|error| error.to_string()),
        ));
    }
    result
}

pub fn is_sync_library_export_bundle(value: &Value) -> bool {
    parse_sync_library_export_bundle(value).is_some()
}

pub async fn import_sync_library_bundle<H: SyncCoordinatorHost>(
    host: &mut H,
    bundle: &Value,
    push_remote: Option<bool>,
) -> Result<bool, SyncRepositoryError> {
    let Some(validated) = parse_sync_library_export_bundle(bundle) else {
        return Err(SyncRepositoryError::InvalidSyncExport);
    };
    host.set_sync_status(status(SyncStatusState::Syncing, None, None));
    let result: Result<bool, SyncRepositoryError> = async {
        save_sync_library_bundle_to_local_cache(host, &validated);
        if let Some(settings) = &validated.settings {
            apply_remote_settings(host, &settings.data, &settings.updated_at);
        }
        if push_remote.unwrap_or(true) {
            if let Some(config) = host.sync_config().filter(|config| is_sync_configured(config)) {
                push_sync_library_bundle_to_remote(&config, host, &validated).await?;
            }
        }
        host.set_sync_status(status(SyncStatusState::Success, Some(now_iso()), None));
        Ok(true)
    }
    .await;
    if result.is_err() {
        host.set_sync_status(status(
            SyncStatusState::Error,
            None,
            result.as_ref().err().map(|error| error.to_string()),
        ));
    }
    result
}
