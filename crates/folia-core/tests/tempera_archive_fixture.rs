use std::collections::BTreeMap;

use folia_core::tempera_archive::{
    TemperaArchiveError, TemperaLayerImage, TemperaLayerImageAlign, TemperaLayerImageVerticalAlign,
    build_tempera_archive_entry_path, collect_tempera_archive_entries, create_tempera_image_archive,
    read_tempera_image_archive,
};
use serde::Deserialize;
use serde_json::Value;

#[derive(Deserialize)]
struct EntryPathRow {
    id: String,
    name: String,
    mime: String,
    path: Option<String>,
    error: Option<String>,
}

#[derive(Deserialize)]
struct CollectedRow {
    image: TemperaLayerImage,
    #[serde(rename = "mimeType")]
    mime_type: String,
    #[serde(rename = "bytesHex")]
    bytes_hex: String,
}

#[derive(Deserialize)]
struct Fixture {
    #[serde(rename = "entryPathCases")]
    entry_path_cases: Vec<EntryPathRow>,
    #[serde(rename = "filesHex")]
    files_hex: BTreeMap<String, String>,
    manifest: Vec<Value>,
    collected: Vec<CollectedRow>,
    #[serde(rename = "sampleZipBase64")]
    sample_zip_base64: String,
}

fn decode_hex(s: &str) -> Vec<u8> {
    (0..s.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&s[i..i + 2], 16).unwrap())
        .collect()
}

fn decode_base64(input: &str) -> Vec<u8> {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = Vec::new();
    let mut buf = 0u32;
    let mut bits = 0u8;
    for b in input.bytes() {
        if b == b'=' || b.is_ascii_whitespace() {
            continue;
        }
        let val = TABLE.iter().position(|&c| c == b).unwrap() as u32;
        buf = (buf << 6) | val;
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push(((buf >> bits) & 0xFF) as u8);
        }
    }
    out
}

#[test]
fn tempera_archive_matches_upstream_fixture() {
    let fixture: Fixture = serde_json::from_str(include_str!("temperaArchiveFixture.json")).unwrap();

    for row in &fixture.entry_path_cases {
        let got = build_tempera_archive_entry_path(&row.id, &row.name, &row.mime);
        match (&row.path, &row.error) {
            (Some(exp), None) => assert_eq!(got.unwrap(), *exp),
            (None, Some(exp_err)) => assert_eq!(got.unwrap_err().to_string(), *exp_err),
            _ => panic!("invalid fixture row"),
        }
    }

    let files: BTreeMap<String, Vec<u8>> = fixture
        .files_hex
        .iter()
        .map(|(k, v)| (k.clone(), decode_hex(v)))
        .collect();
    let got_collected = collect_tempera_archive_entries(&files, &fixture.manifest);
    assert_eq!(got_collected.len(), fixture.collected.len());
    for (got, exp) in got_collected.iter().zip(&fixture.collected) {
        assert_eq!(got.image, exp.image);
        assert_eq!(got.mime_type, exp.mime_type);
        assert_eq!(got.bytes, decode_hex(&exp.bytes_hex));
    }

    // Read the actual fflate-generated upstream ZIP!
    let upstream_zip = decode_base64(&fixture.sample_zip_base64);
    let imported = read_tempera_image_archive(&upstream_zip, &[], None).unwrap();
    assert_eq!(imported.entries.len(), 2);
    assert_eq!(imported.skipped, 1);
    assert_eq!(imported.truncated, 0);
    assert_eq!(imported.entries[0].image.id, "p1");
    assert_eq!(imported.entries[0].mime_type, "image/png");
    assert_eq!(imported.entries[1].image.id, "bare-jpg");
    assert_eq!(imported.entries[1].mime_type, "image/jpeg");

    // Truncation when pool is near capacity
    let truncated = read_tempera_image_archive(&upstream_zip, &[], Some(1)).unwrap();
    assert_eq!(truncated.entries.len(), 1);
    assert_eq!(truncated.truncated, 1);

    // Full Rust create -> read round-trip
    let images = vec![
        TemperaLayerImage {
            id: "a1".into(),
            name: "one.png".into(),
            align: TemperaLayerImageAlign::Left,
            vertical_align: TemperaLayerImageVerticalAlign::Top,
            scale: 0.85,
            opacity: 0.9,
        },
        TemperaLayerImage {
            id: "missing".into(),
            name: "gone.png".into(),
            align: TemperaLayerImageAlign::Free,
            vertical_align: TemperaLayerImageVerticalAlign::Bottom,
            scale: 0.7,
            opacity: 1.0,
        },
    ];
    let png = vec![0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A];
    let exported = create_tempera_image_archive(&images, |id| {
        if id == "a1" {
            Some((png.clone(), "image/png".into()))
        } else {
            None
        }
    })
    .unwrap();
    assert_eq!(exported.exported, 1);
    assert_eq!(exported.skipped, 1);

    let rt = read_tempera_image_archive(&exported.bytes, &[], None).unwrap();
    assert_eq!(rt.entries.len(), 1);
    assert_eq!(rt.entries[0].image, images[0]);
    assert_eq!(rt.entries[0].bytes, png);
    assert_eq!(rt.entries[0].mime_type, "image/png");

    // Reject non-Folia zip
    let bad = read_tempera_image_archive(b"not a zip", &[], None);
    assert!(matches!(bad, Err(TemperaArchiveError::Zip(_))));
}
