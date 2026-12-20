// mpv launch arguments and command construction; pure functions mirroring electron/hifi/mpvArgs.cjs.

const AUDIO_DEVICE_MAX_CHARS: usize = 512;
const LOADFILE_MODES: [&str; 2] = ["replace", "append"];

pub const AUDIO_CLIENT_NAME: &str = "Folia HiFi";
pub const MIN_MPV_VERSION: &str = "0.39.0";
pub const DOP_AFTER_VERSION: &str = "0.41.0";

/// Correctly ordered base arguments. Kept as a function because the client name contains a space and
/// must remain one process argument.
pub fn base_args() -> Vec<String> {
    [
        "--idle=yes",
        "--no-config",
        "--no-video",
        "--audio-display=no",
        "--load-scripts=no",
        "--ytdl=no",
        "--osc=no",
        "--input-default-bindings=no",
        "--input-terminal=no",
        "--input-media-keys=no",
        "--media-controls=no",
        "--terminal=no",
        "--msg-level=all=warn",
        "--keep-open=yes",
        "--gapless-audio=weak",
        "--prefetch-playlist=yes",
        "--replaygain=no",
        "--af=",
        "--audio-pitch-correction=no",
        "--audio-normalize-downmix=no",
        "--audio-channels=auto",
        "--volume=100",
        "--volume-max=100",
        "--audio-fallback-to-null=no",
    ]
    .into_iter()
    .map(str::to_owned)
    .chain([format!("--audio-client-name={AUDIO_CLIENT_NAME}")])
    .collect()
}

fn has_control(text: &str) -> bool {
    text.chars().any(|character| character.is_control())
}

/// Settings-stored device names are never command-line shell input; control and mpv-unlisted punctuation are rejected.
pub fn sanitize_audio_device(value: Option<&str>) -> String {
    let Some(value) = value else { return "auto".to_owned() };
    if value.trim().is_empty() || value.len() > AUDIO_DEVICE_MAX_CHARS || has_control(value) {
        return "auto".to_owned();
    }
    let valid_general = value.chars().enumerate().all(|(index, character)| {
        character.is_ascii_alphanumeric()
            || matches!(character, ' ' | '.' | '_' | ':' | '=' | ',' | '/' | '+' | '{' | '}' | '~' | '-')
            || (index == 0 && character.is_ascii_alphabetic())
    });
    if !valid_general || !value.chars().next().is_some_and(|character| character.is_ascii_alphanumeric()) {
        return "auto".to_owned();
    }
    if value.to_ascii_lowercase().starts_with("alsa/") {
        let tail = &value[5..];
        let safe_alsa = tail.chars().all(|character| {
            character.is_ascii_alphanumeric() || matches!(character, '.' | '_' | ':' | '=' | ',' | '+' | '-')
        });
        let unsafe_plugin = ["file", "tee", "pipe", "shm", "ladspa", "hooks", "meter", "exec", "shell"]
            .iter()
            .any(|plugin| tail.split(['/', ':', ',', '=']).any(|part| part.eq_ignore_ascii_case(plugin)));
        if !safe_alsa || unsafe_plugin {
            return "auto".to_owned();
        }
    }
    value.to_owned()
}

/// Linux hardware devices are direct regardless of this switch; exclusivity there is a PipeWire/PulseAudio stream hint.
pub fn effective_exclusive(platform: &str, exclusive: bool) -> bool {
    exclusive && platform != "linux"
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum IpcKind {
    Fd,
    Pipe(String),
}

pub fn build_pipe_name(hex: &str) -> Result<String, ArgsError> {
    if hex.is_empty() || !hex.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return Err(ArgsError::InvalidPipeHex);
    }
    Ok(format!(r"\.\pipe\folia-hifi-{hex}"))
}

pub fn ipc_arg(platform: &str, ipc: &IpcKind) -> Result<String, ArgsError> {
    match ipc {
        IpcKind::Fd => {
            if platform == "windows" || platform == "win32" {
                Err(ArgsError::FdUnsupported)
            } else {
                Ok("--input-ipc-client=fd://3".to_owned())
            }
        }
        IpcKind::Pipe(path) => {
            if path.is_empty() || has_control(path) {
                Err(ArgsError::InvalidPipePath)
            } else {
                Ok(format!("--input-ipc-server={path}"))
            }
        }
    }
}

/// Startup arguments. The requested device is not placed on the command line; the session validates it
/// against mpv's own device list and applies it through IPC after startup.
pub fn build_mpv_args(
    platform: &str,
    ipc: &IpcKind,
    exclusive: bool,
    dsd_mode: &str,
    ao_override: Option<&str>,
) -> Result<Vec<String>, ArgsError> {
    let mut args = base_args();
    args.push("--audio-device=auto".to_owned());
    args.push(format!("--audio-exclusive={}", if effective_exclusive(platform, exclusive) { "yes" } else { "no" }));
    if dsd_mode == "dop" {
        args.push("--audio-spdif=dsd".to_owned());
    }
    args.push(ipc_arg(platform, ipc)?);
    if let Some(ao) = ao_override.filter(|ao| !ao.is_empty()) {
        if !ao.bytes().all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b',' | b'-')) {
            return Err(ArgsError::InvalidAoOverride);
        }
        args.push(format!("--ao={ao}"));
    }
    Ok(args)
}

pub fn build_loadfile_command(url: &str, mode: &str, start_sec: f64) -> Result<Vec<serde_json::Value>, ArgsError> {
    if url.is_empty() {
        return Err(ArgsError::EmptyLoadUrl);
    }
    if !LOADFILE_MODES.contains(&mode) {
        return Err(ArgsError::InvalidLoadMode);
    }
    let mut command =
        vec![serde_json::Value::from("loadfile"), serde_json::Value::from(url), serde_json::Value::from(mode)];
    if start_sec.is_finite() && start_sec > 0.0 {
        command.push(serde_json::Value::from(-1));
        command.push(serde_json::Value::from(format!("start={start_sec:.3}")));
    }
    Ok(command)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum ArgsError {
    #[error("HiFi pipe name needs a hex string")]
    InvalidPipeHex,
    #[error("HiFi fd IPC is not available on Windows")]
    FdUnsupported,
    #[error("HiFi pipe IPC needs a path")]
    InvalidPipePath,
    #[error("HiFi ao override is invalid")]
    InvalidAoOverride,
    #[error("HiFi loadfile needs a url")]
    EmptyLoadUrl,
    #[error("HiFi loadfile mode must be replace or append")]
    InvalidLoadMode,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn base_args_disable_processing_and_user_configuration() {
        let args = base_args();
        assert!(args.contains(&"--no-config".to_owned()));
        assert!(args.contains(&"--af=".to_owned()));
        assert!(args.contains(&"--replaygain=no".to_owned()));
        assert!(args.contains(&"--volume=100".to_owned()));
        assert_eq!(args.iter().filter(|arg| arg.as_str() == "--idle=yes").count(), 1);
    }

    #[test]
    fn unsafe_alsa_devices_fall_back_to_auto() {
        assert_eq!(sanitize_audio_device(Some("bad;device")), "auto");
    }

    #[test]
    fn loadfile_uses_four_argument_start_form_only_when_needed() {
        let command = build_loadfile_command("http://127.0.0.1/a", "replace", 1.2345).unwrap();
        assert_eq!(command[3], serde_json::Value::from(-1));
        assert_eq!(command[4], serde_json::Value::from("start=1.234"));
        assert_eq!(build_loadfile_command("x", "replace", 0.0).unwrap().len(), 3);
    }
}
