use folia_app_rune::obs_config::config_parts;
use folia_app_rune::state::AppState;
use folia_shell_rune::shared::ShellShared;
use folia_stage::{NowPlayingLyricPayload, NowPlayingTrackSnapshot};
use serde_json::json;

fn state() -> AppState {
    AppState::new(ShellShared::new())
}

#[test]
fn playercap_stage_projects_upstream_obs_config_values() {
    let mut state = state();
    assert!(!state.open_stage_playback(), "disabled stage mode cannot enter upstream's stage context");
    state.settings.stage.mode_enabled = true;
    state.settings.stage.set_stage_mode_source("playercap");
    assert!(state.open_stage_playback());

    state.stage_host.player_cap_session.active_player = Some("wesing".to_owned());
    state.stage_host.player_cap_session.track = json!({"name":"Song","artist":"Artist","coverUrl":"data:image/jpeg;base64,xx","title":"Song - Artist"});
    state.stage_host.player_cap_session.lyrics = json!({"lines":[],"tlyric":null,"isWordByWord":false});
    state.stage_host.player_cap_session.clock.duration_sec = 12.5;
    state.stage_host.sync_player_cap_mirror(true);

    let parts = config_parts(&state, 99.0);
    assert_eq!(parts.active_playback_context, json!("stage"));
    assert_eq!(parts.stage_source, json!("playercap"));
    let song = parts.current_song.expect("stage song");
    assert_eq!(song["id"], json!(-2), "upstream initializes the ref at -1 and decrements before use");
    assert_eq!(song["name"], json!("Song"));
    assert_eq!(song["sourceType"], json!("cloud"));
    assert_eq!(song["isStage"], json!(true));
    assert_eq!(parts.song_artist.as_deref(), Some("Artist"));
    assert_eq!(parts.cover_url.as_deref(), Some("data:image/jpeg;base64,xx"));
    assert_eq!(parts.lyrics, Some(json!({"lines":[],"tlyric":null,"isWordByWord":false})));
}

#[test]
fn inactive_or_disabled_stage_keeps_main_obs_context() {
    let mut state = state();
    let main = config_parts(&state, 99.0);
    assert_eq!(main.active_playback_context, json!("main"));
    assert_eq!(main.stage_source, serde_json::Value::Null);
    state.settings.stage.mode_enabled = true;
    state.settings.stage.set_stage_mode_source("playercap");
    assert!(state.open_stage_playback());
    state.settings.stage.mode_enabled = false;
    state.reconcile_stage_playback_context();
    assert_eq!(state.active_playback_context, "main");
}

#[test]
fn now_playing_stage_projects_fallback_song_lyrics_and_clock() {
    let mut state = state();
    state.settings.stage.mode_enabled = true;
    state.settings.stage.set_stage_mode_source("now-playing");
    assert!(state.open_stage_playback());
    state.stage_host.now_playing_track = Some(NowPlayingTrackSnapshot {
        id: Some("ext".to_owned()),
        title: "Song".to_owned(),
        artist: "Artist".to_owned(),
        album: "Album".to_owned(),
        cover_url: Some("cover".to_owned()),
        duration_ms: Some(12_300),
        is_video: None,
        is_advertisement: None,
    });
    state.stage_host.now_playing_lyric_payload = Some(NowPlayingLyricPayload {
        source: Some("fixture".to_owned()),
        title: "Lyric song".to_owned(),
        artist: "Lyric artist".to_owned(),
        duration_ms: Some(12_300),
        has_lyric: true,
        has_translated_lyric: false,
        has_karaoke_lyric: false,
        lrc: Some("[00:01.00]hello\n[00:03.00]world".to_owned()),
        translated_lyric: None,
        karaoke_lyric: None,
    });
    state.stage_host.sync_now_playing_mirror(true, 1_500.4);
    let parts = config_parts(&state, 99.0);
    assert_eq!(parts.stage_source, serde_json::json!("now-playing"));
    let song = parts.current_song.expect("now playing song");
    assert_eq!(song["id"], serde_json::json!(-1500));
    assert_eq!(song["name"], serde_json::json!("Song"));
    assert_eq!(song["album"]["name"], serde_json::json!("Album"));
    assert_eq!(song["durationMs"], serde_json::json!(12300));
    assert_eq!(parts.song_artist.as_deref(), Some("Artist"));
    assert_eq!(parts.cover_url.as_deref(), Some("cover"));
    let lyrics = parts.lyrics.expect("parsed lyrics");
    assert_eq!(lyrics["lines"][0]["fullText"], serde_json::json!("hello"));

    state.stage_host.sync_now_playing_clock(2.0, 12.3, false, 1000.0);
    assert_eq!(state.stage_host.now_playing_display_time(1500.0), 2.5);
    state.stage_host.sync_now_playing_clock(2.0, 12.3, true, 1000.0);
    assert_eq!(state.stage_host.now_playing_display_time(5000.0), 2.0);
}

