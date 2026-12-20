#![allow(clippy::unwrap_used, clippy::panic, clippy::assertions_on_constants)]

use std::time::Duration;

use folia_stage::{NowPlayingEvent, PlayerCapClientEvent, start_now_playing_client, start_playercap_client};
use std::io::{Read, Write};

fn receive<T: std::fmt::Debug + Clone>(receiver: &std::sync::mpsc::Receiver<T>, wanted: impl Fn(&T) -> bool) -> T {
    let deadline = std::time::Instant::now() + Duration::from_secs(3);
    let mut seen = Vec::new();
    while std::time::Instant::now() < deadline {
        if let Ok(event) = receiver.recv_timeout(Duration::from_millis(100)) {
            if wanted(&event) {
                return event;
            }
            seen.push(format!("{event:?}"));
        }
    }
    assert!(false, "timed out waiting for websocket client event; saw {seen:?}");
    unreachable!()
}

#[test]
fn now_playing_client_normalizes_track_lyric_pause_and_progress() {
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    std::thread::spawn(move || {
        let (stream, _) = listener.accept().unwrap();
        let mut socket = tokio_tungstenite::tungstenite::accept(stream).unwrap();
        for payload in [
            serde_json::json!({"event":"Track","data":{"title":"Song","author":"Artist","duration":170}}),
            serde_json::json!({"event":"Lyric","data":{"title":"Song","author":"Artist","hasLyric":true,"lrc":"[00:01.00]line"}}),
            serde_json::json!({"event":"PlayerProgress","data":{"progress":1234}}),
            serde_json::json!({"event":"PlayerPauseState","data":{"isPaused":true,"seekbarCurrentPosition":2}}),
        ] {
            socket.send(tokio_tungstenite::tungstenite::Message::Text(payload.to_string().into())).unwrap();
        }
    });

    let (client, receiver) =
        start_now_playing_client(format!("ws://127.0.0.1:{port}/api/ws/lyric"), Duration::from_millis(30));
    let track = receive(&receiver, |event| matches!(event, NowPlayingEvent::Track(Some(_))));
    let NowPlayingEvent::Track(Some(track)) = track else { unreachable!() };
    assert_eq!(track.duration_ms, Some(170_000));
    receive(&receiver, |event| matches!(event, NowPlayingEvent::Lyric(Some(_))));
    let progress = receive(&receiver, |event| matches!(event, NowPlayingEvent::Progress { progress_ms: 1234, .. }));
    assert!(matches!(progress, NowPlayingEvent::Progress { precise: true, .. }));
    let pause = receive(&receiver, |event| matches!(event, NowPlayingEvent::PauseState(true)));
    assert!(matches!(pause, NowPlayingEvent::PauseState(true)));
    drop(client);
}

#[test]
fn playercap_client_probes_service_status_then_reads_frames() {
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    std::thread::spawn(move || {
        let (mut stream, _) = listener.accept().unwrap();
        let mut request = [0_u8; 1024];
        let _ = stream.read(&mut request).unwrap();
        let body = serde_json::json!({"code":0,"msg":"ok","data":{"version":"1","players":["netease"]}}).to_string();
        let response = format!(
            "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
            body.len(),
            body
        );
        stream.write_all(response.as_bytes()).unwrap();
        drop(stream);

        let (stream, _) = listener.accept().unwrap();
        let mut socket = tokio_tungstenite::tungstenite::accept(stream).unwrap();
        let frame = serde_json::json!({
            "type":"playback_resume",
            "player":"netease",
            "data":{"position":12.5,"progress":0.25}
        });
        socket.send(tokio_tungstenite::tungstenite::Message::Text(frame.to_string().into())).unwrap();
    });

    let (client, receiver) =
        start_playercap_client(format!("127.0.0.1:{port}"), Some("netease".to_owned()), Duration::from_millis(30));
    receive(&receiver, |event| matches!(event, PlayerCapClientEvent::ServiceStatus(_)));
    let frame = receive(
        &receiver,
        |event| matches!(event, PlayerCapClientEvent::Frame(frame) if frame.kind == "playback_resume"),
    );
    let PlayerCapClientEvent::Frame(frame) = frame else { unreachable!() };
    assert_eq!(frame.player, "netease");
    assert_eq!(frame.data["position"], 12.5);
    drop(client);
}
