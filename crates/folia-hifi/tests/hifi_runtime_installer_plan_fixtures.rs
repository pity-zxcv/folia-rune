use folia_hifi::{ArchiveEntry, download_sources_for, embedded_manifest, resolve_install_target, safe_entry_segments};
use serde_json::Value;

fn compare_target(label: &str, expected: &Value, actual: Option<folia_hifi::RuntimeInstallTarget>) {
    if expected.is_null() {
        assert!(actual.is_none(), "{label} should not resolve");
        return;
    }
    let actual = actual.unwrap_or_else(|| panic!("{label} should resolve"));
    assert_eq!(actual.version, expected["version"].as_str().unwrap(), "{label} version");
    assert_eq!(actual.build.url, expected["url"].as_str().unwrap(), "{label} url");
    assert_eq!(actual.build.bytes, expected["bytes"].as_u64().unwrap(), "{label} bytes");
    assert_eq!(actual.build.sha256, expected["sha256"].as_str().unwrap(), "{label} sha256");
    assert_eq!(actual.build.archive, expected["archive"].as_str().unwrap(), "{label} archive");
    assert_eq!(actual.build.tarball.as_deref(), expected["tarball"].as_str(), "{label} tarball");
    assert_eq!(actual.build.executable, expected["executable"].as_str().unwrap(), "{label} executable");
    assert_eq!(actual.build.min_os_version.as_deref(), expected["minOsVersion"].as_str(), "{label} min os");
}

fn entry_json(entry: ArchiveEntry) -> Value {
    match entry {
        ArchiveEntry::Directory | ArchiveEntry::Unsafe => Value::Null,
        ArchiveEntry::File(segments) => Value::Array(segments.into_iter().map(Value::String).collect()),
    }
}

#[test]
fn installer_plan_matches_upstream_fixture() {
    let fixture: Value = serde_json::from_str(include_str!("fixtures/hifi-runtime-installer-plan-fixture.json")).unwrap();
    let manifest = embedded_manifest();
    let targets = &fixture["targets"];
    compare_target("win32X64", &targets["win32X64"], resolve_install_target(&manifest, "win32", "x64", None));
    compare_target("win32Arm64", &targets["win32Arm64"], resolve_install_target(&manifest, "win32", "arm64", None));
    compare_target("darwinArm64Mac15", &targets["darwinArm64Mac15"], resolve_install_target(&manifest, "darwin", "arm64", Some("15.1")));
    compare_target("darwinArm64Mac14", &targets["darwinArm64Mac14"], resolve_install_target(&manifest, "darwin", "arm64", Some("14.5")));
    compare_target("darwinX64Mac14", &targets["darwinX64Mac14"], resolve_install_target(&manifest, "darwin", "x64", Some("14.5")));
    compare_target("linuxX64", &targets["linuxX64"], resolve_install_target(&manifest, "linux", "x64", None));

    let win = resolve_install_target(&manifest, "win32", "x64", None).unwrap();
    let expected_sources: Vec<String> = fixture["winDownloadSources"].as_array().unwrap().iter().map(|url| url.as_str().unwrap().to_owned()).collect();
    assert_eq!(download_sources_for(&manifest, &win.build), expected_sources);

    let entries = &fixture["safeEntries"];
    assert_eq!(entry_json(safe_entry_segments("mpv.exe")), entries["file"]);
    assert_eq!(entry_json(safe_entry_segments("mpv.app/Contents/MacOS/mpv")), entries["nested"]);
    assert_eq!(entry_json(safe_entry_segments("mpv.app/Contents/")), entries["directory"]);
    assert_eq!(entry_json(safe_entry_segments("")), entries["empty"]);
    assert_eq!(safe_entry_segments("../mpv.exe"), ArchiveEntry::Unsafe);
    assert_eq!(safe_entry_segments("a/../mpv.exe"), ArchiveEntry::Unsafe);
    assert_eq!(safe_entry_segments("/mpv.exe"), ArchiveEntry::Unsafe);
    assert_eq!(safe_entry_segments("a\\mpv.exe"), ArchiveEntry::Unsafe);
    assert_eq!(safe_entry_segments("C:/mpv.exe"), ArchiveEntry::Unsafe);
}
