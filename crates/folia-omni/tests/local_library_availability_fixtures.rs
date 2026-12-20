use folia_omni::{LocalLibraryEnvironment, get_local_library_availability};
use serde_json::Value;

fn env(
    has_window: bool,
    has_electron: bool,
    has_location: bool,
    protocol: Option<&'static str>,
    hostname: Option<&'static str>,
    secure: bool,
    picker: bool,
    storage: bool,
) -> LocalLibraryEnvironment {
    LocalLibraryEnvironment {
        has_window,
        has_electron,
        has_location,
        protocol,
        hostname,
        is_secure_context: secure,
        has_directory_picker: picker,
        has_storage_directory: storage,
    }
}

#[test]
fn local_library_availability_matches_upstream_fixture() {
    let fixture: Value = serde_json::from_str(include_str!("fixtures/local-availability-fixture.json")).unwrap();
    for row in fixture.as_array().unwrap() {
        let environment = match row[0].as_str().unwrap() {
            "no-window" => env(false, false, false, None, None, false, false, false),
            "electron" => env(true, true, true, Some("http:"), Some("x"), false, false, false),
            "no-location" => env(true, false, false, None, None, true, false, false),
            "http-host" => env(true, false, true, Some("http:"), Some("x.test"), true, true, true),
            "localhost-http" => env(true, false, true, Some("http:"), Some("localhost"), true, true, true),
            "127-http" => env(true, false, true, Some("http:"), Some("127.0.0.1"), true, true, true),
            "v6-http" => env(true, false, true, Some("http:"), Some("[::1]"), true, true, true),
            "insecure-context" => env(true, false, true, Some("https:"), Some("x.test"), false, true, true),
            "no-picker" => env(true, false, true, Some("https:"), Some("x.test"), true, false, true),
            _ => env(true, false, true, Some("https:"), Some("x.test"), true, true, true),
        };
        assert_eq!(serde_json::to_value(get_local_library_availability(environment)).unwrap(), row[1], "{row}");
    }
}
