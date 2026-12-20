use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::{HashMap, HashSet};

use crate::date::parse_js_date_ms;
use crate::{
    SyncThemeBucketSummary, SyncedThemeRecord, ThemeBucketInput, ThemeSyncRegistryRecord, build_theme_bucket_summaries,
    get_theme_bucket_id, get_theme_cache_key_from_fingerprint, sanitize_dual_theme,
};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ThemeSyncWatermark {
    pub remote_themes_updated_at: Option<String>,
    pub remote_theme_count: i64,
    pub local_registry_signature: String,
}

/// `isRemoteNewer`, including JavaScript truthiness and invalid-date comparison behavior for the
/// ISO date forms sync records use.
pub fn is_remote_newer(remote_updated_at: Option<&str>, local_updated_at: Option<&str>) -> bool {
    let Some(remote) = remote_updated_at.filter(|value| !value.is_empty()) else { return false };
    let Some(local) = local_updated_at.filter(|value| !value.is_empty()) else { return true };
    match (parse_js_date_ms(remote), parse_js_date_ms(local)) {
        (Some(remote), Some(local)) => remote > local,
        _ => false,
    }
}

fn utf16_cmp(left: &str, right: &str) -> std::cmp::Ordering {
    left.encode_utf16().cmp(right.encode_utf16())
}

fn source_name(source: crate::SyncedThemeSource) -> &'static str {
    match source {
        crate::SyncedThemeSource::Manual => "manual",
        crate::SyncedThemeSource::Auto => "auto",
        crate::SyncedThemeSource::Fallback => "fallback",
        crate::SyncedThemeSource::Edited => "edited",
    }
}

/// `getLocalThemeRegistrySignature`: UTF-16 FNV over sorted registry tokens.
pub fn get_local_theme_registry_signature(records: &[ThemeSyncRegistryRecord]) -> String {
    let mut tokens = records
        .iter()
        .map(|record| {
            format!(
                "{}\0{}\0{}\0{}",
                record.fingerprint,
                record.cache_key,
                record.updated_at,
                source_name(record.source)
            )
        })
        .collect::<Vec<_>>();
    tokens.sort_by(|left, right| utf16_cmp(left, right));

    let mut hash = 2_166_136_261_u32;
    for token in &tokens {
        for unit in token.encode_utf16() {
            hash ^= u32::from(unit);
            hash = hash.wrapping_mul(16_777_619);
        }
    }
    let mut latest_updated_at = String::new();
    for record in records {
        if utf16_cmp(&record.updated_at, &latest_updated_at).is_gt() {
            latest_updated_at = record.updated_at.clone();
        }
    }
    format!("{}:{latest_updated_at}:{hash}", records.len())
}

pub fn are_theme_buckets_equal(left: &SyncThemeBucketSummary, right: &SyncThemeBucketSummary) -> bool {
    left.count == right.count && left.hash == right.hash && left.updated_at == right.updated_at
}

fn sanitized_json_string(theme: &Value) -> String {
    serde_json::to_string(&sanitize_dual_theme(theme)).unwrap_or_default()
}

/// `areDualThemesEqual`; both sides pass through the same upstream sanitizer before comparison.
pub fn are_dual_themes_equal(left: &Value, right: &Value) -> bool {
    sanitized_json_string(left) == sanitized_json_string(right)
}

pub fn is_theme_watermark_fresh(
    watermark: Option<&ThemeSyncWatermark>,
    remote_themes_updated_at: Option<&str>,
    remote_theme_count: i64,
    local_registry_signature: &str,
) -> bool {
    let Some(watermark) = watermark else { return false };
    watermark.remote_themes_updated_at.as_deref() == remote_themes_updated_at
        && watermark.remote_theme_count == remote_theme_count
        && watermark.local_registry_signature == local_registry_signature
}

