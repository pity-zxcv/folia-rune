// Account-id pseudonym shortening, using JavaScript UTF-16 string units.

pub const ACCOUNT_ID_PREFIX: usize = 12;

pub fn short_account_id(id: &str, keep: Option<usize>) -> String {
    let keep = keep.unwrap_or(ACCOUNT_ID_PREFIX);
    let units: Vec<u16> = id.encode_utf16().collect();
    if units.len() <= keep {
        return id.to_owned();
    }
    let prefix = String::from_utf16_lossy(&units[..keep]);
    format!("{prefix}...")
}
