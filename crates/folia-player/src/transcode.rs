// Transcode fallback for audio symphonia cannot decode: ffmpeg re-encodes the source to FLAC
// in a content-keyed cache, and the lane retries its open against the cached file — the port
// of upstream's electron/transcode/ service, adapted to the direct-decode architecture (the
// flac output re-enters the normal symphonia path instead of a custom protocol serving a media
// element). Encode arguments, DSD rate handling, output validation and cache-key contract are
// upstream-exact (runner.cjs / cache.cjs).

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::RwLock;

/// cache.cjs CACHE_VERSION — the version string participates in every key, so a format change
/// invalidates all published entries.
const CACHE_VERSION: &str = "audio-v2-source-rate-stereo";
/// runner.cjs: the one rate DSD is brought down to; divides every 44.1 kHz-family DSD rate.
const DSD_PCM_RATE: u32 = 88200;
/// runner.cjs: stderr is diagnostics-only and bounded.
const MAX_STDERR_CHARS: usize = 32 * 1024;

#[derive(Clone)]
pub struct TranscodeConfig {
    pub enabled: bool,
    pub cache_dir: PathBuf,
}

static CONFIG: RwLock<Option<TranscodeConfig>> = RwLock::new(None);

/// Installs the runtime configuration. Called at startup and whenever the
/// `playback.transcode_fallback` setting flips.
pub fn configure(enabled: bool, cache_dir: PathBuf) {
    if let Ok(mut slot) = CONFIG.write() {
        *slot = Some(TranscodeConfig { enabled, cache_dir: cache_dir.join("transcode-cache") });
    }
}

/// --- sha256, matching cache.cjs's crypto.createHash('sha256') exactly. ---

const SHA256_K: [u32; 64] = [
    0x428a2f98, 0x71374491, 0xb5c0fbcf, 0xe9b5dba5, 0x3956c25b, 0x59f111f1, 0x923f82a4, 0xab1c5ed5,
    0xd807aa98, 0x12835b01, 0x243185be, 0x550c7dc3, 0x72be5d74, 0x80deb1fe, 0x9bdc06a7, 0xc19bf174,
    0xe49b69c1, 0xefbe4786, 0x0fc19dc6, 0x240ca1cc, 0x2de92c6f, 0x4a7484aa, 0x5cb0a9dc, 0x76f988da,
    0x983e5152, 0xa831c66d, 0xb00327c8, 0xbf597fc7, 0xc6e00bf3, 0xd5a79147, 0x06ca6351, 0x14292967,
    0x27b70a85, 0x2e1b2138, 0x4d2c6dfc, 0x53380d13, 0x650a7354, 0x766a0abb, 0x81c2c92e, 0x92722c85,
    0xa2bfe8a1, 0xa81a664b, 0xc24b8b70, 0xc76c51a3, 0xd192e819, 0xd6990624, 0xf40e3585, 0x106aa070,
    0x19a4c116, 0x1e376c08, 0x2748774c, 0x34b0bcb5, 0x391c0cb3, 0x4ed8aa4a, 0x5b9cca4f, 0x682e6ff3,
    0x748f82ee, 0x78a5636f, 0x84c87814, 0x8cc70208, 0x90befffa, 0xa4506ceb, 0xbef9a3f7, 0xc67178f2,
];

fn sha256_hex(data: &[u8]) -> String {
    let mut h: [u32; 8] =
        [0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a, 0x510e527f, 0x9b05688c, 0x1f83d9ab, 0x5be0cd19];
    let bitlen = (data.len() as u64).wrapping_mul(8);
    let mut msg = data.to_vec();
    msg.push(0x80);
    while msg.len() % 64 != 56 {
        msg.push(0);
    }
    msg.extend_from_slice(&bitlen.to_be_bytes());
    for block in msg.chunks_exact(64) {
        let mut w = [0u32; 64];
        for (i, word) in w.iter_mut().take(16).enumerate() {
            *word = u32::from_be_bytes([block[i * 4], block[i * 4 + 1], block[i * 4 + 2], block[i * 4 + 3]]);
        }
        for i in 16..64 {
            let s0 = w[i - 15].rotate_right(7) ^ w[i - 15].rotate_right(18) ^ (w[i - 15] >> 3);
            let s1 = w[i - 2].rotate_right(17) ^ w[i - 2].rotate_right(19) ^ (w[i - 2] >> 10);
            w[i] = w[i - 16].wrapping_add(s0).wrapping_add(w[i - 7]).wrapping_add(s1);
        }
        let (mut a, mut b, mut c, mut d, mut e, mut f, mut g, mut hh) =
            (h[0], h[1], h[2], h[3], h[4], h[5], h[6], h[7]);
        for i in 0..64 {
            let s1 = e.rotate_right(6) ^ e.rotate_right(11) ^ e.rotate_right(25);
            let ch = (e & f) ^ ((!e) & g);
            let t1 = hh.wrapping_add(s1).wrapping_add(ch).wrapping_add(SHA256_K[i]).wrapping_add(w[i]);
            let s0 = a.rotate_right(2) ^ a.rotate_right(13) ^ a.rotate_right(22);
            let maj = (a & b) ^ (a & c) ^ (b & c);
            let t2 = s0.wrapping_add(maj);
            hh = g;
            g = f;
            f = e;
            e = d.wrapping_add(t1);
            d = c;
            c = b;
            b = a;
            a = t1.wrapping_add(t2);
        }
        h[0] = h[0].wrapping_add(a);
        h[1] = h[1].wrapping_add(b);
        h[2] = h[2].wrapping_add(c);
        h[3] = h[3].wrapping_add(d);
        h[4] = h[4].wrapping_add(e);
        h[5] = h[5].wrapping_add(f);
        h[6] = h[6].wrapping_add(g);
        h[7] = h[7].wrapping_add(hh);
    }
    h.iter().map(|word| format!("{word:08x}")).collect()
}

