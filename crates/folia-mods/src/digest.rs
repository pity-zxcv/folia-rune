// Content digests used by Folium approval and by the official signature format.

use std::cmp::Ordering;
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};

use icu_normalizer::ComposingNormalizerBorrowed;
use ring::digest::{Context, SHA256};
use walkdir::WalkDir;

pub const DIGEST_MAX_FILES: usize = 2000;
pub const DIGEST_MAX_BYTES: u64 = 96 * 1024 * 1024;
pub const SIGNATURE_FILE: &str = "folium.sig.json";
const IGNORED_FILE_NAMES: [&str; 3] = [".DS_Store", "Thumbs.db", "desktop.ini"];

#[derive(Debug, Clone, thiserror::Error, PartialEq, Eq)]
pub enum DigestError {
    #[error("mod content is unverifiable")]
    Unverifiable,
    #[error("mod content exceeds the digest limits")]
    TooLarge,
    #[error("mod content has a non-unicode or non-normalizable path")]
    InvalidPath,
    #[error("signed mod content contains a symlink")]
    SignedSymlink,
    #[error("signed mod content contains a special file")]
    SignedSpecialFile,
    #[error("signed mod content has duplicate normalized paths")]
    DuplicatePath,
    #[error("mod content cannot be read")]
    Io,
}

struct TreeFile {
    relative: String,
    absolute: PathBuf,
    link: Option<String>,
}

pub fn compute_trust_digest(root: &Path) -> Result<String, DigestError> {
    let files = collect_files(root, false)?;
    let mut hash = Context::new(&SHA256);
    for file in files {
        hash.update(file.relative.as_bytes());
        hash.update(&[0]);
        if let Some(link) = file.link {
            hash.update(b"link:");
            hash.update(link.as_bytes());
        } else {
            update_file(&mut hash, &file.absolute)?;
        }
        hash.update(&[0]);
    }
    Ok(format!("sha256:{}", hex(hash.finish().as_ref())))
}

/// Computes the digest covered by `folium.sig.json`: NFC paths in code-unit order,
/// one `<file sha256> <path>\n` line per file, then the sha256 of those UTF-8 lines.
pub fn compute_signed_digest(root: &Path) -> Result<String, DigestError> {
    let files = collect_files(root, true)?;
    let mut lines = String::new();
    for file in &files {
        lines.push_str(&hash_file(&file.absolute)?);
        lines.push(' ');
        lines.push_str(&file.relative);
        lines.push('\n');
    }
    let digest = ring::digest::digest(&SHA256, lines.as_bytes());
    Ok(format!("sha256:{}", hex(digest.as_ref())))
}

pub fn short_digest(digest: &str) -> &str {
    if digest.len() > 19 { digest.get(7..19).unwrap_or("unknown") } else { "unknown" }
}

fn collect_files(root: &Path, signed: bool) -> Result<Vec<TreeFile>, DigestError> {
    if !root.is_dir() {
        return Err(DigestError::Unverifiable);
    }
    let normalizer = ComposingNormalizerBorrowed::new_nfc();
    let mut files = Vec::new();
    let mut total_bytes = 0_u64;
    for entry in WalkDir::new(root).follow_links(false).contents_first(false) {
        let entry = entry.map_err(|_| DigestError::Io)?;
        if entry.path() == root {
            continue;
        }
        let relative = relative_path(root, entry.path(), signed.then_some(&normalizer))?;
        let file_type = entry.file_type();
        if file_type.is_symlink() {
            if signed {
                return Err(DigestError::SignedSymlink);
            }
            let target = fs::read_link(entry.path()).map_err(|_| DigestError::Io)?;
            files.push(TreeFile {
                relative,
                absolute: entry.path().into(),
                link: Some(target.to_string_lossy().into_owned()),
            });
        } else if file_type.is_dir() {
            continue;
        } else if file_type.is_file() {
            let file_name = entry.file_name().to_str().ok_or(DigestError::InvalidPath)?;
            let normalized_name =
                if signed { normalizer.normalize(file_name).into_owned() } else { file_name.to_owned() };
            if signed && (IGNORED_FILE_NAMES.contains(&normalized_name.as_str()) || relative == SIGNATURE_FILE) {
                continue;
            }
            let size = entry.metadata().map_err(|_| DigestError::Io)?.len();
            total_bytes = total_bytes.saturating_add(size);
            files.push(TreeFile { relative, absolute: entry.path().into(), link: None });
        } else if signed {
            return Err(DigestError::SignedSpecialFile);
        }
        if files.len() > DIGEST_MAX_FILES || total_bytes > DIGEST_MAX_BYTES {
            return Err(DigestError::TooLarge);
        }
    }
    files.sort_by(|left, right| cmp_utf16(&left.relative, &right.relative));
    if signed {
        for index in 1..files.len() {
            if files.get(index).map(|file| &file.relative) == files.get(index - 1).map(|file| &file.relative) {
                return Err(DigestError::DuplicatePath);
            }
        }
    }
    Ok(files)
}

fn relative_path(
    root: &Path,
    path: &Path,
    normalizer: Option<&ComposingNormalizerBorrowed<'_>>,
) -> Result<String, DigestError> {
    let relative = path.strip_prefix(root).map_err(|_| DigestError::InvalidPath)?;
    let mut parts = Vec::new();
    for component in relative.components() {
        let part = component.as_os_str().to_str().ok_or(DigestError::InvalidPath)?;
        parts.push(match normalizer {
            Some(normalizer) => normalizer.normalize(part).into_owned(),
            None => part.to_owned(),
        });
    }
    if parts.is_empty() { Err(DigestError::InvalidPath) } else { Ok(parts.join("/")) }
}

fn cmp_utf16(left: &str, right: &str) -> Ordering {
    left.encode_utf16().cmp(right.encode_utf16())
}

fn update_file(hash: &mut Context, path: &Path) -> Result<(), DigestError> {
    let mut file = fs::File::open(path).map_err(|_| DigestError::Io)?;
    let mut buffer = [0_u8; 64 * 1024];
    loop {
        let read = file.read(&mut buffer).map_err(|_| DigestError::Io)?;
        if read == 0 {
            return Ok(());
        }
        hash.update(buffer.get(..read).unwrap_or(&[]));
    }
}

fn hash_file(path: &Path) -> Result<String, DigestError> {
    let mut hash = Context::new(&SHA256);
    update_file(&mut hash, path)?;
    Ok(hex(hash.finish().as_ref()))
}

fn hex(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        use std::fmt::Write as _;
        let _ = write!(out, "{byte:02x}");
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixture() -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR")).join("fixtures/sample-beta-hello")
    }

    #[test]
    fn signed_digest_matches_the_sample_signature() -> Result<(), Box<dyn std::error::Error>> {
        let digest = compute_signed_digest(&fixture())?;
        assert_eq!(digest, "sha256:3b491bf6fcf0853cf05f217d89e7b26f3d444fefe710c84734be21627da8795d");
        Ok(())
    }

    #[test]
    fn trust_digest_has_the_folia_shape() -> Result<(), Box<dyn std::error::Error>> {
        let digest = compute_trust_digest(&fixture())?;
        assert_eq!(digest, "sha256:aa912bdfa97294ac0471d1c691c071f56ded02141ccdccfe15bc6765bf3b94bb");
        assert_eq!(short_digest(&digest).len(), 12);
        Ok(())
    }
}
