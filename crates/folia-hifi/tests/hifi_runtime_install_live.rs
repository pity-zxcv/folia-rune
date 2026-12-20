use std::path::PathBuf;

/// Real-network installer verification. Ignored in the ordinary gate because
/// it downloads mpv's official release artifact; run explicitly on a machine
/// where the real install path is being verified.
#[tokio::test]
#[ignore]
async fn downloads_verifies_extracts_and_probes_the_manifested_mpv() {
    let root = std::env::temp_dir().join(format!("folia-hifi-install-test-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).unwrap();
    let result = folia_hifi::install_runtime(root.clone(), std::env::consts::OS).await;
    assert!(result.ok, "install failed: {result:?}");
    let executable: PathBuf = result.executable_path.unwrap();
    assert!(executable.is_file(), "missing executable: {executable:?}");
    let _ = std::fs::remove_dir_all(&root);
}