/// cache.cjs buildTranscodeCacheKey: sha256 of the JSON identity tuple. The port's source
/// identity is the path (kind local — upstream's songKey slot) plus length+mtime as
/// sourceRevision, the same invalidation semantics upstream's revision string carries.
pub fn cache_key(path: &Path, len: u64, mtime_ms: u64) -> String {
    let song_key = serde_json::to_string(&path.to_string_lossy()).unwrap_or_else(|_| "\"\"".into());
    let identity = format!(
        "{{\"version\":\"{CACHE_VERSION}\",\"kind\":\"local\",\"songKey\":{song_key},\"sourceRevision\":\"{len}:{mtime_ms}\"}}"
    );
    sha256_hex(identity.as_bytes())
}

/// ffmpeg.cjs resolveFfmpeg: development override first, then the system PATH.
pub fn resolve_ffmpeg() -> Option<PathBuf> {
    if cfg!(debug_assertions)
        && let Some(asked) = std::env::var("FOLIA_EXPORT_FFMPEG").ok().filter(|asked| !asked.trim().is_empty())
    {
        let path = PathBuf::from(asked.trim());
        if path.is_file() {
            return Some(path);
        }
    }
    let (probe, args): (&str, &[&str]) = if cfg!(windows) { ("where", &["ffmpeg"]) } else { ("which", &["ffmpeg"]) };
    let output = Command::new(probe).args(args.iter()).output().ok()?;
    if !output.status.success() {
        return None;
    }
    let stdout = String::from_utf8_lossy(&output.stdout);
    let first = stdout.lines().map(str::trim).find(|line| !line.is_empty())?;
    Some(PathBuf::from(first))
}

fn is_dsd_input(path: &Path) -> bool {
    matches!(path.extension().and_then(|ext| ext.to_str()).map(|ext| ext.to_ascii_lowercase()), Some(ext) if ext == "dsf" || ext == "dff")
}

/// runner.cjs encodeArgs, flac branch: strict single-stream stereo flac at compression 5,
/// DSD inputs pinned to 88.2 kHz.
pub fn encode_args(input: &Path, output: &Path) -> Vec<String> {
    let mut args: Vec<String> =
        ["-hide_banner", "-nostdin", "-v", "error", "-xerror", "-y"].iter().map(|s| s.to_string()).collect();
    args.push("-i".into());
    args.push(input.to_string_lossy().into_owned());
    for flag in ["-map", "0:a:0", "-vn", "-sn", "-dn", "-map_metadata", "-1", "-ac", "2"] {
        args.push(flag.into());
    }
    if is_dsd_input(input) {
        args.push("-ar".into());
        args.push(DSD_PCM_RATE.to_string());
    }
    for flag in ["-c:a", "flac", "-compression_level", "5", "-f", "flac"] {
        args.push(flag.into());
    }
    args.push(output.to_string_lossy().into_owned());
    args
}

/// runner.cjs validateArgs: the published output must fully decode.
pub fn validate_args(output: &Path) -> Vec<String> {
    let mut args: Vec<String> =
        ["-hide_banner", "-nostdin", "-v", "error", "-xerror", "-i"].iter().map(|s| s.to_string()).collect();
    args.push(output.to_string_lossy().into_owned());
    for flag in ["-map", "0:a:0", "-f", "null", "-"] {
        args.push(flag.into());
    }
    args
}

fn run_ffmpeg(ffmpeg: &Path, args: &[String]) -> Result<(), String> {
    let output = Command::new(ffmpeg)
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .output()
        .map_err(|err| format!("cannot spawn ffmpeg: {err}"))?;
    if output.status.success() {
        return Ok(());
    }
    let mut stderr = String::from_utf8_lossy(&output.stderr).into_owned();
    if stderr.len() > MAX_STDERR_CHARS {
        stderr = stderr[stderr.len() - MAX_STDERR_CHARS..].to_owned();
    }
    Err(format!("ffmpeg exited with {:?}: {}", output.status.code(), stderr.trim()))
}

