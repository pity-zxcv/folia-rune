// Trusted table of built-in source rows from electron/modSystem/builtinSources.cjs.

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BuiltinSourceRow {
    pub sources: &'static [&'static str],
    pub store_keys: &'static [&'static str],
    pub partitions: &'static [&'static str],
    pub user_data_dirs: &'static [&'static str],
    pub native: &'static [&'static str],
    pub legacy_cache_dirs: &'static [&'static str],
    pub legacy_media_schemes: &'static [&'static str],
    pub retired: bool,
    pub external_awesome: Option<&'static str>,
}

const EMPTY: &[&str] = &[];

const NETEASE: BuiltinSourceRow = BuiltinSourceRow {
    sources: &["netease"],
    store_keys: EMPTY,
    partitions: EMPTY,
    user_data_dirs: EMPTY,
    native: EMPTY,
    legacy_cache_dirs: EMPTY,
    legacy_media_schemes: EMPTY,
    retired: false,
    external_awesome: Some("folium-netease"),
};
const KUGOU: BuiltinSourceRow = BuiltinSourceRow {
    sources: &["kugou"],
    store_keys: &["KUGOU_API_SESSION_V2", "KUGOU_API_SESSION_V1"],
    partitions: EMPTY,
    user_data_dirs: EMPTY,
    native: EMPTY,
    legacy_cache_dirs: EMPTY,
    legacy_media_schemes: EMPTY,
    retired: false,
    external_awesome: None,
};
const QQ: BuiltinSourceRow = BuiltinSourceRow {
    sources: &["qq"],
    store_keys: &["QQ_API_AUTH_SESSION_V1"],
    partitions: EMPTY,
    user_data_dirs: &["qq-auth-state"],
    native: EMPTY,
    legacy_cache_dirs: EMPTY,
    legacy_media_schemes: EMPTY,
    retired: false,
    external_awesome: None,
};
const BODIAN: BuiltinSourceRow = BuiltinSourceRow {
    sources: &["bodian"],
    store_keys: &["BODIAN_SESSION_V2", "BODIAN_DEVICE_ID"],
    partitions: EMPTY,
    user_data_dirs: EMPTY,
    native: EMPTY,
    legacy_cache_dirs: EMPTY,
    legacy_media_schemes: EMPTY,
    retired: false,
    external_awesome: None,
};
const QISHUI: BuiltinSourceRow = BuiltinSourceRow {
    sources: &["qishui"],
    store_keys: &["QISHUI_SESSION_V1", "QISHUI_DEVICE_ID"],
    partitions: EMPTY,
    user_data_dirs: EMPTY,
    native: EMPTY,
    legacy_cache_dirs: EMPTY,
    legacy_media_schemes: EMPTY,
    retired: true,
    external_awesome: None,
};
const YTM: BuiltinSourceRow = BuiltinSourceRow {
    sources: &["ytm"],
    store_keys: &["YTM_SESSION_V1", "YTM_WEB_SESSION_V1"],
    partitions: &["folia-ytm", "folia-ytm-sandbox"],
    user_data_dirs: &["ytm-sign-in"],
    native: EMPTY,
    legacy_cache_dirs: EMPTY,
    legacy_media_schemes: EMPTY,
    retired: false,
    external_awesome: None,
};
const SPOTIFY: BuiltinSourceRow = BuiltinSourceRow {
    sources: &["spotify"],
    store_keys: &["SPOTIFY_SESSION_V1", "SPOTIFY_SOLOIST_V1", "SPOTIFY_PLAYBACK_V1", "SPOTIFY_DEVICE_ID"],
    partitions: &["folia-spotify"],
    user_data_dirs: &["soloist"],
    native: &["librespot"],
    legacy_cache_dirs: &["spotify"],
    legacy_media_schemes: EMPTY,
    retired: false,
    external_awesome: None,
};
const APPLE_MUSIC: BuiltinSourceRow = BuiltinSourceRow {
    sources: &["appleMusic"],
    store_keys: EMPTY,
    partitions: EMPTY,
    user_data_dirs: &["apple-music-companion"],
    native: &["apple-music-companion"],
    legacy_cache_dirs: EMPTY,
    legacy_media_schemes: EMPTY,
    retired: false,
    external_awesome: None,
};
const FNMUSIC: BuiltinSourceRow = BuiltinSourceRow {
    sources: &["fnmusic"],
    store_keys: &["fnmusic-config", "fnmusic-device-id"],
    partitions: EMPTY,
    user_data_dirs: EMPTY,
    native: EMPTY,
    legacy_cache_dirs: EMPTY,
    legacy_media_schemes: &["folia-fnmusic"],
    retired: false,
    external_awesome: None,
};
const LXMUSIC: BuiltinSourceRow = BuiltinSourceRow {
    sources: &["lxmusic"],
    store_keys: EMPTY,
    partitions: &["folia-lxmusic-sandbox"],
    user_data_dirs: EMPTY,
    native: EMPTY,
    legacy_cache_dirs: EMPTY,
    legacy_media_schemes: EMPTY,
    retired: false,
    external_awesome: None,
};