#[test]
fn stage_api_lyrics_entry_projects_song_clock_and_lyrics() {
    let mut state = state();
    state.settings.stage.mode_enabled = true;
    state.settings.stage.set_stage_mode_source("stage-api");
    assert!(state.open_stage_playback());
    let session = folia_stage::StageLyricsSession {
        title: Some("Pushed".to_owned()),
        artist: Some("Artist".to_owned()),
        album: Some("Album".to_owned()),
        lyric_source: Some(serde_json::json!({"type":"local","lrcContent":"[00:01.00]hello\n[00:03.00]world\n","formatHint":"lrc"})),
        duration_ms: Some(5000),
        cover_url: Some("cover".to_owned()),
        clock: Some(folia_stage::StageLyricsClock { position_ms: 1000, paused: false, sampled_at_ms: 4000 }),
        updated_at: 42,
    };
    state.stage_host.stage_api_snapshot = Some(folia_stage::StageServerSnapshot {
        media_audio_path: None,
        media_cover_path: None,
        active_entry_kind: Some("lyrics".to_owned()),
        active_session_id: None,
        stage: folia_stage::StageState { source: Some(folia_stage::StageSource::StageApi), lyrics_session: Some(session.clone()), media_session: None },
    });
    state.stage_host.sync_stage_api_mirror(true, 5000.0);
    assert_eq!(state.stage_host.stage_api_current_song["id"], serde_json::json!(-42));
    assert_eq!(state.stage_host.stage_api_current_song["name"], serde_json::json!("Pushed"));
    assert_eq!(state.stage_host.stage_api_current_song["sourceRef"]["mediaId"], serde_json::json!("42"));
    assert_eq!(state.stage_host.stage_api_lyrics.as_ref().unwrap().lines.len(), 2);
    assert!(state.stage_host.stage_api_playing);
    assert_eq!(state.stage_host.stage_api_display_time(5000.0), 2.0);
    let parts = config_parts(&state, 5000.0);
    assert_eq!(parts.stage_source, serde_json::json!("stage-api"));
    assert_eq!(parts.current_song.unwrap()["name"], serde_json::json!("Pushed"));
    assert_eq!(parts.lyrics.unwrap()["lines"][0]["fullText"], serde_json::json!("hello"));

    let mut updated = session;
    updated.clock = Some(folia_stage::StageLyricsClock { position_ms: 2500, paused: true, sampled_at_ms: 6000 });
    state.stage_host.stage_api_snapshot = Some(folia_stage::StageServerSnapshot {
        media_audio_path: None,
        media_cover_path: None,
        active_entry_kind: Some("lyrics".to_owned()),
        active_session_id: None,
        stage: folia_stage::StageState { source: Some(folia_stage::StageSource::StageApi), lyrics_session: Some(updated), media_session: None },
    });
    state.stage_host.sync_stage_api_mirror(true, 6000.0);
    assert!(!state.stage_host.stage_api_playing);
    assert_eq!(state.stage_host.stage_api_display_time(8000.0), 2.5);
}

