use folia_shell_rune::shared::ShellShared;
use folia_visualizer_rune::image_producer::ImageHostState;

const PNG_1X1: &[u8] = &[
    137, 80, 78, 71, 13, 10, 26, 10, 0, 0, 0, 13, 73, 72, 68, 82, 0, 0, 0, 1, 0, 0, 0, 1, 8, 6, 0, 0, 0, 31, 21, 196,
    137, 0, 0, 0, 13, 73, 68, 65, 84, 120, 218, 99, 252, 207, 192, 80, 15, 0, 4, 133, 1, 128, 132, 169, 140, 33, 0, 0,
    0, 0, 73, 69, 78, 68, 174, 66, 96, 130,
];

fn state_with_upload(path: &std::path::Path, uploaded: bool) -> folia_app_rune::state::AppState {
    let mut state = folia_app_rune::state::AppState::with_settings(
        ShellShared::new(),
        folia_app_rune::settings::AppSettings::in_memory(),
    );
    state.settings.appearance.set_background_mode(Some("nomand"));
    let mut background = toml::map::Map::new();
    background.insert("path".to_owned(), toml::Value::String(path.to_string_lossy().into_owned()));
    state.settings.visualizer.tables.insert("custom_background_image".to_owned(), toml::Value::Table(background));
    let mut nomand = toml::map::Map::new();
    nomand.insert(
        "imageSource".to_owned(),
        toml::Value::String(if uploaded { "uploaded-global" } else { "cover-derived" }.to_owned()),
    );
    state.settings.visualizer.tables.insert("nomand_background_tuning".to_owned(), toml::Value::Table(nomand));
    state
}

fn cover_pixels() -> folia_app_rune::playback::PortraitPixels {
    folia_app_rune::playback::PortraitPixels { width: 2, height: 3, rgba: vec![7; 2 * 3 * 4].into() }
}

#[test]
fn uploaded_background_follows_upstream_source_precedence_in_nomand() {
    let root = std::env::temp_dir().join(format!("folia-upload-bg-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).unwrap();
    let upload_path = root.join("background.png");
    std::fs::write(&upload_path, PNG_1X1).unwrap();

    // `uploaded-global`: the user image wins over the cover.
    let mut state = state_with_upload(&upload_path, true);
    state.playback.set_track(Some(folia_core::Track { id: 42, title: "Song".into(), ..folia_core::Track::default() }));
    state.playback.set_portrait(Some(cover_pixels()));
    let input = state.image_input([800.0, 600.0]).expect("nomand input");
    let poster = input.poster.expect("uploaded poster is raw and immediate in nomand");
    assert_eq!((poster.width, poster.height), (1, 1));

    // `cover-derived`: the cover wins while one exists.
    let mut state = state_with_upload(&upload_path, false);
    state.playback.set_track(Some(folia_core::Track { id: 42, title: "Song".into(), ..folia_core::Track::default() }));
    state.playback.set_portrait(Some(cover_pixels()));
    let input = state.image_input([800.0, 600.0]).expect("nomand input");
    let poster = input.poster.expect("cover poster is raw and immediate in nomand");
    assert_eq!((poster.width, poster.height), (2, 3));

    // Even with `cover-derived`, the upload is upstream's fallback when there is no cover.
    let mut state = state_with_upload(&upload_path, false);
    let input = state.image_input([800.0, 600.0]).expect("nomand input");
    let poster = input.poster.expect("upload is the no-cover fallback");
    assert_eq!((poster.width, poster.height), (1, 1));

    let _ = std::fs::remove_dir_all(&root);
}
