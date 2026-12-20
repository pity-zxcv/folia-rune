//! OBS browser-source host lifecycle: upstream electron-main's server sync
//! (`syncObsBrowserSourceServerState`) adapted to the rune app's in-process server.

use std::path::{Path, PathBuf};

use folia_obs::{ObsServerConfig, ObsServerHandle, install_obs_overlay_assets};
use folia_store::ObsSettings;

pub struct ObsHost {
    server: Option<ObsServerHandle>,
    static_root: Option<PathBuf>,
    pub last_error: Option<String>,
}

impl ObsHost {
    pub fn new() -> Self {
        Self { server: None, static_root: None, last_error: None }
    }

    pub fn server(&self) -> Option<&ObsServerHandle> {
        self.server.as_ref()
    }

    /// Start the loopback server exactly when enabled and stop it when disabled.
    /// Returns true when a generated token must be persisted by the caller.
    pub fn sync(&mut self, settings: &mut ObsSettings, cache_dir: Option<&Path>) -> bool {
        if !settings.browser_source_enabled {
            self.server = None;
            return false;
        }
        if self.server.is_some() {
            return false;
        }
        let Some(cache_dir) = cache_dir else {
            self.last_error = Some("cache directory unavailable".to_owned());
            return false;
        };
        let static_root = cache_dir.join("obs-overlay");
        if self.static_root.as_deref() != Some(static_root.as_path()) {
            match install_obs_overlay_assets(&static_root) {
                Ok(_) => self.static_root = Some(static_root.clone()),
                Err(error) => {
                    self.last_error = Some(error.to_string());
                    return false;
                }
            }
        }
        match ObsServerHandle::start(ObsServerConfig {
            enabled: true,
            port: settings.browser_source_port,
            token: settings.browser_source_token.clone(),
            static_root,
        }) {
            Ok(server) => {
                let generated = settings.browser_source_token.is_none();
                if generated {
                    settings.browser_source_token = Some(server.token().to_owned());
                }
                self.server = Some(server);
                self.last_error = None;
                generated
            }
            Err(error) => {
                self.last_error = Some(error.to_string());
                false
            }
        }
    }

    pub fn set_enabled(&self, enabled: bool) {
        if let Some(server) = &self.server {
            server.set_enabled(enabled);
        }
    }
}

impl Default for ObsHost {
    fn default() -> Self {
        Self::new()
    }
}
