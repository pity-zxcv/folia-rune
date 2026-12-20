use crate::WebObsSource;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WebObsTargetInput {
    pub enable_now_playing_stage: bool,
    pub enable_player_cap_stage: bool,
    pub player_cap_host: String,
    pub player_cap_player: String,
    pub player_cap_time_basis: String,
    pub player_cap_sticky: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WebObsTarget {
    pub source: WebObsSource,
    pub host: String,
    /// Ordered like upstream object insertion: player, then basis, then sticky.
    pub extra: Vec<(String, String)>,
}

/// `resolveWebObsTarget` with the stage settings object explicit. PlayerCap omits values equal to
/// the browser page defaults, so default setups produce a clean URL.
pub fn resolve_web_obs_target(input: &WebObsTargetInput) -> Option<WebObsTarget> {
    let source = crate::select_web_obs_source(input.enable_now_playing_stage, input.enable_player_cap_stage)?;
    if source == WebObsSource::NowPlaying {
        return Some(WebObsTarget { source, host: String::new(), extra: Vec::new() });
    }
    let host = if !input.player_cap_host.is_empty() && input.player_cap_host != "localhost:8765" {
        input.player_cap_host.clone()
    } else {
        String::new()
    };
    let mut extra = Vec::new();
    if !input.player_cap_player.is_empty() {
        extra.push(("nxpcPlayer".to_owned(), input.player_cap_player.clone()));
    }
    if input.player_cap_time_basis == "timestamp" {
        extra.push(("nxpcBasis".to_owned(), "timestamp".to_owned()));
    }
    if !input.player_cap_sticky {
        extra.push(("nxpcSticky".to_owned(), "0".to_owned()));
    }
    Some(WebObsTarget { source, host, extra })
}
