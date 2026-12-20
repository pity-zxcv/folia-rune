use std::io::{Read, Write};

use folia_obs::{
    OBS_OVERLAY_ASSET_ARCHIVE, OBS_OVERLAY_ASSET_ARCHIVE_SHA256, OBS_OVERLAY_ASSET_COUNT, ObsServerConfig,
    ObsServerHandle, install_obs_overlay_assets,
};
use ring::digest;

fn count_files(path: &std::path::Path) -> usize {
    let mut count = 0;
    for entry in std::fs::read_dir(path).unwrap() {
        let path = entry.unwrap().path();
        count += if path.is_dir() { count_files(&path) } else { 1 };
    }
    count
}

#[test]
fn vendored_upstream_overlay_archive_installs_exact_file_tree() {
    let archive_hash = digest::digest(&digest::SHA256, OBS_OVERLAY_ASSET_ARCHIVE);
    assert_eq!(
        archive_hash.as_ref().iter().map(|byte| format!("{byte:02x}")).collect::<String>(),
        OBS_OVERLAY_ASSET_ARCHIVE_SHA256
    );

    let root = std::env::temp_dir().join(format!("folia-obs-overlay-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    let first = install_obs_overlay_assets(&root).unwrap();
    assert_eq!(first.files, OBS_OVERLAY_ASSET_COUNT);
    assert_eq!(first.written, OBS_OVERLAY_ASSET_COUNT);
    assert_eq!(first.reused, 0);
    assert_eq!(count_files(&root), OBS_OVERLAY_ASSET_COUNT);
    let index = std::fs::read_to_string(root.join("index.html")).unwrap();
    assert!(index.contains("<div id=\"root\">"));
    assert!(root.join("runtime-config.js").is_file());
    assert!(root.join("assets").is_dir());

    let second = install_obs_overlay_assets(&root).unwrap();
    assert_eq!(second.files, OBS_OVERLAY_ASSET_COUNT);
    assert_eq!(second.written, 0);
    assert_eq!(second.reused, OBS_OVERLAY_ASSET_COUNT);
    let _ = std::fs::remove_dir_all(root);
}

fn get(port: u16, target: &str) -> Vec<u8> {
    let mut stream = std::net::TcpStream::connect(("127.0.0.1", port)).unwrap();
    write!(stream, "GET {target} HTTP/1.1\r\nHost: 127.0.0.1\r\nConnection: close\r\n\r\n").unwrap();
    let mut bytes = Vec::new();
    stream.read_to_end(&mut bytes).unwrap();
    bytes
}

#[test]
fn vendored_overlay_is_served_through_obs_loopback_contract() {
    let root = std::env::temp_dir().join(format!("folia-obs-overlay-server-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    install_obs_overlay_assets(&root).unwrap();
    let server = ObsServerHandle::start(ObsServerConfig {
        enabled: true,
        port: 0,
        token: Some("tok".to_owned()),
        static_root: root.clone(),
    })
    .unwrap();
    let index = String::from_utf8(get(server.port(), "/obs?obs=1&token=tok")).unwrap();
    assert!(index.starts_with("HTTP/1.1 200"));
    assert!(index.contains("<div id=\"root\">"));

    let disk_index = std::fs::read_to_string(root.join("index.html")).unwrap();
    let marker = "assets/main-";
    let start = disk_index.find(marker).unwrap();
    let end = disk_index[start..].find(".js").map(|offset| start + offset + 3).unwrap();
    let asset_path = &disk_index[start..end];
    let asset = get(server.port(), &format!("/{asset_path}"));
    assert!(asset.starts_with(b"HTTP/1.1 200"));
    assert!(
        asset
            .windows("cache-control: public, max-age=31536000, immutable".len())
            .any(|window| { window == b"cache-control: public, max-age=31536000, immutable" })
    );
    drop(server);
    let _ = std::fs::remove_dir_all(root);
}
