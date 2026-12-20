//! Raw lyric-file byte decoding from upstream `lyricFileDecoding.ts` and
//! `@folia/folium-source-kit/krcDecrypt.ts`.

use std::io::Read;

use flate2::read::ZlibDecoder;

const KRC_MAGIC: [u8; 4] = [0x6b, 0x72, 0x63, 0x31];
const KRC_KEY: [u8; 16] = [64, 71, 97, 119, 94, 50, 116, 71, 81, 54, 49, 45, 206, 210, 110, 105];

fn starts_with(bytes: &[u8], prefix: &[u8]) -> bool {
    bytes.len() >= prefix.len() && bytes[..prefix.len()] == *prefix
}

pub fn is_encrypted_krc(bytes: &[u8]) -> bool { starts_with(bytes, &KRC_MAGIC) }

fn decode_utf16(bytes: &[u8], little_endian: bool) -> String {
    let mut units = Vec::with_capacity(bytes.len() / 2);
    for pair in bytes.chunks_exact(2) {
        units.push(if little_endian { u16::from_le_bytes([pair[0], pair[1]]) } else { u16::from_be_bytes([pair[0], pair[1]]) });
    }
    String::from_utf16_lossy(&units)
}

/// BOM-aware browser `TextDecoder` order: UTF BOMs win, strict UTF-8 is
/// tried next, then GB18030, with lossy UTF-8 as the final fallback.
pub fn decode_lyric_text(bytes: &[u8]) -> String {
    if starts_with(bytes, &[0xef, 0xbb, 0xbf]) { return String::from_utf8_lossy(&bytes[3..]).into_owned(); }
    if starts_with(bytes, &[0xff, 0xfe]) { return decode_utf16(&bytes[2..], true); }
    if starts_with(bytes, &[0xfe, 0xff]) { return decode_utf16(&bytes[2..], false); }
    if let Ok(text) = std::str::from_utf8(bytes) { return text.to_owned(); }
    encoding_rs::GB18030.decode(bytes).0.into_owned()
}

fn normalize_line_endings(text: &str) -> String {
    text.replace("\r\n", "\n").replace('\r', "\n")
}

pub fn krc_decrypt(encrypted_bytes: &[u8]) -> Result<String, String> {
    if encrypted_bytes.len() <= 4 { return Err("Invalid KRC data: too short".to_owned()); }
    let data = &encrypted_bytes[4..];
    let decrypted: Vec<u8> = data.iter().enumerate().map(|(index, byte)| byte ^ KRC_KEY[index % KRC_KEY.len()]).collect();
    let mut output = Vec::new();
    ZlibDecoder::new(&decrypted[..]).read_to_end(&mut output).map_err(|error| error.to_string())?;
    Ok(String::from_utf8_lossy(&output).into_owned())
}

pub fn decode_lyric_file_bytes(bytes: &[u8]) -> Result<String, String> {
    let text = if is_encrypted_krc(bytes) { krc_decrypt(bytes)? } else { decode_lyric_text(bytes) };
    Ok(normalize_line_endings(&text))
}
