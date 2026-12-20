use std::io::{Cursor, Read, Write};
use std::path::Path;

/// Upstream production web overlay build, packaged because OBS Browser Source is itself a web/DOM
/// runtime. Generated from folia-major `72aba91dc2cb727eead2769a7adc7b8bb4021517` with
/// `ELECTRON=true ELECTRON_DEV=false vite build`; packaging is an architecture adaptation, not a Rust rewrite.
pub const OBS_OVERLAY_ASSET_ARCHIVE: &[u8] = include_bytes!("../assets/obs-overlay.zip");
pub const OBS_OVERLAY_ASSET_ARCHIVE_SHA256: &str = "ab4bb4865aac92bf1917ac243e56a7e5c4f8932c90a99df1abde2ddea323183e";
pub const OBS_OVERLAY_ASSET_COUNT: usize = 1917;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ObsOverlayAssetInstall {
    pub files: usize,
    pub written: usize,
    pub reused: usize,
    pub bytes: u64,
}

pub fn install_obs_overlay_assets(target_root: &Path) -> std::io::Result<ObsOverlayAssetInstall> {
    install_obs_overlay_assets_from_bytes(target_root, OBS_OVERLAY_ASSET_ARCHIVE)
}

pub fn install_obs_overlay_assets_from_bytes(
    target_root: &Path,
    archive_bytes: &[u8],
) -> std::io::Result<ObsOverlayAssetInstall> {
    let mut archive = zip::ZipArchive::new(Cursor::new(archive_bytes))
        .map_err(|error| std::io::Error::new(std::io::ErrorKind::InvalidData, error))?;
    let mut result = ObsOverlayAssetInstall { files: 0, written: 0, reused: 0, bytes: 0 };
    for index in 0..archive.len() {
        let mut entry =
            archive.by_index(index).map_err(|error| std::io::Error::new(std::io::ErrorKind::InvalidData, error))?;
        let Some(relative) = entry.enclosed_name().map(|path| path.to_path_buf()) else {
            continue;
        };
        if entry.is_dir() {
            continue;
        }
        let target = target_root.join(relative);
        if let Some(parent) = target.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let mut bytes = Vec::with_capacity(entry.size() as usize);
        entry.read_to_end(&mut bytes)?;
        result.files += 1;
        result.bytes += bytes.len() as u64;
        if std::fs::read(&target).is_ok_and(|existing| existing == bytes) {
            result.reused += 1;
        } else {
            std::fs::File::create(&target)?.write_all(&bytes)?;
            result.written += 1;
        }
    }
    Ok(result)
}