#[derive(Debug, Clone, PartialEq)]
pub struct ThemeSyncPlanInput {
    pub configured: bool,
    pub remote_themes_updated_at: Option<String>,
    pub remote_theme_count: i64,
    pub watermark: Option<ThemeSyncWatermark>,
    pub local_records: Vec<ThemeSyncRegistryRecord>,
    pub remote_buckets: Vec<SyncThemeBucketSummary>,
    /// Remote rows fetched for the diff buckets, in server response order.
    pub remote_records: Vec<SyncedThemeRecord>,
    /// Local cache themes by registry cache key. Values stay dynamic because cache content is
    /// sanitized only when it is uploaded or compared, exactly like upstream.
    pub cache_themes: HashMap<String, Value>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ThemeSyncPlanOutput {
    pub uploaded_count: usize,
    pub downloaded_count: usize,
    pub checked_local_theme_count: usize,
    pub diff_bucket_count: usize,
    pub skipped_remote_theme_scan: bool,
    pub diff_bucket_ids: Vec<u32>,
    pub upload_batches: Vec<Vec<SyncedThemeRecord>>,
    pub downloads: Vec<(String, crate::SyncDualTheme, ThemeSyncRegistryRecord)>,
    /// Registry rows written for downloads and for local rows whose theme already equals remote.
    pub registry_upserts: Vec<ThemeSyncRegistryRecord>,
    pub watermark_write: Option<ThemeSyncWatermark>,
}

fn empty_plan(checked: usize, skipped: bool) -> ThemeSyncPlanOutput {
    ThemeSyncPlanOutput {
        uploaded_count: 0,
        downloaded_count: 0,
        checked_local_theme_count: checked,
        diff_bucket_count: 0,
        skipped_remote_theme_scan: skipped,
        diff_bucket_ids: Vec::new(),
        upload_batches: Vec::new(),
        downloads: Vec::new(),
        registry_upserts: Vec::new(),
        watermark_write: None,
    }
}

fn upsert_record(records: &mut Vec<ThemeSyncRegistryRecord>, record: ThemeSyncRegistryRecord) {
    if let Some(existing) = records.iter_mut().find(|existing| existing.fingerprint == record.fingerprint) {
        *existing = record;
    } else {
        records.push(record);
    }
}

fn empty_remote_bucket(bucket_id: u32) -> SyncThemeBucketSummary {
    SyncThemeBucketSummary { bucket_id, count: 0, hash: "0".to_owned(), updated_at: None }
}

/// Pure decision core of `pushMissingLocalThemesToRemote`. I/O order is represented as explicit
/// download/upload/upsert/watermark actions; callers execute them against cache, registry, and the
/// sync client in the same order.
pub fn plan_missing_local_theme_sync(input: &ThemeSyncPlanInput) -> ThemeSyncPlanOutput {
    if !input.configured {
        return empty_plan(0, true);
    }
    let local_records = input.local_records.clone();
    let local_registry_signature = get_local_theme_registry_signature(&local_records);
    if is_theme_watermark_fresh(
        input.watermark.as_ref(),
        input.remote_themes_updated_at.as_deref(),
        input.remote_theme_count,
        &local_registry_signature,
    ) {
        return empty_plan(local_records.len(), true);
    }

    let local_inputs = local_records
        .iter()
        .map(|record| ThemeBucketInput {
            fingerprint: record.fingerprint.clone(),
            updated_at: record.updated_at.clone(),
        })
        .collect::<Vec<_>>();
    let local_buckets = build_theme_bucket_summaries(&local_inputs);
    let remote_bucket_map =
        input.remote_buckets.iter().map(|bucket| (bucket.bucket_id, bucket.clone())).collect::<HashMap<_, _>>();
    let diff_bucket_ids = local_buckets
        .iter()
        .filter(|bucket| {
            let empty = empty_remote_bucket(bucket.bucket_id);
            !are_theme_buckets_equal(bucket, remote_bucket_map.get(&bucket.bucket_id).unwrap_or(&empty))
        })
        .map(|bucket| bucket.bucket_id)
        .collect::<Vec<_>>();
    if diff_bucket_ids.is_empty() {
        let mut output = empty_plan(local_records.len(), true);
        output.watermark_write = Some(ThemeSyncWatermark {
            remote_themes_updated_at: input.remote_themes_updated_at.clone(),
            remote_theme_count: input.remote_theme_count,
            local_registry_signature,
        });
        return output;
    }

    let diff_bucket_set = diff_bucket_ids.iter().copied().collect::<HashSet<_>>();
    let affected_local_records = local_records
        .iter()
        .filter(|record| diff_bucket_set.contains(&(get_theme_bucket_id(&record.fingerprint) as u32)))
        .cloned()
        .collect::<Vec<_>>();
    let remote_record_map = input
        .remote_records
        .iter()
        .map(|record| (record.fingerprint.clone(), record.clone()))
        .collect::<HashMap<_, _>>();
    let local_record_map =
        local_records.iter().map(|record| (record.fingerprint.clone(), record.clone())).collect::<HashMap<_, _>>();

    let mut downloads = Vec::new();
    for remote_record in &input.remote_records {
        if let Some(local_record) = local_record_map.get(&remote_record.fingerprint) {
            if !is_remote_newer(Some(&remote_record.updated_at), Some(&local_record.updated_at)) {
                continue;
            }
        }
        let cache_key = local_record_map
            .get(&remote_record.fingerprint)
            .map(|record| record.cache_key.clone())
            .unwrap_or_else(|| get_theme_cache_key_from_fingerprint(&remote_record.fingerprint));
        let theme_value = serde_json::to_value(&remote_record.theme).unwrap_or(Value::Null);
        let theme = sanitize_dual_theme(&theme_value);
        let registry_record = ThemeSyncRegistryRecord {
            fingerprint: remote_record.fingerprint.clone(),
            cache_key: cache_key.clone(),
            updated_at: remote_record.updated_at.clone(),
            source: remote_record.source,
        };
        downloads.push((cache_key, theme, registry_record));
    }

    let mut registry_upserts = downloads.iter().map(|(_, _, record)| record.clone()).collect::<Vec<_>>();
    let mut upload_entries = Vec::new();
    for record in &affected_local_records {
        let remote_record = remote_record_map.get(&record.fingerprint);
        if let Some(remote_record) = remote_record {
            if !is_remote_newer(Some(&record.updated_at), Some(&remote_record.updated_at)) {
                continue;
            }
        }
        let Some(theme) = input.cache_themes.get(&record.cache_key) else { continue };
        if let Some(remote_record) = remote_record {
            let remote_theme = serde_json::to_value(&remote_record.theme).unwrap_or(Value::Null);
            if are_dual_themes_equal(theme, &remote_theme) {
                registry_upserts.push(ThemeSyncRegistryRecord {
                    updated_at: remote_record.updated_at.clone(),
                    source: remote_record.source,
                    ..record.clone()
                });
                continue;
            }
        }
        upload_entries.push(SyncedThemeRecord {
            fingerprint: record.fingerprint.clone(),
            theme: sanitize_dual_theme(theme),
            updated_at: record.updated_at.clone(),
            source: record.source,
        });
    }

    let mut watermark_write = None;
    if upload_entries.is_empty() {
        let mut next_local_records = local_records.clone();
        for record in &registry_upserts {
            upsert_record(&mut next_local_records, record.clone());
        }
        let next_inputs = next_local_records
            .iter()
            .map(|record| ThemeBucketInput {
                fingerprint: record.fingerprint.clone(),
                updated_at: record.updated_at.clone(),
            })
            .collect::<Vec<_>>();
        let next_local_buckets = build_theme_bucket_summaries(&next_inputs);
        let buckets_now_equal = diff_bucket_ids.iter().all(|bucket_id| {
            remote_bucket_map
                .get(bucket_id)
                .is_some_and(|remote| are_theme_buckets_equal(&next_local_buckets[*bucket_id as usize], remote))
        });
        if buckets_now_equal {
            watermark_write = Some(ThemeSyncWatermark {
                remote_themes_updated_at: input.remote_themes_updated_at.clone(),
                remote_theme_count: input.remote_theme_count,
                local_registry_signature: get_local_theme_registry_signature(&next_local_records),
            });
        }
    }

    ThemeSyncPlanOutput {
        uploaded_count: upload_entries.len(),
        downloaded_count: downloads.len(),
        checked_local_theme_count: local_records.len(),
        diff_bucket_count: diff_bucket_ids.len(),
        skipped_remote_theme_scan: false,
        diff_bucket_ids,
        upload_batches: upload_entries.chunks(100).map(|chunk| chunk.to_vec()).collect(),
        downloads,
        registry_upserts,
        watermark_write,
    }
}
