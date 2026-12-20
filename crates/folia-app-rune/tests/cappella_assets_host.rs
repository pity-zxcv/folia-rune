use folia_visualizer::custom_packs::CustomImage;

fn png_bytes(tag: u8) -> Vec<u8> {
    vec![0x89, b'P', b'N', b'G', tag]
}

fn set_pack(values: &mut folia_visualizer::Values, key: &'static str, paths: &[std::path::PathBuf]) {
    let manifest = folia_visualizer::Style::Cappella.manifest();
    values.set_opaque(
        manifest,
        key,
        Some(toml::Value::Array(
            paths.iter().map(|path| toml::Value::String(path.to_string_lossy().into_owned())).collect(),
        )),
    );
}

#[test]
fn cappella_host_loads_persisted_upload_files_in_order_and_reloads_changes() {
    let root = std::env::temp_dir().join(format!("folia-cappella-host-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).unwrap();
    let emoji_a = root.join("emo-a.png");
    let emoji_b = root.join("emo-b.png");
    let avatar = root.join("avatar.png");
    std::fs::write(&emoji_a, png_bytes(1)).unwrap();
    std::fs::write(&emoji_b, png_bytes(2)).unwrap();
    std::fs::write(&avatar, png_bytes(3)).unwrap();

    let mut values = folia_visualizer::Values::default();
    set_pack(&mut values, "cappellaCustomEmojiPack", &[emoji_a.clone(), emoji_b.clone()]);
    set_pack(&mut values, "cappellaCustomAvatarPack", &[avatar.clone()]);
    let host = folia_app_rune::cappella_host::CappellaAssetHost::default();
    let packs = host.packs(&values);
    assert_eq!(packs.emo_images.len(), 2);
    assert_eq!(packs.avatar_images.len(), 1);
    assert_eq!(packs.emo_images[0].id, "cappella-emoji-0-emo-a.png");
    assert_eq!(packs.emo_images[1].id, "cappella-emoji-1-emo-b.png");
    assert_eq!(packs.avatar_images[0].id, "cappella-avatar-0-avatar.png");
    assert_eq!(packs.emo_images[0].bytes.as_ref(), png_bytes(1).as_slice());
    assert_eq!(packs.emo_images[1].bytes.as_ref(), png_bytes(2).as_slice());

    std::thread::sleep(std::time::Duration::from_millis(20));
    std::fs::write(&emoji_a, [png_bytes(9), vec![8, 8]].concat()).unwrap();
    let packs = host.packs(&values);
    assert_eq!(packs.emo_images[0].bytes.len(), 7, "metadata changes must invalidate the byte cache");

    std::fs::remove_file(&emoji_b).unwrap();
    let packs = host.packs(&values);
    assert_eq!(packs.emo_images.len(), 1, "missing files fall out of the pack so rendering uses fallback assets");
    let _: &CustomImage = &packs.emo_images[0];

    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn cappella_pack_actions_append_validate_and_reset_cleared_custom_source() {
    let root = std::env::temp_dir().join(format!("folia-cappella-actions-{}", std::process::id()));
    let first = root.join("first.png");
    let second = root.join("second.webp");
    let bad = root.join("bad.bmp");
    let mut state = folia_app_rune::state::AppState::with_settings(
        folia_shell_rune::shared::ShellShared::new(),
        folia_app_rune::settings::AppSettings::in_memory(),
    );

    assert!(state.import_cappella_pack_files("cappellaCustomEmojiPack", vec![first.clone()]));
    assert!(state.import_cappella_pack_files("cappellaCustomEmojiPack", vec![second.clone()]));
    let tuning = state.settings.tuning_of(folia_visualizer::Style::Cappella);
    let stored = tuning.opaque("cappellaCustomEmojiPack").and_then(toml::Value::as_array).unwrap();
    assert_eq!(stored.len(), 2, "upstream imports append to the stored pack");
    assert!(stored[0].as_str().unwrap().ends_with("first.png"));
    assert!(stored[1].as_str().unwrap().ends_with("second.webp"));

    assert!(!state.import_cappella_pack_files("cappellaCustomEmojiPack", vec![bad]));
    assert!(!state.import_cappella_pack_files("cappellaCustomEmojiPack", vec![]));
    let tuning = state.settings.tuning_of(folia_visualizer::Style::Cappella);
    assert_eq!(tuning.opaque("cappellaCustomEmojiPack").and_then(toml::Value::as_array).unwrap().len(), 2);

    state.workbench_set_choice(folia_visualizer::Style::Cappella, "emojiPackSource", "custom");
    state.workbench_clear_cappella_pack("cappellaCustomEmojiPack");
    let tuning = state.settings.tuning_of(folia_visualizer::Style::Cappella);
    assert!(tuning.opaque("cappellaCustomEmojiPack").is_none());
    assert_eq!(tuning.choice(folia_visualizer::Style::Cappella.manifest(), "emojiPackSource"), "builtin");
}
