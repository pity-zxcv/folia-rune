//! node:stream/web, node:fs/promises, node:module and node:os surface fixtures. youtubei.js's
//! SabrStream and cache layer depend on the exact upstream (Node/undici-webstreams) semantics of
//! these surfaces; the expected values below were produced by running the identical operations in
//! real Node v24 — they are upstream truth, not our implementation's behavior restated.
#![allow(clippy::unwrap_used)]

use std::sync::{Arc, Mutex};

use folia_mods::validate_manifest;
use folia_mods_runtime::main_entry_host::{MainEntryHost, err_envelope, ok_envelope};
use folia_mods_runtime::{ModRuntime, NullHost, RuntimeConfig, RuntimeRegistries};
use serde_json::Value;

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
            _ => err_envelope(format!("{service}.{action} unavailable")),
        }
    }
}

fn boot_surface_mod() -> (Arc<RecordingHost>, ModRuntime) {
    let unique = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos();
    let root = std::env::temp_dir().join(format!("folia-streamsurface-{unique}"));
    std::fs::create_dir_all(&root).unwrap();
    std::fs::write(
        root.join("mod.json"),
        "{\"folium\":2,\"id\":\"streamsurface\",\"name\":\"StreamSurface\",\"version\":\"1.0.0\",\"client\":\"client.mjs\",\"main\":\"index.cjs\"}",
    )
    .unwrap();
    std::fs::write(root.join("client.mjs"), "export default function activate() {}\n").unwrap();
    std::fs::write(
        root.join("index.cjs"),
        r#"module.exports = function activate(api) {
    api.log.info('ACTIVATE-ENTERED');
    (async () => {
        const { ReadableStream } = require('node:stream/web');
        const fsp = require('node:fs/promises');
        const fs = require('node:fs');
        const { createRequire } = require('node:module');
        const os = require('node:os');
        const out = [];
        const push = (key, value) => out.push(key + '=' + value);

        // Queued chunks survive close() and are delivered before done.
        const s = new ReadableStream({ start(c) { c.enqueue('a'); c.enqueue('b'); c.close(); } });
        const seq = [];
        let v;
        const reader = s.getReader();
        while (!(v = await reader.read()).done) seq.push(v.value);
        push('queuedBeforeClose', seq.join(','));

        // enqueue after close throws a TypeError naming the closed controller.
        new ReadableStream({ start(c) {
            c.close();
            try { c.enqueue('x'); push('enqueueAfterClose', 'no-throw'); } catch (e) { push('enqueueAfterClose', e.constructor.name); }
        }});

        // enqueue after error throws; the read rejects with the error's own identity.
        const s3 = new ReadableStream({ start(c) {
            c.error(new Error('boom'));
            try { c.enqueue('x'); push('enqueueAfterError', 'no-throw'); } catch (e) { push('enqueueAfterError', e.constructor.name); }
        }});
        try { await s3.getReader().read(); push('readAfterError', 'no-throw'); } catch (e) { push('readAfterError', e.message); }

        // desiredSize starts at the high water mark (1) and counts down per queued chunk, negative too.
        let captured;
        new ReadableStream({ start(c) { captured = c; } });
        push('ds0', captured.desiredSize);
        captured.enqueue('a');
        push('ds1', captured.desiredSize);
        captured.enqueue('b');
        push('ds2', captured.desiredSize);

        // A pull-driven source is pulled exactly as the reader drains.
        let pulls = 0;
        const s5 = new ReadableStream({ pull(c) { pulls++; c.enqueue(pulls); if (pulls >= 3) c.close(); } });
        const rd = s5.getReader();
        const got = [];
        let x;
        while (!(x = await rd.read()).done) got.push(x.value);
        push('pullDriven', got.join(',') + '/pulls=' + pulls);

        // Byte-counting queuing strategy — youtubei.js's download stream passes exactly this.
        let bc;
        new ReadableStream({ start(c) { bc = c; } }, { highWaterMark: 4, size(chunk) { return chunk.byteLength; } });
        push('bds0', bc.desiredSize);
        bc.enqueue(new Uint8Array(3));
        push('bds3', bc.desiredSize);
        bc.enqueue(new Uint8Array(2));
        push('bds5', bc.desiredSize);
        let c2x;
        new ReadableStream({ start(c) { c2x = c; } }, { highWaterMark: 3 });
        push('hwm3', c2x.desiredSize);

        // Eager pulls fire with no reader attached: one for the default hwm-1 strategy,
        // and enough to fill the hwm for a byte-counting strategy.
        let eagerPulls = 0;
        new ReadableStream({ pull(c) { eagerPulls++; c.enqueue('x'); } });
        await new Promise(r => setTimeout(r, 30));
        push('defaultEagerPulls', eagerPulls);
        let eagerBytePulls = 0;
        new ReadableStream({ pull(c) { eagerBytePulls++; c.enqueue(new Uint8Array(2)); } }, { highWaterMark: 4, size(chunk) { return chunk.byteLength; } });
        await new Promise(r => setTimeout(r, 30));
        push('eagerPullsNoReader', eagerBytePulls);

        // A pull that enqueues nothing does not loop.
        let emptyPulls = 0;
        new ReadableStream({ pull(c) { emptyPulls++; } });
        await new Promise(r => setTimeout(r, 30));
        push('emptyPulls', emptyPulls);

        // A read draining the queue re-fires the pull.
        let rePulls = 0;
        const sR = new ReadableStream({ pull(c) { rePulls++; c.enqueue('r'); } });
        await new Promise(r => setTimeout(r, 30));
        const beforeRead = rePulls;
        await sR.getReader().read();
        await new Promise(r => setTimeout(r, 30));
        push('pullsAfterOneRead', beforeRead + '->' + rePulls);

        // close() twice throws.
        new ReadableStream({ start(c) {
            c.close();
            try { c.close(); push('closeTwice', 'no-throw'); } catch (e) { push('closeTwice', e.constructor.name); }
        }});

        // ReadableStream.from — youtubei.js's direct-URL path wraps its range generator in this.
        push('fromType', typeof ReadableStream.from);
        async function* pieces() {
            yield new Uint8Array([1]);
            yield new Uint8Array([2, 3]);
            yield new Uint8Array([4, 5, 6]);
        }
        const fs1 = ReadableStream.from(pieces());
        push('fromInstanceof', fs1 instanceof ReadableStream);
        const fchunks = [];
        for await (const chunk of fs1) fchunks.push([...chunk].join(''));
        push('fromAsyncGen', fchunks.join(','));
        const fs2 = ReadableStream.from(['a', 'b']);
        const fgot2 = [];
        for await (const chunk of fs2) fgot2.push(chunk);
        push('fromSync', fgot2.join(','));
        let advanced = 0;
        async function* counted() { advanced++; yield 'x'; advanced++; yield 'y'; }
        const fs3 = ReadableStream.from(counted());
        await new Promise(r => setTimeout(r, 30));
        push('fromLazyBeforeRead', advanced);
        const fr3 = fs3.getReader();
        await fr3.read();
        push('fromAfterOneRead', advanced);
        async function* failing() { yield 'ok'; throw new Error('iterboom'); }
        const fr4 = ReadableStream.from(failing()).getReader();
        await fr4.read();
        try { await fr4.read(); push('fromError', 'no-throw'); } catch (e) { push('fromError', e.message); }
        try { ReadableStream.from(42); push('fromNonIter', 'no-throw'); } catch (e) { push('fromNonIter', e.constructor.name); }

        // Cancellation semantics — the mod's seek/track-switch abort path depends on these.
        let ret1 = false;
        async function* tracked() {
            try { yield 'a'; yield 'b'; yield 'c'; } finally { ret1 = true; }
        }
        const cs1 = ReadableStream.from(tracked());
        const cr1 = cs1.getReader();
        await cr1.read();
        await cr1.cancel('done early');
        await new Promise(r => setTimeout(r, 30));
        push('cancelCallsIteratorReturn', ret1);
        let ret2 = false;
        async function* tracked2() {
            try { yield 1; yield 2; yield 3; } finally { ret2 = true; }
        }
        for await (const chunk of ReadableStream.from(tracked2())) {
            if (chunk === 2) break;
        }
        await new Promise(r => setTimeout(r, 30));
        push('forAwaitBreakCleanup', ret2);
        const cs2 = ReadableStream.from((async function*(){ yield 'x'; })());
        const cr2 = cs2.getReader();
        await cr2.read();
        push('cancelResolves', String(await cr2.cancel()));
        push('readAfterCancel', await cr2.read().then(v => 'resolved:' + v.done, e => 'rejected:' + e.constructor.name));
        let resolveNext;
        let parked = false;
        async function* hanging() {
            yield 'first';
            parked = true;
            await new Promise(res => { resolveNext = res; });
            yield 'second';
        }
        const cr3 = ReadableStream.from(hanging()).getReader();
        await cr3.read();
        const pendingRead = cr3.read();
        while (!parked || typeof resolveNext !== 'function') await new Promise(r => setTimeout(r, 5));
        let cancelled = false;
        const cancelP = cr3.cancel().then(() => { cancelled = true; });
        await new Promise(r => setTimeout(r, 30));
        push('cancelWhileNextPending', cancelled ? 'settled' : 'pending');
        resolveNext();
        await cancelP;
        push('cancelAfterNextResolves', cancelled ? 'settled' : 'pending');
        push('pendingReadSettles', JSON.stringify(await pendingRead));

        // cancel reaches the source with the reason; a pending read settles done.
        let cancelReason = 'none';
        const s7 = new ReadableStream({ cancel(reason) { cancelReason = reason; } });
        const r7 = s7.getReader();
        const pending = r7.read();
        await r7.cancel('why');
        push('cancelReason', cancelReason);
        push('cancelPendingRead', JSON.stringify(await pending));

        // reader.closed resolves on close, rejects on error.
        const s8 = new ReadableStream({ start(c) { c.close(); } });
        const r8 = s8.getReader();
        await r8.closed.then(() => push('closedResolves', 'yes'), () => push('closedResolves', 'rejected'));
        const s9 = new ReadableStream({ start(c) { c.error(new Error('e9')); } });
        const r9 = s9.getReader();
        await r9.closed.then(() => push('closedOnError', 'resolved'), (e) => push('closedOnError', 'rejected:' + e.message));

        // Async iteration yields the chunks in order.
        const s10 = new ReadableStream({ start(c) { c.enqueue(1); c.enqueue(2); c.close(); } });
        const iter = [];
        for await (const chunk of s10) iter.push(chunk);
        push('asyncIter', iter.join(','));

        // releaseLock detaches the reader; reads reject, and the lock flag flips.
        const s11 = new ReadableStream({ start(c) { c.enqueue('z'); } });
        const r11 = s11.getReader();
        push('locked1', s11.locked);
        r11.releaseLock();
        push('locked0', s11.locked);
        try {
            await r11.read();
            push('readAfterRelease', 'no-throw');
        } catch (e) { push('readAfterRelease', e.constructor.name); }

        // fs/promises ENOENT shape: coded Error rejection, exactly how an empty cache dir misses.
        try { await fsp.readFile('/definitely/not/here.txt'); push('readFileErr', 'no-throw'); } catch (e) { push('readFileErr', e.code + '|' + (e instanceof Error)); }
        try { await fsp.stat('/definitely/not/here.txt'); push('statErr', 'no-throw'); } catch (e) { push('statErr', e.code); }
        push('existsSyncFalse', fs.existsSync('/definitely/not/here.txt'));

        // module/os shapes.
        try { createRequire(); push('createRequireNoArgs', 'no-throw'); } catch (e) { push('createRequireNoArgs', e.constructor.name); }
        const require2 = createRequire('/x/probe.cjs');
        push('requireType', typeof require2);
        push('requireResolveType', typeof require2.resolve);
        try { require2('definitely-not-a-module'); push('requireMissing', 'no-throw'); } catch (e) { push('requireMissing', e.code); }
        push('requireBuiltin', typeof require2('node:crypto').createHash);
        push('osEOL', JSON.stringify(os.EOL));
        push('osPlatform', os.platform());
        push('osArch', os.arch());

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
fn stream_fs_module_os_surfaces_match_upstream_node_semantics() {
    let (host, runtime) = boot_surface_mod();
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
    // Node v24 truth, produced by running the identical operations upstream (probe recorded in
    // YTM-SANDBOX-AUDIT.md). Spaces live only inside values, so the join is exact.
    let expected = [
        "queuedBeforeClose=a,b",
        "enqueueAfterClose=TypeError",
        "enqueueAfterError=TypeError",
        "readAfterError=boom",
        "ds0=1",
        "ds1=0",
        "ds2=-1",
        "pullDriven=1,2,3/pulls=3",
        "bds0=4",
        "bds3=1",
        "bds5=-1",
        "hwm3=3",
        "defaultEagerPulls=1",
        "eagerPullsNoReader=2",
        "emptyPulls=1",
        "pullsAfterOneRead=1->2",
        "closeTwice=TypeError",
        "fromType=function",
        "fromInstanceof=true",
        "fromAsyncGen=1,23,456",
        "fromSync=a,b",
        "fromLazyBeforeRead=0",
        "fromAfterOneRead=1",
        "fromError=iterboom",
        "fromNonIter=TypeError",
        "cancelCallsIteratorReturn=true",
        "forAwaitBreakCleanup=true",
        "cancelResolves=undefined",
        "readAfterCancel=resolved:true",
        "cancelWhileNextPending=pending",
        "cancelAfterNextResolves=settled",
        "pendingReadSettles={\"done\":true}",
        "cancelReason=why",
        "cancelPendingRead={\"done\":true}",
        "closedResolves=yes",
        "closedOnError=rejected:e9",
        "asyncIter=1,2",
        "locked1=true",
        "locked0=false",
        "readAfterRelease=TypeError",
        "readFileErr=ENOENT|true",
        "statErr=ENOENT",
        "existsSyncFalse=false",
        "createRequireNoArgs=TypeError",
        "requireType=function",
        "requireResolveType=function",
        "requireMissing=MODULE_NOT_FOUND",
        "requireBuiltin=function",
        "osEOL=\"\\r\\n\"",
        "osPlatform=win32",
        "osArch=x64",
    ]
    .join(";");
    let actual = line.split("SURFACE:").nth(1).unwrap().to_owned();
    assert_eq!(actual, expected, "\nactual:   {actual}\nexpected: {expected}");
}
