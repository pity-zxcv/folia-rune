use crate::date::parse_js_date_ms;
use crate::types::SyncThemeBucketSummary;

pub const THEME_BUCKET_COUNT: usize = 256;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ThemeBucketInput {
    pub fingerprint: String,
    pub updated_at: String,
}

/// The upstream FNV-style hash, including its JavaScript UTF-16 code-unit indexing.
pub fn hash_sync_string(value: &str) -> u32 {
    let mut hash = 2_166_136_261_u32;
    for unit in value.encode_utf16() {
        hash ^= u32::from(unit);
        hash = hash.wrapping_mul(16_777_619);
    }
    hash
}

pub fn get_theme_bucket_id(fingerprint: &str) -> usize {
    hash_sync_string(fingerprint) as usize % THEME_BUCKET_COUNT
}

fn empty_bucket(bucket_id: usize) -> SyncThemeBucketSummary {
    SyncThemeBucketSummary {
        bucket_id: u32::try_from(bucket_id).unwrap_or(u32::MAX),
        count: 0,
        hash: "0".to_owned(),
        updated_at: None,
    }
}

pub fn build_theme_bucket_summaries(records: &[ThemeBucketInput]) -> Vec<SyncThemeBucketSummary> {
    let mut buckets: Vec<SyncThemeBucketSummary> = (0..THEME_BUCKET_COUNT).map(empty_bucket).collect();
    let mut hashes = vec![0_u32; THEME_BUCKET_COUNT];

    for record in records {
        let bucket_id = get_theme_bucket_id(&record.fingerprint);
        let Some(bucket) = buckets.get_mut(bucket_id) else { continue };
        bucket.count = bucket.count.saturating_add(1);
        let replace = match bucket.updated_at.as_deref() {
            None => true,
            Some(existing) => match (parse_js_date_ms(&record.updated_at), parse_js_date_ms(existing)) {
                (Some(candidate), Some(existing_ms)) => candidate > existing_ms,
                // JavaScript comparisons with NaN are false, including when the stored date is bad.
                _ => false,
            },
        };
        if replace {
            bucket.updated_at = Some(record.updated_at.clone());
        }
        if let Some(slot) = hashes.get_mut(bucket_id) {
            *slot ^= hash_sync_string(&format!("{}\u{0000}{}", record.fingerprint, record.updated_at));
        }
    }

    for (bucket_id, bucket) in buckets.iter_mut().enumerate() {
        if bucket.count > 0 {
            bucket.hash = hashes.get(bucket_id).copied().unwrap_or_default().to_string();
        }
    }
    buckets
}
