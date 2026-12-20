//! Web-platform surface fixtures: youtubei.js's node platform shim captures `fetch`/`Request`/
//! `Response`/`Headers`/`FormData`/`File`/`ReadableStream`/`CustomEvent` from globals at vendor
//! evaluation time, and its session construction depends on their exact upstream (Node 22/undici)
//! semantics. The expected values below were produced by running the identical operations in real
//! Node — they are upstream truth, not our implementation's behavior restated.
#![allow(clippy::unwrap_used)]

use std::sync::{Arc, Mutex};

use folia_mods::validate_manifest;
use folia_mods_runtime::main_entry_host::{MainEntryHost, err_envelope, ok_envelope};
use folia_mods_runtime::{ModRuntime, NullHost, RuntimeConfig, RuntimeRegistries};
use serde_json::{Value, json};

struct RecordingHost {
    logs: Mutex<Vec<String>>,
}

impl MainEntryHost for RecordingHost {
    fn invoke(&self, _mod_id: &str, service: &str, action: &str, payload: &Value) -> String {
        match (service, action) {
            ("log", level) => {
                let message = payload.get("message").and_then(Value::as_str).unwrap_or_default().to_owned();
                self.logs.lock().unwrap().push(format!("{level}:{message}"));
                ok_envelope(Value::Null)
            }
            // crypto.sha256/randomBytes are the only host effects the surface under test reaches for.
            ("crypto", "sha256") => {
                let hex = payload.get("hex").and_then(Value::as_str).unwrap_or_default();
                let bytes = (0..hex.len() / 2).map(|i| u8::from_str_radix(&hex[i * 2..i * 2 + 2], 16).unwrap()).collect::<Vec<_>>();
                ok_envelope(json!(folia_mods_runtime::main_entry_host::sha256_hex(&bytes)))
            }
            ("crypto", "randomBytes") => ok_envelope(json!("AAECAwQFBgcICQoLDA0ODw==")),
            _ => err_envelope(format!("{service}.{action} unavailable")),
        }
    }
}

fn boot_surface_mod() -> (Arc<RecordingHost>, ModRuntime) {
    let unique = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos();
    let root = std::env::temp_dir().join(format!("folia-websurface-{unique}"));
    std::fs::create_dir_all(&root).unwrap();
    std::fs::write(
        root.join("mod.json"),
        "{\"folium\":2,\"id\":\"websurface\",\"name\":\"WebSurface\",\"version\":\"1.0.0\",\"client\":\"client.mjs\",\"main\":\"index.cjs\"}",
    )
    .unwrap();
    std::fs::write(root.join("client.mjs"), "export default function activate() {}\n").unwrap();
    // Each probe pushes `key=value`; activation reports them through the log bridge wholesale.
    std::fs::write(
        root.join("index.cjs"),
        r#"module.exports = function activate(api) {
    const crypto = require('crypto');
    (async () => {
        const out = [];
        const push = (key, value) => out.push(key + '=' + value);
        push('sha1abc', crypto.createHash('sha1').update('abc').digest('hex'));
        push('uuid', /^[0-9a-f]{8}-[0-9a-f]{4}-4[0-9a-f]{3}-[89ab][0-9a-f]{3}-[0-9a-f]{12}$/.test(crypto.randomUUID()));
        const h = new Headers([['X-A', '1'], ['x-a', '2']]);
        push('hgeta', h.get('x-a'));
        const hs = new Headers(); hs.append('zeta', '1'); hs.append('alpha', '2'); hs.append('Alpha', '3');
        push('hsorted', [...hs].map((pair) => pair[0] + ':' + pair[1]).join('|'));
        try { new Request('http://x/', { method: 'GET', body: 'y' }); push('getbody', 'no-throw'); } catch (e) { push('getbody', e.constructor.name); }
        const r = new Request('http://x/', { method: 'post', body: 'hello' });
        push('rmethod', r.method);
        push('rct', r.headers.get('content-type'));
        const r2 = new Request('http://x/', { method: 'post', body: new URLSearchParams({ a: '1' }) });
        push('uspct', r2.headers.get('content-type'));
        push('rerr', Response.error().status + '/' + Response.error().type);
        push('rjsonct', Response.json({ a: 1 }).headers.get('content-type'));
        push('rtext', await r.clone().text());
        push('bodyused', r.bodyUsed);
        await r.text();
        push('bodyused2', r.bodyUsed);
        try { await r.text(); push('secondread', 'no-throw'); } catch (e) { push('secondread', e.constructor.name); }
        const fd = new FormData(); fd.append('a', 'b');
        const rq = new Request('http://x/', { method: 'POST', body: fd });
        push('fdct', /^multipart\/form-data; boundary=/.test(rq.headers.get('content-type')));
        push('fetchtype', typeof fetch);
        const probe = new Response('x');
        push('bodytype', probe.body !== null && typeof probe.body.getReader === 'function');
        push('nullbody', new Response(null).body);
        const cyc = { a: 1 }; cyc.self = cyc;
        const cc = structuredClone(cyc);
        push('sccycle', cc.self === cc && cc.a === 1);
        const scn = structuredClone({ list: [1, { x: 'y' }, null], u: undefined, n: NaN, d: new Date(0) });
        push('scnested', JSON.stringify(scn.list) + '/' + ('u' in scn) + '/' + scn.u + '/' + Number.isNaN(scn.n) + '/' + (scn.d instanceof Date) + '/' + scn.d.getTime());
        const scm = structuredClone(new Map([[{ k: 1 }, new Set([1, 2])]]));
        push('scmapset', scm instanceof Map && [...scm.values()][0] instanceof Set);
        try { structuredClone(() => {}); push('scfn', 'no-throw'); } catch (e) { push('scfn', e.name); }
        try { structuredClone(Symbol('x')); push('scsym', 'no-throw'); } catch (e) { push('scsym', e.name); }
        const scarr = structuredClone([1, , 3]);
        push('scarr', scarr.length + '/' + (1 in scarr) + '/' + scarr[0] + '/' + scarr[2]);
        const scre = structuredClone(new RegExp('ab', 'gi'));
        push('scre', scre.source + '/' + scre.flags + '/' + (scre instanceof RegExp));
        api.log.info('SURFACE:' + out.join(';'));
    })().catch((error) => api.log.error('SURFACE-FAIL:' + (error && error.message || error)));
};
"#,
    )
    .unwrap();
    let text = std::fs::read_to_string(root.join("mod.json")).unwrap();
    let validation = validate_manifest(&text);
    assert!(validation.errors.is_empty(), "{:?}", validation.errors);
    let host = Arc::new(RecordingHost { logs: Mutex::new(Vec::new()) });
    let mut config = RuntimeConfig::new(Arc::new(NullHost), RuntimeRegistries::default());
    config.main_host = host.clone();
    let (runtime, _report) = ModRuntime::start(validation.manifest.unwrap(), root, config).unwrap();
    (host, runtime)
}

