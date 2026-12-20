use folia_app_rune::obs_host::ObsHost;
use folia_store::ObsSettings;

#[test]
fn obs_host_starts_only_when_enabled_and_persists_generated_token_shape() {
    let root = std::env::temp_dir().join(format!("folia-app-rune-obs-host-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).unwrap();
    let mut settings = ObsSettings { browser_source_port: 0, ..ObsSettings::default() }.normalized();
    assert_eq!(settings.browser_source_port, folia_store::DEFAULT_OBS_BROWSER_SOURCE_PORT);
    let mut host = ObsHost::new();
    assert!(!host.sync(&mut settings, Some(&root)));
    assert!(host.server().is_none());

    // Use the server's ephemeral-port extension for the integration test; production keeps upstream's configured port.
    settings.browser_source_port = 0;
    settings.browser_source_enabled = true;
    assert!(host.sync(&mut settings, Some(&root)));
    let server = host.server().expect("enabled host starts");
    assert_eq!(Some(server.token()), settings.browser_source_token);
    assert_eq!(server.token().len(), 43);
    assert!(server.status().enabled);
    assert!(root.join("obs-overlay/index.html").is_file());

    // A second sync keeps the running server and does not rotate the persisted token.
    let token = settings.browser_source_token.clone().unwrap();
    assert!(!host.sync(&mut settings, Some(&root)));
    assert_eq!(settings.browser_source_token.as_deref(), Some(token.as_str()));

    settings.browser_source_enabled = false;
    assert!(!host.sync(&mut settings, Some(&root)));
    assert!(host.server().is_none());
    let _ = std::fs::remove_dir_all(&root);
}
