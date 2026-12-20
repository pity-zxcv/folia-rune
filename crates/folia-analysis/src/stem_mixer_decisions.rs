//! Stem mixer availability and failure classification decisions.

/// `stemMixerDeviceBlock` with browser/model/GPU probe results injected by the host.
/// `device_capable` is upstream's conjunction of window/Electron weights bridge, WebGPU,
/// model availability and `gpuStemsUsable()`.
pub fn stem_mixer_device_block(device_capable: bool, on_screen_usable: bool) -> Option<&'static str> {
    if !device_capable {
        return Some("noGpu");
    }
    if on_screen_usable { None } else { Some("tooSlow") }
}

/// `stemMixerBlock`: machine block first, then automix, hifi and external-route blocks.
pub fn stem_mixer_block(
    device_capable: bool,
    on_screen_usable: bool,
    automix: bool,
    hifi: bool,
    external: bool,
) -> Option<&'static str> {
    stem_mixer_device_block(device_capable, on_screen_usable).or(if automix {
        Some("automix")
    } else if hifi {
        Some("hifi")
    } else if external {
        Some("external")
    } else {
        None
    })
}

/// `stemMixerFailureOf`.
pub fn stem_mixer_failure_of(
    reached: Option<u64>,
    missing: Option<&str>,
    undecodable: bool,
    refused: bool,
) -> &'static str {
    if reached.is_none() {
        if let Some(missing) = missing {
            return match missing {
                "notCached" => "notCached",
                "unreadable" => "unreadable",
                "preview" => "preview",
                "decode" => "decode",
                "gpu" => "gpu",
                "player" => "player",
                _ => "gpu",
            };
        }
        return if undecodable { "decode" } else { "gpu" };
    }
    if refused { "player" } else { "gpu" }
}

/// `stemMixerFailureFinal`.
pub fn stem_mixer_failure_final(failure: &str) -> bool {
    failure == "preview" || failure == "decode"
}
