use folia_shell_rune::shared::ShellShared;

const PNG_1X1: &[u8] = &[
    137, 80, 78, 71, 13, 10, 26, 10, 0, 0, 0, 13, 73, 72, 68, 82, 0, 0, 0, 1, 0, 0, 0, 1, 8, 6, 0, 0, 0, 31, 21, 196,
    137, 0, 0, 0, 13, 73, 68, 65, 84, 120, 218, 99, 252, 207, 192, 80, 15, 0, 4, 133, 1, 128, 132, 169, 140, 33, 0, 0,
    0, 0, 73, 69, 78, 68, 174, 66, 96, 130,
];
const GIF_1X1_PREFIX: &[u8] = &[71, 73, 70, 56, 57, 97, 1, 0, 1, 0, 0, 0, 0, 44, 0, 0, 0, 0, 1, 0, 1, 0, 0];

fn configure_uploaded_assets(root: &std::path::Path, state: &mut folia_app_rune::state::AppState) {
    let background = root.join("background.png");
    let portrait = root.join("portrait.gif");
    std::fs::write(&background, PNG_1X1).unwrap();
    std::fs::write(&portrait, GIF_1X1_PREFIX).unwrap();

    let mut background_table = toml::map::Map::new();
    background_table.insert("path".to_owned(), toml::Value::String(background.to_string_lossy().into_owned()));
    state.settings.visualizer.tables.insert("custom_background_image".to_owned(), toml::Value::Table(background_table));
    let mut nomand = toml::map::Map::new();
    nomand.insert("imageSource".to_owned(), toml::Value::String("uploaded-global".to_owned()));
    state.settings.visualizer.tables.insert("nomand_background_tuning".to_owned(), toml::Value::Table(nomand));

    let mut monet = state.settings.tuning_of(folia_visualizer::Style::Monet);
    let manifest = folia_visualizer::Style::Monet.manifest();
    monet.set_choice(manifest, "portraitSource", "custom");
    monet.set_path(manifest, "portraitPath", Some(&portrait.to_string_lossy()));
    state.settings.visualizer.insert_style(manifest.storage_key, monet.to_table(manifest), manifest.older_keys);
}

#[test]
fn host_builds_obs_css_from_uploaded_file_assets() {
    let root = std::env::temp_dir().join(format!("folia-obs-css-host-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).unwrap();
    let mut state = folia_app_rune::state::AppState::with_settings(
        ShellShared::new(),
        folia_app_rune::settings::AppSettings::in_memory(),
    );
    assert!(!state.has_uploaded_obs_asset());
    assert!(state.build_obs_custom_css().is_none());

    configure_uploaded_assets(&root, &mut state);
    assert!(state.has_uploaded_obs_asset());
    let result = state.build_obs_custom_css().expect("selected uploaded assets produce CSS");
    assert!(result.css.contains("--folia-obs-custom-bg: url(\"data:image/jpeg;base64,"), "{}", result.css);
    assert!(result.css.contains("--folia-obs-custom-portrait: url(\"data:image/gif;base64,"), "{}", result.css);
    assert_eq!(result.degraded_gif_count, 0);

    let _ = std::fs::remove_dir_all(&root);
}
