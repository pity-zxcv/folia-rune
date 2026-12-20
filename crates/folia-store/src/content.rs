// Content filtering preferences that survive a restart.

use serde::{Deserialize, Serialize};

use crate::Domain;

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct ContentSettings {
    /// Leave songs marked explicit out of newly loaded online lists and the playback queue.
    pub hide_explicit: bool,
}

impl Domain for ContentSettings {
    const FILE: &'static str = "content.toml";
    const SCHEMA_VERSION: u32 = 1;
}