/// Transcodes `source` into the cache and returns the published flac path. Atomic publication:
/// encode into a sibling temporary name, validate, then rename — a crash mid-encode never
/// leaves a truncated file at the published path (cache.cjs publishCacheEntry semantics).
pub fn transcode_to_cache(config: &TranscodeConfig, ffmpeg: &Path, source: &Path) -> Result<PathBuf, String> {
    let meta = std::fs::metadata(source).map_err(|err| format!("cannot stat source: {err}"))?;
    let mtime_ms = meta
        .modified()
        .ok()
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0);
    let key = cache_key(source, meta.len(), mtime_ms);
    let directory = config.cache_dir.join(&key);
    let audio = directory.join("audio.flac");
    if audio.is_file() && std::fs::metadata(&audio).map(|m| m.len() >= 128).unwrap_or(false) {
        return Ok(audio);
    }
    std::fs::create_dir_all(&directory).map_err(|err| format!("cannot create cache directory: {err}"))?;
    let tmp = directory.join("audio.flac.tmp");
    let _ = std::fs::remove_file(&tmp);
    run_ffmpeg(ffmpeg, &encode_args(source, &tmp))?;
    let size = std::fs::metadata(&tmp).map_err(|err| format!("cannot stat output: {err}"))?.len();
    if size < 128 {
        let _ = std::fs::remove_file(&tmp);
        return Err("ffmpeg produced an empty audio file".into());
    }
    run_ffmpeg(ffmpeg, &validate_args(&tmp))?;
    std::fs::rename(&tmp, &audio).map_err(|err| format!("cannot publish cache entry: {err}"))?;
    Ok(audio)
}

/// The lane-decode failure hook: when the fallback is enabled and the input is a local file
/// ffmpeg can reach, returns an input repointed at the transcoded flac. Blocking — it runs on
/// the decoder thread where upstream's await-equivalent also blocks the load, never the mixer.
pub fn fallback_input(input: &folia_core::AudioInput) -> Option<folia_core::AudioInput> {
    let config = CONFIG.read().ok().and_then(|slot| slot.clone())?;
    if !config.enabled || input.download.is_some() || !input.path.is_file() {
        return None;
    }
    let ffmpeg = resolve_ffmpeg()?;
    let start = std::time::Instant::now();
    match transcode_to_cache(&config, &ffmpeg, &input.path) {
        Ok(flac) => {
            tracing::info!(
                source = %input.path.display(),
                elapsed_ms = start.elapsed().as_millis() as u64,
                "[TranscodeFallback] published cache entry"
            );
            let mut fallback = folia_core::AudioInput::from(flac);
            fallback.resolved_via = input.resolved_via.clone();
            fallback.replay_gain = input.replay_gain.clone();
            fallback.clip_start_ms = input.clip_start_ms;
            Some(fallback)
        }
        Err(err) => {
            tracing::warn!(source = %input.path.display(), error = %err, "[TranscodeFallback] ffmpeg transcode failed");
            None
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sha256_matches_known_vectors() {
        assert_eq!(sha256_hex(b""), "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855");
        assert_eq!(sha256_hex(b"abc"), "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad");
        let long = vec![b'a'; 1_000_000];
        assert_eq!(sha256_hex(&long), "cdc76e5c9914fb9281a1c7e284d73e67f1809a48a497200e046d39ccc7112cd0");
    }

    #[test]
    fn cache_key_is_stable_and_revision_sensitive() {
        let path = Path::new("C:\\music\\track.opus");
        let a = cache_key(path, 100, 5000);
        assert_eq!(a, cache_key(path, 100, 5000));
        assert_eq!(a.len(), 64);
        assert!(a.chars().all(|c| c.is_ascii_hexdigit()));
        assert_ne!(a, cache_key(path, 101, 5000));
        assert_ne!(a, cache_key(path, 100, 5001));
        assert_ne!(a, cache_key(Path::new("C:\\music\\other.opus"), 100, 5000));
    }

    #[test]
    fn encode_args_match_upstream_runner() {
        let args = encode_args(Path::new("in.opus"), Path::new("out.flac"));
        let joined = args.join(" ");
        assert!(joined.starts_with("-hide_banner -nostdin -v error -xerror -y -i in.opus"));
        assert!(joined.contains("-map 0:a:0 -vn -sn -dn -map_metadata -1 -ac 2"));
        assert!(joined.contains("-c:a flac -compression_level 5 -f flac"));
        assert!(joined.ends_with("out.flac"));
        assert!(!joined.contains("-ar"), "non-DSD inputs keep their own rate");
    }

    #[test]
    fn dsd_inputs_are_pinned_to_88200() {
        for ext in ["dsf", "dff", "DSF"] {
            let args = encode_args(Path::new(&format!("in.{ext}")), Path::new("out.flac"));
            assert!(args.join(" ").contains("-ar 88200"), "ext {ext}");
        }
    }

    #[test]
    fn validate_args_decode_to_null() {
        let args = validate_args(Path::new("out.flac"));
        let joined = args.join(" ");
        assert!(joined.contains("-i out.flac"));
        assert!(joined.ends_with("-map 0:a:0 -f null -"));
    }

    #[test]
    fn fallback_is_inert_without_configuration() {
        let input = folia_core::AudioInput::from(PathBuf::from("nonexistent.opus"));
        // Unconfigured or file-missing inputs never produce a fallback.
        assert!(fallback_input(&input).is_none());
    }
}
