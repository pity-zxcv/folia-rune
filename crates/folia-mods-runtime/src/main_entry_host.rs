//! The host boundary of a main entry: everything behind `__modhostInvoke` in the main-entry QuickJS
//! context. Unlike the client-facing `RuntimeHost` (fail-closed, per-service), main entries are
//! privileged upstream — the surface exists by default, and a host that cannot back a member answers
//! its upstream-shaped error. Transports, OS sealing, and user folders stay host-injected; the semantics
//! modules (`main_host`, `secrets_grants`, `media_rules`, `net_fetch`) provide the portable logic.

use std::collections::BTreeMap;

use serde_json::{json, Value};

/// The envelope every bridge answer takes: `{ok: true, result}` or `{ok: false, error: {message, code?}}`.
pub fn ok_envelope(result: Value) -> String {
    json!({ "ok": true, "result": result }).to_string()
}

pub fn err_envelope(message: impl Into<String>) -> String {
    json!({ "ok": false, "error": { "message": message.into() } }).to_string()
}

pub fn err_envelope_with_errno(message: impl Into<String>, errno: impl Into<String>) -> String {
    json!({ "ok": false, "error": { "message": message.into(), "errno": errno.into() } }).to_string()
}

/// Host services for one mod's main entry. All methods are synchronous: the mod runtime is a dedicated
/// worker thread, so a blocking transport does not stall anything else, and the pump loop drives the
/// promise chain when the call returns. Implementations must be `Send` — the worker thread owns them.
///
/// The default implementation is closed in upstream's shape: services answer the error a missing host
/// capability produces there (unavailable or a no-op null), never a panic.
pub trait MainEntryHost: Send + Sync + 'static {
    fn invoke(&self, mod_id: &str, service: &str, action: &str, payload: &Value) -> String {
        let _ = (mod_id, payload);
        err_envelope(format!("{service}.{action} is unavailable in this host"))
    }
}

/// A main-entry host with no backing services. Diagnostics answer null upstream-shaped, everything else
/// is unavailable.
#[derive(Debug, Default)]
pub struct NullMainEntryHost;

impl MainEntryHost for NullMainEntryHost {
    fn invoke(&self, _mod_id: &str, service: &str, action: &str, _payload: &Value) -> String {
        match (service, action) {
            ("diagnostics", "snapshot") | ("diagnostics", "selfCheck") => ok_envelope(Value::Null),
            ("windows", "mainWindowPresent") => ok_envelope(json!(false)),
            ("host", "locale") => ok_envelope(json!("en")),
            ("log", _) => ok_envelope(Value::Null),
            ("crypto", "sha256") => ok_envelope(json!(sha256_hex(
                &payload_hex(_payload).unwrap_or_default()
            ))),
            _ => err_envelope(format!("{service}.{action} is unavailable in this host")),
        }
    }
}

fn payload_hex(payload: &Value) -> Option<Vec<u8>> {
    let hex = payload.get("hex")?.as_str()?;
    let mut bytes = Vec::with_capacity(hex.len() / 2);
    let chars: Vec<char> = hex.chars().collect();
    for pair in chars.chunks(2) {
        if pair.len() == 2 {
            bytes.push(u8::from_str_radix(&pair.iter().collect::<String>(), 16).ok()?);
        }
    }
    Some(bytes)
}

