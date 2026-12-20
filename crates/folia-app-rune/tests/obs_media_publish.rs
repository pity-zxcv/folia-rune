use std::io::{Read, Write};
use std::net::TcpStream;
use std::time::Duration;

use folia_app_rune::settings::AppSettings;
use folia_app_rune::state::AppState;
use folia_shell_rune::shared::ShellShared;
use folia_visualizer_rune::VisualizerState;

fn read_until_events(stream: &mut TcpStream) -> String {
    stream.set_read_timeout(Some(Duration::from_millis(250))).unwrap();
    let mut text = String::new();
    let mut buffer = [0u8; 8192];
    for _ in 0..20 {
        match stream.read(&mut buffer) {
            Ok(count) if count > 0 => {
                text.push_str(&String::from_utf8_lossy(&buffer[..count]));
                if text.contains("event: config") && text.contains("event: clock") && text.contains("event: audio") {
                    return text;
                }
            }
            Ok(_) => break,
            Err(error)
                if error.kind() == std::io::ErrorKind::WouldBlock || error.kind() == std::io::ErrorKind::TimedOut => {}
            Err(_) => break,
        }
    }
    text
}

#[test]
fn obs_media_clock_and_audio_publish_to_attached_sse_client() {
    let root = std::env::temp_dir().join(format!("folia-app-rune-obs-media-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).unwrap();
    let mut state = AppState::with_settings(ShellShared::new(), AppSettings::in_memory());
    state.cache_dir = Some(root.clone());
    state.settings.obs.browser_source_port = 0;
    state.set_obs_browser_source(true);
    let status = state.obs_host.server().unwrap().status();
    assert_ne!(status.port, 0);
    let token = status.token.unwrap();

    let mut stream = TcpStream::connect(("127.0.0.1", status.port)).unwrap();
    stream
        .write_all(
            format!("GET /obs/events?token={token} HTTP/1.1\r\nHost: 127.0.0.1\r\nAccept: text/event-stream\r\n\r\n")
                .as_bytes(),
        )
        .unwrap();
    for _ in 0..100 {
        if state.obs_host.server().unwrap().status().client_count == 1 {
            break;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    assert_eq!(state.obs_host.server().unwrap().status().client_count, 1);

    state.playback.apply_status(folia_player::Status {
        state: folia_player::PlayerState::Playing,
        position: 12.5,
        duration: 100.0,
    });
    let mut audio = folia_core::AudioFrame::SILENT;
    audio.power = 64.0;
    audio.bass = 10.0;
    audio.low_mid = 20.0;
    audio.mid = 30.0;
    audio.vocal = 40.0;
    audio.treble = 50.0;
    audio.spectrum[0] = 7;
    audio.has_spectrum = true;
    state.playback.set_audio(audio);

    let mut line = folia_core::Line {
        start: 12.0,
        end: 14.5,
        text: "hello world".into(),
        translation: Some("翻译".into()),
        is_chorus: true,
        ..folia_core::Line::default()
    };
    line.words.push(folia_core::Word {
        text: "hello".into(),
        start: 12.0,
        end: 12.8,
        syllables: Some(vec![folia_core::LyricSyllable {
            text: "he".into(),
            start: 12.0,
            end: 12.4,
            ruby: Some(vec![folia_core::LyricRuby { text: "ヘ".into(), start: 12.0, end: 12.4 }]),
            ..folia_core::LyricSyllable {
                text: String::new(),
                start: 0.0,
                end: 0.0,
                ends_with_space: None,
                ruby: None,
                obscene: None,
                empty_beat: None,
            }
        }]),
    });
    line.background_vocals.push(folia_core::BackgroundVocal {
        text: "ah".into(),
        start: 13.0,
        end: 14.0,
        words: vec![folia_core::Word { text: "ah".into(), start: 13.0, end: 14.0, syllables: None }],
        ..folia_core::BackgroundVocal::default()
    });
    let png_header = [137, 80, 78, 71, 13, 10, 26, 10];
    for name in ["emoji.png", "avatar.png", "portrait.png", "layer.png", "cover.png", "background.png"] {
        std::fs::write(root.join(name), png_header).unwrap();
    }
    std::fs::write(root.join("song.flac"), []).unwrap();
    let png_url = "data:image/png;base64,iVBORw0KGgo=";

    let mut cappella = state.settings.tuning_of(folia_visualizer::Style::Cappella);
    let cappella_manifest = folia_visualizer::Style::Cappella.manifest();
    for (key, file) in [("cappellaCustomEmojiPack", "emoji.png"), ("cappellaCustomAvatarPack", "avatar.png")] {
        cappella.set_opaque(
            cappella_manifest,
            key,
            Some(toml::Value::Array(vec![toml::Value::String(root.join(file).to_string_lossy().into_owned())])),
        );
    }
    state.settings.visualizer.insert_style(
        cappella_manifest.storage_key,
        cappella.to_table(cappella_manifest),
        cappella_manifest.older_keys,
    );

    let mut monet = state.settings.tuning_of(folia_visualizer::Style::Monet);
    let monet_manifest = folia_visualizer::Style::Monet.manifest();
    monet.set_path(monet_manifest, "portraitPath", Some(&root.join("portrait.png").to_string_lossy()));
    state.settings.visualizer.insert_style(
        monet_manifest.storage_key,
        monet.to_table(monet_manifest),
        monet_manifest.older_keys,
    );

    let mut background_table = toml::map::Map::new();
    background_table
        .insert("path".to_owned(), toml::Value::String(root.join("background.png").to_string_lossy().into_owned()));
    state.settings.visualizer.insert_style("custom_background_image", background_table, &[]);
    use folia_visualizer::url_background::{LIST_KEY, SELECTED_KEY, UrlBackgroundItem, write_list};
    let url_items = vec![UrlBackgroundItem {
        id: "url-1".to_owned(),
        url: "https://example.test/".to_owned(),
        note: "Example".to_owned(),
    }];
    state.settings.visualizer.tables.insert(LIST_KEY.to_owned(), write_list(&url_items));
    state.settings.visualizer.tables.insert(SELECTED_KEY.to_owned(), toml::Value::String("url-1".to_owned()));

    let mut tempera = state.settings.tuning_of(folia_visualizer::Style::Tempera);
    let tempera_manifest = folia_visualizer::Style::Tempera.manifest();
    use folia_visualizer::styles::tempera::layer_images::{LayerImage, layer_images_to_toml};
    tempera.set_opaque(
        tempera_manifest,
        "layerImages",
        Some(layer_images_to_toml(&[LayerImage {
            id: "layer-a".into(),
            name: "Layer A".into(),
            path: root.join("layer.png").to_string_lossy().into_owned(),
            ..LayerImage::default()
        }])),
    );
    state.settings.visualizer.insert_style(
        tempera_manifest.storage_key,
        tempera.to_table(tempera_manifest),
        tempera_manifest.older_keys,
    );

    state.playback.set_track(Some(folia_core::Track {
        id: 42,
        path: root.join("song.flac"),
        title: "Song".into(),
        artist: Some("Artist".into()),
        album: Some("Album".into()),
        duration: 100.0,
        ..folia_core::Track::default()
    }));
    state.playback.set_lyrics(Some(folia_core::Lyrics {
        lines: vec![line],
        title: Some("Song".into()),
        artist: Some("Artist".into()),
        word_timed: true,
    }));
    state.settings.appearance.subtitle.font_inherits_lyrics = false;
    state.settings.appearance.subtitle.font.style = folia_store::FontStyle::Serif;
    state.settings.appearance.subtitle.font.weight = Some(420);
    state.settings.appearance.subtitle.font.fallback = vec!["Subtitle Fallback".to_owned()];
    state.apply_settings_to_config();
    state.playback.lyric_offset = 1.25;
    state.pump_obs_browser_source_config();
    // `updatedAt` is volatile and excluded from the signature, so an unchanged second frame is deduped.
    state.pump_obs_browser_source_config();

    state.pump_obs_browser_source_media();
    let events = read_until_events(&mut stream);
    assert!(events.contains("event: clock"), "{events}");
    assert!(events.contains("event: audio"), "{events}");
    assert!(events.contains("\"currentTime\":12.5"), "{events}");
    assert!(events.contains("\"playerState\":\"PLAYING\""), "{events}");
    assert!(events.contains("\"lyricOffsetMs\":1250"), "{events}");
    assert!(events.contains("\"audioPower\":64"), "{events}");
    assert!(events.contains("\"lowMid\":20"), "{events}");
    // 1024 analyser bins are bucket-averaged before transport; one 7 in the first bucket rounds to 2.
    assert!(events.contains("\"spectrum\":[2"), "{events}");
    assert_eq!(events.matches("event: config").count(), 1, "{events}");
    assert!(events.contains("\"fullText\":\"hello world\""), "{events}");
    assert!(events.contains("\"startTime\":12"), "{events}");
    assert!(events.contains("\"endTime\":14.5"), "{events}");
    assert!(events.contains("\"isChorus\":true"), "{events}");
    assert!(events.contains("\"isWordByWord\":true"), "{events}");
    assert!(events.contains("\"backgroundVocals\""), "{events}");
    assert!(events.contains("\"subtitleTheme\":{"), "{events}");
    assert!(events.contains("\"fontStyle\":\"serif\""), "{events}");
    assert!(events.contains("\"fontFamilyStack\":[\"Subtitle Fallback\"]"), "{events}");
    assert!(events.contains("\"fontWeight\":420"), "{events}");
    assert!(events.contains("\"primaryColor\":\"#"), "{events}");
    assert!(events.contains("\"visualizerTunings\""), "{events}");
    assert!(events.contains("\"fontScale\":1.12"), "{events}");
    assert!(!events.contains("1.1200000047683716"), "{events}");
    assert!(events.contains("\"monetBackgroundTuning\""), "{events}");
    assert!(
        events.contains(
            "\"urlBackgroundList\":[{\"id\":\"url-1\",\"url\":\"https://example.test/\",\"note\":\"Example\"}]"
        ),
        "{events}"
    );
    assert!(events.contains("\"urlBackgroundSelectedId\":\"url-1\""), "{events}");
    assert!(
        events.contains("\"monetBackgroundImage\":{\"id\":\"monet-background-0-background.png\",\"name\":\"background.png\",\"url\":\"data:image/png;base64,iVBORw0KGgo=\"}"),
        "{events}"
    );
    assert!(events.contains(&format!("\"coverUrl\":\"{png_url}\"")), "{events}");
    assert!(events.contains(&format!("\"cappellaCustomEmojiImages\":[{{\"id\":\"cappella-emoji-0-emoji.png\",\"name\":\"emoji.png\",\"url\":\"{png_url}\"")), "{events}");
    assert!(events.contains(&format!("\"cappellaCustomAvatarImages\":[{{\"id\":\"cappella-avatar-0-avatar.png\",\"name\":\"avatar.png\",\"url\":\"{png_url}\"")), "{events}");
    assert!(events.contains(&format!("\"monetPortraitImage\":{{\"id\":\"monet-portrait-0-portrait.png\",\"name\":\"portrait.png\",\"url\":\"{png_url}\"")), "{events}");
    assert!(
        events.contains(&format!(
            "\"temperaLayerImageAssets\":[{{\"id\":\"layer-a\",\"name\":\"Layer A\",\"url\":\"{png_url}\""
        )),
        "{events}"
    );
    assert!(!events.contains("\"start\":12"), "{events}");

    state.set_obs_browser_source(false);
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn attached_obs_client_downgrades_main_window_unless_animation_is_kept() {
    let root = std::env::temp_dir().join(format!("folia-app-rune-obs-keep-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).unwrap();
    let mut state = AppState::with_settings(ShellShared::new(), AppSettings::in_memory());
    state.cache_dir = Some(root.clone());
    state.settings.obs.browser_source_port = 0;
    state.set_obs_browser_source(true);
    let status = state.obs_host.server().unwrap().status();
    let token = status.token.unwrap();

    let mut stream = TcpStream::connect(("127.0.0.1", status.port)).unwrap();
    stream
        .write_all(
            format!("GET /obs/events?token={token} HTTP/1.1\r\nHost: 127.0.0.1\r\nAccept: text/event-stream\r\n\r\n")
                .as_bytes(),
        )
        .unwrap();
    for _ in 0..100 {
        if state.obs_host.server().unwrap().status().client_count == 1 {
            break;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    assert_eq!(state.obs_host.server().unwrap().status().client_count, 1);

    assert_eq!(state.visualizer_scene().unwrap().style, folia_visualizer::Style::Still);
    state.settings.stage.set_obs_keep_main_window_animation(true);
    assert_eq!(state.visualizer_scene().unwrap().style, folia_visualizer::Style::Classic);

    // Upstream token regeneration is live: it does not restart the server or drop established
    // clients, but a new connection must use the rotated token.
    let old_token = token;
    state.regenerate_obs_browser_source_token();
    let new_token = state.settings.obs.browser_source_token.clone().unwrap();
    assert_ne!(old_token, new_token);
    assert_eq!(state.obs_host.server().unwrap().status().token.as_deref(), Some(new_token.as_str()));

    let mut old_reconnect = TcpStream::connect(("127.0.0.1", status.port)).unwrap();
    old_reconnect
        .write_all(
            format!(
                "GET /obs/events?token={old_token} HTTP/1.1\r\nHost: 127.0.0.1\r\nAccept: text/event-stream\r\n\r\n"
            )
            .as_bytes(),
        )
        .unwrap();
    let mut unauthorized = Vec::new();
    old_reconnect.read_to_end(&mut unauthorized).unwrap();
    assert!(String::from_utf8_lossy(&unauthorized).starts_with("HTTP/1.1 401"));

    let mut replacement = TcpStream::connect(("127.0.0.1", status.port)).unwrap();
    replacement
        .write_all(
            format!(
                "GET /obs/events?token={new_token} HTTP/1.1\r\nHost: 127.0.0.1\r\nAccept: text/event-stream\r\n\r\n"
            )
            .as_bytes(),
        )
        .unwrap();
    for _ in 0..100 {
        if state.obs_host.server().unwrap().status().client_count == 2 {
            break;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    assert_eq!(state.obs_host.server().unwrap().status().client_count, 2);

    state.set_obs_browser_source(false);
    let _ = std::fs::remove_dir_all(&root);
}