#[test]
fn web_platform_surface_matches_upstream_node_semantics() {
    let (host, runtime) = boot_surface_mod();
    // The probe is async; the runtime's microtask drain carries it without further input.
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
    let line = loop {
        let logs = host.logs.lock().unwrap().clone();
        if let Some(failure) = logs.iter().find(|line| line.contains("SURFACE-FAIL")) {
            panic!("surface probe failed inside runtime: {failure}");
        }
        if let Some(surface) = logs.iter().find(|line| line.contains("SURFACE:")) {
            break surface.clone();
        }
        assert!(std::time::Instant::now() < deadline, "no surface line; logs: {logs:?}");
        std::thread::sleep(std::time::Duration::from_millis(50));
    };
    drop(runtime);
    // Node 22 truth, produced by running the identical operations upstream. Spaces live only
    // inside values (`1, 2`), so the join is exact.
    let expected = [
        "sha1abc=a9993e364706816aba3e25717850c26c9cd0d89d",
        "uuid=true",
        "hgeta=1, 2",
        "hsorted=alpha:2, 3|zeta:1",
        "getbody=TypeError",
        "rmethod=POST",
        "rct=text/plain;charset=UTF-8",
        "uspct=application/x-www-form-urlencoded;charset=UTF-8",
        "rerr=0/error",
        "rjsonct=application/json",
        "rtext=hello",
        "bodyused=false",
        "bodyused2=true",
        "secondread=TypeError",
        "fdct=true",
        "fetchtype=function",
        "bodytype=true",
        "nullbody=null",
        "sccycle=true",
        "scnested=[1,{\"x\":\"y\"},null]/true/undefined/true/true/0",
        "scmapset=true",
        "scfn=DataCloneError",
        "scsym=DataCloneError",
        "scarr=3/false/1/3",
        "scre=ab/gi/true",
    ]
    .join(";");
    let actual = line.split("SURFACE:").nth(1).unwrap().to_owned();
    assert_eq!(actual, expected, "\nactual:   {actual}\nexpected: {expected}");
}
