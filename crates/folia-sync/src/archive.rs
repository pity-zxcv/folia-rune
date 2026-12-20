use std::collections::BTreeMap;
use std::io::{Cursor, Read, Write};

use serde_json::{Value, json};
use thiserror::Error;
use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, ZipArchive, ZipWriter};

use crate::schema::parse_sync_library_export_bundle;
use crate::types::{SYNC_SCHEMA_VERSION, SyncLibraryExportBundle};

pub const ARCHIVE_KIND: &str = "folia-sync-zip";

#[derive(Debug, Error)]
pub enum SyncArchiveError {
    #[error("Invalid Folia sync zip export")]
    Invalid,
    #[error("cannot write sync zip export")]
    Write,
}

fn encode_json(value: &Value) -> Result<Vec<u8>, SyncArchiveError> {
    serde_json::to_string_pretty(value).map_err(|_| SyncArchiveError::Write).map(String::into_bytes)
}

pub fn create_sync_library_zip(bundle: &SyncLibraryExportBundle) -> Result<Vec<u8>, SyncArchiveError> {
    let mut files: Vec<(String, Vec<u8>)> = vec![
        (
            "meta.json".to_owned(),
            encode_json(&json!({
                "kind": ARCHIVE_KIND,
                "schemaVersion": SYNC_SCHEMA_VERSION,
                "exportedAt": bundle.exported_at,
            }))?,
        ),
        (
            "themes/themes.json".to_owned(),
            encode_json(&serde_json::to_value(&bundle.themes).map_err(|_| SyncArchiveError::Write)?)?,
        ),
    ];
    if let Some(settings) = &bundle.settings {
        files.push((
            "settings/current.json".to_owned(),
            encode_json(&serde_json::to_value(settings).map_err(|_| SyncArchiveError::Write)?)?,
        ));
    }

    let mut cursor = Cursor::new(Vec::new());
    {
        let mut writer = ZipWriter::new(&mut cursor);
        let options =
            SimpleFileOptions::default().compression_method(CompressionMethod::Deflated).compression_level(Some(6));
        for (path, bytes) in files {
            writer.start_file(path, options).map_err(|_| SyncArchiveError::Write)?;
            writer.write_all(&bytes).map_err(|_| SyncArchiveError::Write)?;
        }
        writer.finish().map_err(|_| SyncArchiveError::Write)?;
    }
    Ok(cursor.into_inner())
}

fn parse_zip_json(files: &BTreeMap<String, Vec<u8>>, path: &str) -> Value {
    files.get(path).and_then(|bytes| serde_json::from_slice::<Value>(bytes).ok()).unwrap_or(Value::Null)
}

pub fn read_sync_library_zip(bytes: &[u8]) -> Result<SyncLibraryExportBundle, SyncArchiveError> {
    let mut archive = ZipArchive::new(Cursor::new(bytes)).map_err(|_| SyncArchiveError::Invalid)?;
    let mut files = BTreeMap::new();
    for index in 0..archive.len() {
        let mut file = archive.by_index(index).map_err(|_| SyncArchiveError::Invalid)?;
        if file.is_dir() {
            continue;
        }
        let mut data = Vec::new();
        file.read_to_end(&mut data).map_err(|_| SyncArchiveError::Invalid)?;
        files.insert(file.name().to_owned(), data);
    }

    let meta = parse_zip_json(&files, "meta.json");
    if meta.get("kind").and_then(Value::as_str) != Some(ARCHIVE_KIND)
        || meta.get("schemaVersion").and_then(Value::as_u64) != Some(u64::from(SYNC_SCHEMA_VERSION))
        || meta.get("exportedAt").and_then(Value::as_str).is_none()
    {
        return Err(SyncArchiveError::Invalid);
    }

    let settings = if files.contains_key("settings/current.json") {
        parse_zip_json(&files, "settings/current.json")
    } else {
        Value::Null
    };
    let bundle = parse_sync_library_export_bundle(&json!({
        "kind": "folia-sync-export",
        "schemaVersion": SYNC_SCHEMA_VERSION,
        "exportedAt": meta.get("exportedAt").and_then(Value::as_str).unwrap_or_default(),
        "settings": settings,
        "themes": parse_zip_json(&files, "themes/themes.json"),
    }))
    .ok_or(SyncArchiveError::Invalid)?;
    Ok(bundle)
}
