use folia_app_rune::online_host::OnlineHost;
use folia_core::{AudioQuality, OnlineId, Track};

fn temp_dir(name: &str) -> std::path::PathBuf {
    let stamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|duration| duration.as_nanos())
        .unwrap_or(0);
    let path = std::env::temp_dir().join(format!("folia-rune-online-host-{name}-{}-{stamp}", std::process::id()));
    std::fs::create_dir_all(&path).unwrap();
    path
}

#[test]
fn audio_job_completes_without_blocking_the_caller() {
    let cache = temp_dir("cache");
    let mut host = OnlineHost::new(cache, format!("folia-rune-test-{}", std::process::id())).unwrap();
    let online = OnlineId { provider: "missing-provider".into(), id: "song".into() };
    let track = Track { id: online.track_id(), online: Some(online), title: "Song".into(), ..Track::default() };

    host.start_audio(&track, AudioQuality::High);
    let result = (0..200).find_map(|_| {
        if let Some(result) = host.poll_audio(track.id) {
            return Some(result);
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
        None
    });

    assert!(matches!(result, Some(Err(folia_omni::OmniError::UnknownProvider(provider))) if provider == "missing-provider"));
}

#[test]
fn changing_tracks_invalidates_a_stale_audio_answer() {
    let cache = temp_dir("stale-cache");
    let mut host = OnlineHost::new(cache, format!("folia-rune-test-stale-{}", std::process::id())).unwrap();
    let first = OnlineId { provider: "missing-provider".into(), id: "one".into() };
    let first = Track { id: first.track_id(), online: Some(first), title: "One".into(), ..Track::default() };
    let second = OnlineId { provider: "missing-provider".into(), id: "two".into() };
    let second = Track { id: second.track_id(), online: Some(second), title: "Two".into(), ..Track::default() };

    host.start_audio(&first, AudioQuality::High);
    host.start_audio(&second, AudioQuality::High);
    assert!(host.poll_audio(first.id).is_none());

    let result = (0..200).find_map(|_| {
        if let Some(result) = host.poll_audio(second.id) {
            return Some(result);
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
        None
    });
    assert!(matches!(result, Some(Err(folia_omni::OmniError::UnknownProvider(provider))) if provider == "missing-provider"));
}
