// Browser local-library availability policy.

use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LocalLibraryEnvironment {
    pub has_window: bool,
    pub has_electron: bool,
    pub has_location: bool,
    pub protocol: Option<&'static str>,
    pub hostname: Option<&'static str>,
    pub is_secure_context: bool,
    pub has_directory_picker: bool,
    pub has_storage_directory: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LocalLibraryAvailability {
    pub supported: bool,
    pub reason: Option<&'static str>,
}

fn availability(supported: bool, reason: Option<&'static str>) -> LocalLibraryAvailability {
    LocalLibraryAvailability { supported, reason }
}

pub fn get_local_library_availability(environment: LocalLibraryEnvironment) -> LocalLibraryAvailability {
    if !environment.has_window {
        return availability(false, Some("file-system-api-unavailable"));
    }
    if environment.has_electron {
        return availability(true, None);
    }
    if !environment.has_location {
        return availability(false, Some("file-system-api-unavailable"));
    }
    let is_localhost = matches!(environment.hostname, Some("localhost" | "127.0.0.1" | "[::1]"));
    if !(environment.protocol == Some("https:") || is_localhost) || !environment.is_secure_context {
        return availability(false, Some("insecure-http"));
    }
    if !environment.has_directory_picker || !environment.has_storage_directory {
        return availability(false, Some("file-system-api-unavailable"));
    }
    availability(true, None)
}