/// Rows in upstream table order. Order is observable in carried source and
/// legacy-scheme lists, so this is not a B-tree.
pub const BUILTIN_SOURCE_TABLE: &[(&str, BuiltinSourceRow)] = &[
    ("netease", NETEASE),
    ("kugou", KUGOU),
    ("qq", QQ),
    ("bodian", BODIAN),
    ("qishui", QISHUI),
    ("ytm", YTM),
    ("spotify", SPOTIFY),
    ("apple-music", APPLE_MUSIC),
    ("fnmusic", FNMUSIC),
    ("lxmusic", LXMUSIC),
];

fn strings(values: &[&str]) -> Vec<String> {
    values.iter().map(|value| (*value).to_owned()).collect()
}

/// Ownership-resolution shape of one trusted row.
pub fn trusted_source_row(row: &BuiltinSourceRow) -> crate::TrustedSourceRow {
    crate::TrustedSourceRow {
        sources: strings(row.sources),
        store_keys: strings(row.store_keys),
        partitions: strings(row.partitions),
        user_data_dirs: strings(row.user_data_dirs),
        native: strings(row.native),
        legacy_cache_dirs: strings(row.legacy_cache_dirs),
        retired: row.retired,
    }
}

/// mod id -> trusted row, for source ownership resolution.
pub fn trusted_rows_by_mod() -> std::collections::BTreeMap<String, crate::TrustedSourceRow> {
    BUILTIN_SOURCE_TABLE.iter().map(|(mod_id, row)| ((*mod_id).to_owned(), trusted_source_row(row))).collect()
}

/// short source id -> its trusted row, for source ownership resolution.
pub fn trusted_rows_by_source() -> std::collections::BTreeMap<String, crate::TrustedSourceRow> {
    BUILTIN_SOURCE_TABLE
        .iter()
        .flat_map(|(_, row)| row.sources.iter().map(move |source_id| ((*source_id).to_owned(), trusted_source_row(row))))
        .collect()
}

pub fn builtin_source_row(mod_id: &str) -> Option<&'static BuiltinSourceRow> {
    BUILTIN_SOURCE_TABLE.iter().find(|(id, _)| *id == mod_id).map(|(_, row)| row)
}

pub fn is_carried_row(row: &BuiltinSourceRow) -> bool {
    !row.retired && row.external_awesome.is_none()
}

/// Every short source id an installation may carry, in upstream table order.
pub fn builtin_source_ids() -> Vec<&'static str> {
    BUILTIN_SOURCE_TABLE
        .iter()
        .filter(|(_, row)| is_carried_row(row))
        .flat_map(|(_, row)| row.sources.iter().copied())
        .collect()
}

pub fn builtin_mod_of_source(source_id: &str) -> Option<&'static str> {
    BUILTIN_SOURCE_TABLE
        .iter()
        .find(|(_, row)| row.sources.contains(&source_id))
        .map(|(mod_id, _)| *mod_id)
}

/// short source id -> (owning built-in mod id, Awesome-Folia replacement id).
pub fn external_sources() -> Vec<(&'static str, &'static str, Option<&'static str>)> {
    BUILTIN_SOURCE_TABLE
        .iter()
        .filter(|(_, row)| row.external_awesome.is_some())
        .flat_map(|(mod_id, row)| {
            row.sources.iter().map(move |source_id| (*source_id, *mod_id, row.external_awesome))
        })
        .collect()
}

/// Every legacy media scheme with the mod that answers it, in table order.
pub fn builtin_legacy_media_schemes() -> Vec<(&'static str, &'static str)> {
    BUILTIN_SOURCE_TABLE
        .iter()
        .flat_map(|(mod_id, row)| row.legacy_media_schemes.iter().map(move |scheme| (*scheme, *mod_id)))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn table_order_and_row_classes_match_upstream() {
        assert_eq!(
            builtin_source_ids(),
            vec!["kugou", "qq", "bodian", "ytm", "spotify", "appleMusic", "fnmusic", "lxmusic"]
        );
        assert!(builtin_source_row("netease").is_some_and(|row| row.external_awesome == Some("folium-netease")));
        assert!(builtin_source_row("qishui").is_some_and(|row| row.retired));
        assert_eq!(builtin_mod_of_source("appleMusic"), Some("apple-music"));
        assert_eq!(builtin_legacy_media_schemes(), vec![("folia-fnmusic", "fnmusic")]);
    }
}