#[test]
fn stage_api_media_entry_projects_uploaded_session_shape() {
    let mut host = folia_app_rune::stage_host::StageHost::default();
    host.stage_api_snapshot = Some(folia_stage::StageServerSnapshot {
        media_audio_path: None,
        media_cover_path: None,
        active_entry_kind: Some("media".to_owned()),
        active_session_id: Some("media-1".to_owned()),
        stage: folia_stage::StageState {
            source: Some(folia_stage::StageSource::StageApi),
            lyrics_session: None,
            media_session: Some(folia_stage::StageMediaSession {
                id: "media-1".to_owned(),
                title: "Uploaded".to_owned(),
                artist: "Uploader".to_owned(),
                album: None,
                duration_ms: Some(7000),
                cover_url: Some("cover".to_owned()),
                cover_art_url: None,
                audio_url: None,
                audio_src: "http://127.0.0.1/audio".to_owned(),
                audio_mime_type: None,
                cover_mime_type: None,
                lyrics_text: Some("[00:01.00]line\n".to_owned()),
                lyrics_format: Some("lrc".to_owned()),
                updated_at: 99,
            }),
        },
    });
    host.sync_stage_api_mirror(true, 1000.0);
    assert_eq!(host.stage_api_current_song["id"], serde_json::json!(-99));
    assert_eq!(host.stage_api_current_song["name"], serde_json::json!("Uploaded"));
    assert_eq!(host.stage_api_current_song["album"]["name"], serde_json::json!("Stage"));
    assert_eq!(host.stage_api_current_song["durationMs"], serde_json::json!(7000));
    assert!(host.stage_api_playing);
    assert_eq!(host.stage_api_display_time(2500.0), 1.5);
    assert_eq!(host.stage_api_lyrics.as_ref().unwrap().lines[0].text, "line");
}

fn lyrics_session_with_source(source: serde_json::Value) -> folia_stage::StageLyricsSession {
    folia_stage::StageLyricsSession {
        title: Some("Song".to_owned()),
        artist: Some("Artist".to_owned()),
        album: None,
        lyric_source: Some(source),
        duration_ms: Some(5000),
        cover_url: None,
        clock: None,
        updated_at: 7,
    }
}

fn parse_stage_session(source: serde_json::Value) -> folia_core::Lyrics {
    let mut host = folia_app_rune::stage_host::StageHost::default();
    host.stage_api_snapshot = Some(folia_stage::StageServerSnapshot {
        media_audio_path: None,
        media_cover_path: None,
        active_entry_kind: Some("lyrics".to_owned()),
        active_session_id: None,
        stage: folia_stage::StageState {
            source: Some(folia_stage::StageSource::StageApi),
            lyrics_session: Some(lyrics_session_with_source(source)),
            media_session: None,
        },
    });
    host.sync_stage_api_mirror(true, 1000.0);
    host.stage_api_lyrics.expect("stage lyrics")
}

#[test]
fn stage_api_netease_and_navidrome_sources_parse_through_upstream_adapters() {
    let netease = parse_stage_session(serde_json::json!({
        "type":"netease",
        "lrc":{"lyric":"[00:00.00]主歌","yrc":{"lyric":"[0,100](0,100,0)主歌"},"ytlrc":{"lyric":"[00:00.00]verse"}},
        "tlyric":{"lyric":"[00:00.00]fallback"}
    }));
    assert_eq!(netease.lines[0].text, "主歌");
    assert_eq!(netease.lines[0].translation.as_deref(), Some("verse"));
    assert!(netease.word_timed, "YRC marks upstream isWordByWord");

    let navidrome = parse_stage_session(serde_json::json!({
        "type":"navidrome",
        "structuredLyrics":[{"kind":"main","synced":true,"line":[{"start":1000,"value":"Main one"},{"start":3000,"value":"Main two"}]}]
    }));
    assert_eq!(navidrome.lines.len(), 2);
    assert_eq!(navidrome.lines[0].text, "Main one");
    assert_eq!(navidrome.lines[0].start, 1.0);
    assert_eq!(navidrome.lines[1].text, "Main two");
}

#[test]
fn passive_stage_entry_clears_main_playback_like_upstream() {
    let mut state = state();
    let mut track = folia_core::Track::default();
    track.id = 1;
    track.path = std::path::PathBuf::from("song.flac");
    track.title = "Main".to_owned();
    track.duration = 10.0;
    state.queue.push(track.id);
    state.queue_tracks.push(track.clone());
    state.playback.set_track(Some(track));
    state.settings.stage.mode_enabled = true;
    state.settings.stage.set_stage_mode_source("now-playing");
    assert!(state.open_stage_playback());
    assert!(state.playback.current().is_none());
    assert!(state.queue.is_empty());
    assert_eq!(state.playback.status().state, folia_player::PlayerState::Idle);
    state.leave_stage_playback();
    assert_eq!(state.active_playback_context, "main");
    assert!(state.playback.current().is_none(), "passive sources do not restore the main surface");
}