/// SHA-256 in one shot for the crypto shim, implemented without a new dependency.
pub fn sha256_hex(data: &[u8]) -> String {
    // Compact SHA-256 (FIPS 180-4); the crypto shim buffers chunks and asks once.
    const K: [u32; 64] = [
        0x428a2f98, 0x71374491, 0xb5c0fbcf, 0xe9b5dba5, 0x3956c25b, 0x59f111f1, 0x923f82a4, 0xab1c5ed5,
        0xd807aa98, 0x12835b01, 0x243185be, 0x550c7dc3, 0x72be5d74, 0x80deb1fe, 0x9bdc06a7, 0xc19bf174,
        0xe49b69c1, 0xefbe4786, 0x0fc19dc6, 0x240ca1cc, 0x2de92c6f, 0x4a7484aa, 0x5cb0a9dc, 0x76f988da,
        0x983e5152, 0xa831c66d, 0xb00327c8, 0xbf597fc7, 0xc6e00bf3, 0xd5a79147, 0x06ca6351, 0x14292967,
        0x27b70a85, 0x2e1b2138, 0x4d2c6dfc, 0x53380d13, 0x650a7354, 0x766a0abb, 0x81c2c92e, 0x92722c85,
        0xa2bfe8a1, 0xa81a664b, 0xc24b8b70, 0xc76c51a3, 0xd192e819, 0xd6990624, 0xf40e3585, 0x106aa070,
        0x19a4c116, 0x1e376c08, 0x2748774c, 0x34b0bcb5, 0x391c0cb3, 0x4ed8aa4a, 0x5b9cca4f, 0x682e6ff3,
        0x748f82ee, 0x78a5636f, 0x84c87814, 0x8cc70208, 0x90befffa, 0xa4506ceb, 0xbef9a3f7, 0xc67178f2,
    ];
    let mut h: [u32; 8] = [0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a, 0x510e527f, 0x9b05688c, 0x1f83d9ab, 0x5be0cd19];
    let mut message = data.to_vec();
    let bit_len = (data.len() as u64) * 8;
    message.push(0x80);
    while message.len() % 64 != 56 {
        message.push(0);
    }
    message.extend_from_slice(&bit_len.to_be_bytes());
    for block in message.chunks_exact(64) {
        let mut w = [0u32; 64];
        for index in 0..16 {
            w[index] = u32::from_be_bytes([block[index * 4], block[index * 4 + 1], block[index * 4 + 2], block[index * 4 + 3]]);
        }
        for index in 16..64 {
            let s0 = w[index - 15].rotate_right(7) ^ w[index - 15].rotate_right(18) ^ (w[index - 15] >> 3);
            let s1 = w[index - 2].rotate_right(17) ^ w[index - 2].rotate_right(19) ^ (w[index - 2] >> 10);
            w[index] = w[index - 16].wrapping_add(s0).wrapping_add(w[index - 7]).wrapping_add(s1);
        }
        let (mut a, mut b, mut c, mut d, mut e, mut f, mut g, mut hh) = (h[0], h[1], h[2], h[3], h[4], h[5], h[6], h[7]);
        for index in 0..64 {
            let s1 = e.rotate_right(6) ^ e.rotate_right(11) ^ e.rotate_right(25);
            let ch = (e & f) ^ ((!e) & g);
            let temp1 = hh.wrapping_add(s1).wrapping_add(ch).wrapping_add(K[index]).wrapping_add(w[index]);
            let s0 = a.rotate_right(2) ^ a.rotate_right(13) ^ a.rotate_right(22);
            let maj = (a & b) ^ (a & c) ^ (b & c);
            let temp2 = s0.wrapping_add(maj);
            hh = g;
            g = f;
            f = e;
            e = d.wrapping_add(temp1);
            d = c;
            c = b;
            b = a;
            a = temp1.wrapping_add(temp2);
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

/// Random bytes for the crypto shim; host-injectable in principle, this default uses a counter-seeded
/// xorshift suitable only where Node would use its CSPRNG — production hosts must override with a real
/// CSPRNG before shipping sign-in paths.
pub fn random_bytes_pseudo(size: usize) -> Vec<u8> {
    use std::time::{SystemTime, UNIX_EPOCH};
    let seed = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_nanos() as u64 ^ 0x9e3779b97f4a7c15;
    let mut state = seed.max(1);
    (0..size)
        .map(|_| {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            (state & 0xff) as u8
        })
        .collect()
}

/// The setup payload `__mainSetup` consumes, assembled from the manifest and host versions.
pub fn main_setup_info(
    manifest: &folia_mods::Manifest,
    host_folium_version: &str,
    host_folia_version: &str,
    legacy_store_keys: &[String],
    is_source: bool,
) -> Value {
    let source_ids: Vec<String> = manifest.sources.as_ref().map(|sources| sources.iter().map(|source| source.id.clone()).collect()).unwrap_or_default();
    let manifest_json = json!({
        "folium": manifest.folium,
        "id": manifest.id,
        "name": manifest.name,
        "version": manifest.version,
        "author": manifest.author,
        "description": manifest.description,
        "client": manifest.client,
        "main": manifest.main,
        "permissions": manifest.permissions,
        "secrets": manifest.secrets,
        "experimental": manifest.experimental,
        "sources": manifest.sources.as_ref().map(|sources| sources.iter().map(|source| {
            let name = match &source.name {
                Some(folia_mods::LocalizedText::Text(text)) => json!(text),
                Some(folia_mods::LocalizedText::Locales(locales)) => json!(locales),
                None => Value::Null,
            };
            json!({
                "id": source.id,
                "name": name,
                "requires": source.requires,
            })
        }).collect::<Vec<_>>()),
    });
    json!({
        "id": manifest.id,
        "manifest": manifest_json,
        "permissions": manifest.permissions,
        "isSource": is_source,
        "legacyStoreKeys": legacy_store_keys,
        "sourceIds": source_ids,
        "hostInfo": {
            "folium": { "major": host_folium_version.split('.').next().and_then(|part| part.parse::<u64>().ok()).unwrap_or(2), "minor": host_folium_version.split('.').nth(1).and_then(|part| part.parse::<u64>().ok()).unwrap_or(0) },
            "folia": host_folia_version,
        },
    })
}

/// A host-side rpc routing table: mod id -> a callable the host's client-facing `rpc` service uses to
/// deliver `folium.rpc.call` into the mod's main entry. The runtime registers its worker here when a main
/// entry activates; upstream routes through IPC, the shape is the same.
#[derive(Default)]
pub struct MainRpcRouter {
    routes: std::sync::Mutex<BTreeMap<String, std::sync::Arc<dyn Fn(String, Vec<Value>) -> Result<Value, String> + Send + Sync>>>,
}

impl MainRpcRouter {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn register(&self, mod_id: &str, handler: std::sync::Arc<dyn Fn(String, Vec<Value>) -> Result<Value, String> + Send + Sync>) {
        self.routes.lock().unwrap().insert(mod_id.to_owned(), handler);
    }

    pub fn unregister(&self, mod_id: &str) {
        self.routes.lock().unwrap().remove(mod_id);
    }

    pub fn call(&self, mod_id: &str, name: &str, args: Vec<Value>) -> Result<Value, String> {
        let handler = self.routes.lock().unwrap().get(mod_id).cloned();
        match handler {
            Some(handler) => handler(name.to_owned(), args),
            None => Err("rpc-not-found".to_owned()),
        }
    }
}
