use std::path::PathBuf;

use folia_hifi::{RuntimeProbe, RuntimeSource, select_runtime_status};
use serde_json::Value;

fn probe(path: &str, source: RuntimeSource, version: &str) -> RuntimeProbe {
    RuntimeProbe {
        path: PathBuf::from(path),
        source,
        version: version.to_owned(),
        raw_version_line: format!("mpv v{version} Copyright"),
    }
}

fn probes(entries: &[(&str, RuntimeSource, &str)]) -> Vec<RuntimeProbe> {
    entries.iter().map(|(path, source, version)| probe(path, *source, version)).collect()
}

#[test]
fn runtime_detection_matches_upstream_fixture() {
    let fixture: Value = serde_json::from_str(include_str!("fixtures/hifi-runtime-detect-fixture.json")).unwrap();
    let downloaded = "/fixture/apps/Folia/hifi-runtime/mpv/0.41.0/mpv.app/Contents/MacOS/mpv";
    let manual = "/opt/manual/mpv";
    let env = "/env/bin/mpv";
    let path = "/path/bin/mpv";
    let common = "/opt/homebrew/bin/mpv";
    for case in fixture.as_array().unwrap() {
        let label = case["label"].as_str().unwrap();
        let (manual_given, manual_probe, automatic) = match label {
            "priorityManual" => (
                true,
                Some(probe(manual, RuntimeSource::Manual, "0.41.0")),
                probes(&[
                    (downloaded, RuntimeSource::Downloaded, "0.41.0"),
                    (env, RuntimeSource::System, "0.41.0"),
                    (path, RuntimeSource::System, "0.41.0"),
                    (common, RuntimeSource::System, "0.41.0"),
                ]),
            ),
            "priorityDownloaded" => (
                false,
                None,
                probes(&[
                    (downloaded, RuntimeSource::Downloaded, "0.41.0"),
                    (env, RuntimeSource::System, "0.41.0"),
                    (path, RuntimeSource::System, "0.41.0"),
                    (common, RuntimeSource::System, "0.41.0"),
                ]),
            ),
            "manualMissingFallsBack" => (true, None, probes(&[(downloaded, RuntimeSource::Downloaded, "0.41.0")])),
            "manualNotMpvFallsBack" => (true, None, probes(&[(env, RuntimeSource::System, "0.41.0")])),
            "manualTooOldFallsBack" => (
                true,
                Some(probe(manual, RuntimeSource::Manual, "0.38.0")),
                probes(&[(path, RuntimeSource::System, "0.41.0")]),
            ),
            "onlyTooOld" => (false, None, probes(&[(common, RuntimeSource::System, "0.38.0")])),
            "none" => (false, None, Vec::new()),
            other => panic!("unknown fixture case {other}"),
        };
        let actual = select_runtime_status(manual_given, manual_probe, automatic, "darwin");
        let expected = &case["status"];
        assert_eq!(actual.available, expected["available"].as_bool().unwrap(), "{label} available");
        assert_eq!(actual.path.as_ref().map(|path| path.to_string_lossy().into_owned()), expected["path"].as_str().map(str::to_owned), "{label} path");
        assert_eq!(actual.version.as_deref(), expected["version"].as_str(), "{label} version");
        let source = expected["source"].as_str().map(|source| match source {
            "manual" => RuntimeSource::Manual,
            "downloaded" => RuntimeSource::Downloaded,
            "system" => RuntimeSource::System,
            other => panic!("unknown source {other}"),
        });
        assert_eq!(actual.source, source, "{label} source");
        assert_eq!(actual.error_code.as_deref(), expected["errorCode"].as_str(), "{label} errorCode");
        assert_eq!(actual.manual_path_rejected, expected["manualPathRejected"].as_bool().unwrap(), "{label} manual rejection");
        assert_eq!(actual.dop_capable, expected["dopCapable"].as_bool().unwrap(), "{label} dop");
    }
}