#[test]
fn stage_backend_publishes_main_playback_snapshot() {
    let mut state = state();
    let mut track = folia_core::Track::default();
    track.id = 7;
    track.path = std::path::PathBuf::from("main.flac");
    track.title = "Main Song".to_owned();
    track.artist = Some("Main Artist".to_owned());
    track.duration = 12.0;
    state.queue_tracks.push(track.clone());
    state.queue.push(track.id);
    state.queue_index = Some(0);
    state.playback.set_track(Some(track));
    state.playback.apply_status(folia_player::Status { state: folia_player::PlayerState::Paused, position: 3.0, duration: 12.0 });
    state.sync_stage_player_backend();
    let snapshot = state.stage_host.player_backend.snapshot();
    assert_eq!(snapshot["playbackContext"], "normal-playback");
    assert_eq!(snapshot["current"]["id"], "7");
    assert_eq!(snapshot["current"]["source"], "local");
    assert_eq!(snapshot["positionMs"], 3000);
    assert_eq!(snapshot["queue"]["length"], 1);
    assert_eq!(snapshot["queue"]["currentIndex"], 0);
    assert_eq!(snapshot["queueCapabilities"]["remove"], true);
    let status = folia_stage::StagePlayerBackend::status(&state.stage_host.player_backend);
    assert_eq!(status["domain"], "player-playback");
    assert_eq!(status["direction"], "inside-out");
    assert_eq!(status["queue"]["length"], 1);
    assert!(status["queue"]["revision"].as_str().is_some_and(|revision| revision.len() == 40));
    let queue = folia_stage::StagePlayerBackend::queue(&state.stage_host.player_backend, 0, 100, false);
    assert_eq!(queue["queue"]["returned"], 1);
    assert_eq!(queue["queue"]["hasMore"], false);
    let clamped = folia_stage::StagePlayerBackend::queue(&state.stage_host.player_backend, 99, 1, false);
    assert_eq!(clamped["queue"]["offset"], 1);
    assert_eq!(clamped["queue"]["returned"], 0);
    let around = folia_stage::StagePlayerBackend::queue(&state.stage_host.player_backend, 0, 1, true);
    assert_eq!(around["queue"]["offset"], 0);
}

#[test]
fn stage_api_media_asset_loads_real_playback_surface() {
    let mut state = state();
    state.settings.stage.mode_enabled = true;
    state.settings.stage.set_stage_mode_source("stage-api");
    state.active_playback_context = "stage";
    state.stage_host.stage_api_snapshot = Some(folia_stage::StageServerSnapshot {
        stage: folia_stage::StageState::default(),
        active_entry_kind: Some("media".to_owned()),
        active_session_id: Some("session".to_owned()),
        media_audio_path: Some(std::path::PathBuf::from("uploaded.flac")),
        media_cover_path: None,
    });
    state.stage_host.stage_api_media_audio_path = Some(std::path::PathBuf::from("uploaded.flac"));
    state.stage_host.stage_api_current_song = serde_json::json!({
        "id": -42,
        "name": "Uploaded",
        "artists": [{"id":0,"name":"Uploader"}],
        "album": {"id":0,"name":"Stage"},
        "durationMs": 7000,
    });
    state.queue.push(99);
    state.sync_stage_api_media_playback();
    let track = state.playback.current().expect("media session loaded");
    assert_eq!(track.id, -42);
    assert_eq!(track.path, std::path::PathBuf::from("uploaded.flac"));
    assert_eq!(track.duration, 7.0);
    assert!(state.queue.is_empty());
}

#[test]
fn stage_backend_control_and_queue_commands_execute_on_host() {
    let mut state = state();
    for (id, title) in [(1, "One"), (2, "Two")] {
        let mut track = folia_core::Track::default();
        track.id = id;
        track.path = std::path::PathBuf::from(format!("{title}.flac"));
        track.title = title.to_owned();
        track.duration = 10.0;
        state.queue.push(id);
        state.queue_tracks.push(track);
    }
    state.queue_index = Some(0);
    state.playback.set_track(Some(state.queue_tracks[0].clone()));
    state.playback.apply_status(folia_player::Status { state: folia_player::PlayerState::Playing, position: 1.0, duration: 10.0 });
    state.sync_stage_player_backend();
    let backend = state.stage_host.player_backend.clone();
    let runtime = tokio::runtime::Builder::new_current_thread().enable_time().build().unwrap();
    runtime.block_on(async {
        let control_backend = backend.clone();
        let control = tokio::spawn(async move {
            folia_stage::StagePlayerBackend::control(&control_backend, &serde_json::json!({"action":"pause"})).await
        });
        tokio::task::yield_now().await;
        state.drain_stage_player_commands();
        let response = control.await.unwrap().unwrap();
        assert_eq!(response["accepted"], true);
        assert_eq!(response["action"], "pause");
        assert_eq!(state.playback.status().state, folia_player::PlayerState::Paused);

        let queue_backend = backend.clone();
        let remove = tokio::spawn(async move {
            folia_stage::StagePlayerBackend::queue_operation(&queue_backend, &serde_json::json!({"action":"remove","index":1})).await
        });
        tokio::task::yield_now().await;
        state.drain_stage_player_commands();
        let response = remove.await.unwrap().unwrap();
        assert_eq!(response["accepted"], true);
        assert_eq!(response["diff"]["ops"][0]["op"], "remove");
        assert_eq!(response["queue"]["length"], 1);
        assert!(response["queue"].get("items").is_none());
        assert_eq!(state.queue, vec![1]);
    });
}

#[test]
fn stage_search_shape_keeps_default_provider_ids_numeric() {
    let mut track = folia_core::Track::default();
    track.title = "Song".to_owned();
    track.artist = Some("Artist".to_owned());
    track.album = Some("Album".to_owned());
    track.duration = 12.3;
    track.online = Some(folia_core::OnlineId { provider: "netease".to_owned(), id: "42".to_owned() });
    let song = folia_app_rune::stage_player_backend::stage_search_song_json(&track).unwrap();
    assert_eq!(song["songId"], 42);
    assert_eq!(song["songRef"], "netease:42");
    assert_eq!(song["durationMs"], 12300);

    track.online = Some(folia_core::OnlineId { provider: "ytm".to_owned(), id: "abc".to_owned() });
    let song = folia_app_rune::stage_player_backend::stage_search_song_json(&track).unwrap();
    assert_eq!(song["songId"], "abc");
    assert_eq!(song["songRef"], "ytm:abc");
}

fn online_track(id: i64, provider: &str, provider_song_id: &str, title: &str) -> folia_core::Track {
    let mut track = folia_core::Track::default();
    track.id = id;
    track.title = title.to_owned();
    track.duration = 20.0;
    track.online = Some(folia_core::OnlineId { provider: provider.to_owned(), id: provider_song_id.to_owned() });
    track
}

#[test]
fn stage_lookup_results_insert_and_play_provider_tracks() {
    let mut state = state();
    let mut first = folia_core::Track::default();
    first.id = 1;
    first.title = "First".to_owned();
    first.duration = 10.0;
    let mut second = folia_core::Track::default();
    second.id = 2;
    second.title = "Second".to_owned();
    second.duration = 10.0;
    state.queue = vec![1, 2];
    state.queue_tracks = vec![first.clone(), second];
    state.queue_index = Some(0);
    state.playback.set_track(Some(first));

    let inserted = online_track(10, "ytm", "abc", "Inserted");
    let (reply, mut rx) = tokio::sync::oneshot::channel();
    state.stage_host.provider_lookup_sender.send(folia_app_rune::stage_player_backend::StageProviderLookupResult::Queue {
        result: Ok(vec![inserted]),
        action: "insert-next".to_owned(),
        payload: serde_json::json!({"action":"insert-next","songId":"ytm:abc"}),
        reply,
    }).unwrap();
    state.drain_stage_player_commands();
    let response = rx.try_recv().unwrap().unwrap();
    assert_eq!(response["accepted"], true);
    assert_eq!(response["affectedCount"], 1);
    assert_eq!(response["diff"]["ops"][0]["op"], "insert");
    assert_eq!(response["diff"]["ops"][0]["index"], 1);
    assert_eq!(state.queue, vec![1, 10, 2]);
    assert_eq!(state.queue_index, Some(0));

    let played = online_track(11, "ytm", "def", "Played");
    let (reply, mut rx) = tokio::sync::oneshot::channel();
    state.stage_host.provider_lookup_sender.send(folia_app_rune::stage_player_backend::StageProviderLookupResult::Play {
        result: Ok(Some(played)),
        append_to_queue: false,
        payload: serde_json::json!({"songId":"ytm:def"}),
        reply,
    }).unwrap();
    state.drain_stage_player_commands();
    let response = rx.try_recv().unwrap().unwrap();
    assert_eq!(response["ok"], true);
    assert_eq!(response["provider"], "ytm");
    assert_eq!(response["songRef"], "ytm:def");
    assert_eq!(state.queue, vec![11]);
    assert_eq!(state.playback.current().map(|track| track.id), Some(11));
}

#[test]
fn stage_api_lyrics_entry_loads_clocked_playback_surface() {
    let mut state = state();
    state.settings.stage.mode_enabled = true;
    state.settings.stage.set_stage_mode_source("stage-api");
    state.active_playback_context = "stage";
    state.stage_host.stage_api_snapshot = Some(folia_stage::StageServerSnapshot {
        stage: folia_stage::StageState {
            source: Some(folia_stage::StageSource::StageApi),
            lyrics_session: Some(folia_stage::StageLyricsSession {
                title: Some("Pushed".to_owned()),
                artist: Some("Artist".to_owned()),
                album: Some("Album".to_owned()),
                lyric_source: None,
                duration_ms: Some(8000),
                cover_url: None,
                clock: Some(folia_stage::StageLyricsClock { position_ms: 2000, paused: true, sampled_at_ms: 1000 }),
                updated_at: 42,
            }),
            media_session: None,
        },
        active_entry_kind: Some("lyrics".to_owned()),
        active_session_id: None,
        media_audio_path: None,
        media_cover_path: None,
    });
    state.stage_host.stage_api_current_song = serde_json::json!({
        "id": -42,
        "name": "Pushed",
        "artists": [{"id":0,"name":"Artist"}],
        "album": {"id":0,"name":"Album"},
        "durationMs": 8000,
    });
    state.stage_host.stage_api_duration_sec = 8.0;
    state.stage_host.stage_api_playing = false;
    state.stage_host.stage_api_clock = folia_app_rune::stage_host::StageLyricsClockState {
        start_time_sec: 0.0,
        end_time_sec: 8.0,
        base_time_sec: 2.0,
        started_at_ms: None,
    };
    state.sync_stage_api_lyrics_playback(2000.0);
    let track = state.playback.current().unwrap();
    assert_eq!(track.id, -42);
    assert_eq!(track.title, "Pushed");
    assert!(track.path.as_os_str().is_empty());
    assert_eq!(state.playback.status().position, 2.0);
    assert_eq!(state.playback.status().duration, 8.0);
    assert_eq!(state.playback.status().state, folia_player::PlayerState::Paused);
    assert!(state.queue.is_empty());
}

#[test]
fn stage_api_leave_restores_main_playback_snapshot() {
    let mut state = state();
    state.settings.stage.mode_enabled = true;
    state.settings.stage.set_stage_mode_source("stage-api");
    let mut first = folia_core::Track::default();
    first.id = 1;
    first.title = "Main".to_owned();
    first.duration = 10.0;
    let mut second = folia_core::Track::default();
    second.id = 2;
    second.title = "Queued".to_owned();
    second.duration = 10.0;
    state.queue_tracks = vec![first.clone(), second];
    state.queue = vec![1, 2];
    state.queue_index = Some(0);
    state.playback.set_track(Some(first));
    state.playback.apply_status(folia_player::Status { state: folia_player::PlayerState::Paused, position: 4.0, duration: 10.0 });

    assert!(state.open_stage_playback());
    let mut staged = folia_core::Track::default();
    staged.id = -9;
    staged.title = "Stage".to_owned();
    state.playback.set_track(Some(staged));
    state.playback.apply_status(folia_player::Status { state: folia_player::PlayerState::Playing, position: 1.0, duration: 8.0 });
    state.leave_stage_playback();

    assert_eq!(state.active_playback_context, "main");
    assert_eq!(state.playback.current().map(|track| track.id), Some(1));
    assert_eq!(state.queue, vec![1, 2]);
    assert_eq!(state.queue_index, Some(0));
    assert_eq!(state.playback.status().position, 4.0);
    assert_eq!(state.playback.status().state, folia_player::PlayerState::Paused);
}
