#![allow(clippy::unwrap_used)]
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{SystemTime, UNIX_EPOCH};

use folia_mods::validate_manifest;
use folia_mods_runtime::{HostCall, HostError, ModRuntime, NullHost, ProductionHost, RuntimeConfig, RuntimeHost, RuntimeRegistries, SourceRuntimeState};
use serde_json::Value;

#[derive(Default)]
struct RecordingHost {
    calls: Mutex<Vec<(String, String)>>,
}

impl RuntimeHost for RecordingHost {
    fn invoke(&self, call: HostCall) -> Result<Value, HostError> {
        self.calls.lock().unwrap().push((call.service.clone(), call.action.clone()));
        if call.service == "playback" && call.action == "getState" {
            return Ok(serde_json::json!({"playing":false,"queue":[],"volume":1,"rate":1,"mode":"off"}));
        }
        Ok(Value::Null)
    }
}

fn write_mod(name: &str, manifest: &str, client: &str) -> PathBuf {
    let unique = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos();
    let root = std::env::temp_dir().join(format!("folia-mods-runtime-test-{}-{unique}", std::process::id())).join(name);
    std::fs::create_dir_all(&root).unwrap();
    std::fs::write(root.join("mod.json"), manifest).unwrap();
    std::fs::write(root.join("client.mjs"), client).unwrap();
    root
}

fn manifest(root: &Path) -> folia_mods::Manifest {
    let text = std::fs::read_to_string(root.join("mod.json")).unwrap();
    let validation = validate_manifest(&text);
    assert!(validation.errors.is_empty(), "{:?}", validation.errors);
    validation.manifest.unwrap()
}

#[test]
fn permissionless_playback_write_is_refused_before_the_host() {
    let root = write_mod(
        "permissionless",
        r#"{"folium":1,"id":"permissionless","name":"Permissionless","version":"1.0.0","client":"client.mjs"}"#,
        "export default function activate(folium) { folium.playback.pause(); }\n",
    );
    let host = Arc::new(RecordingHost::default());
    let registries = RuntimeRegistries::default();
    let result = ModRuntime::start(manifest(&root), root.clone(), RuntimeConfig::new(host.clone(), registries));
    let error = result.err().map(|error| error.to_string()).unwrap_or_default();
    assert!(error.contains("permission-denied:playback.control"), "{error}");
    assert!(host.calls.lock().unwrap().is_empty());
    let _ = std::fs::remove_dir_all(root.parent().unwrap());
}

#[test]
fn declared_playback_control_reaches_only_the_whitelisted_host_call() {
    let root = write_mod(
        "playback-probe",
        r#"{"folium":1,"id":"playback-probe","name":"Playback probe","version":"1.0.0","client":"client.mjs","permissions":["playback.control"]}"#,
        "export default function activate(folium) { folium.playback.pause(); folium.playback.getState(); }\n",
    );
    let host = Arc::new(RecordingHost::default());
    let registries = RuntimeRegistries::default();
    let (runtime, _) = ModRuntime::start(manifest(&root), root.clone(), RuntimeConfig::new(host.clone(), registries)).unwrap();
    runtime.stop().unwrap();
    let calls = host.calls.lock().unwrap();
    assert_eq!(calls.len(), 2, "{calls:?}");
    assert_eq!(calls[0], ("playback".to_owned(), "pause".to_owned()));
    assert_eq!(calls[1], ("playback".to_owned(), "getState".to_owned()));
    drop(calls);
    let _ = std::fs::remove_dir_all(root.parent().unwrap());
}

#[derive(Default)]
struct RecordingPayloadHost {
    calls: Mutex<Vec<(String, String, Value)>>,
}

impl RuntimeHost for RecordingPayloadHost {
    fn invoke(&self, call: HostCall) -> Result<Value, HostError> {
        // `_validateOnly` is the Rust activation bridge's internal pre-validation round trip. It mirrors
        // validation that upstream performs inside the client service, so these tests record only logical writes.
        if call.payload.get("_validateOnly").and_then(Value::as_bool) == Some(true) {
            return Ok(serde_json::json!({"ok":true}));
        }
        if call.service == "net" && call.action == "fetch" {
            self.calls.lock().unwrap().push((call.service.clone(), call.action.clone(), call.payload.clone()));
            return Ok(serde_json::json!({
                "status": 200,
                "statusText": "OK",
                "headers": {"content-type": "application/json"},
                "bodyBase64": "eyJhIjoxfQ=="
            }));
        }
        self.calls.lock().unwrap().push((call.service.clone(), call.action.clone(), call.payload.clone()));
        Ok(Value::Null)
    }
}

#[test]
fn playback_service_adapts_song_dtos_and_clamps_like_upstream() {
    let root = write_mod(
        "playback-shape",
        r#"{"folium":1,"id":"playback-shape","name":"Playback shape","version":"1.0.0","client":"client.mjs","permissions":["playback.control","playback.queue"]}"#,
        r#"export default async function activate(folium) {
  const song = { title: 'Song', ref: 'ref-1' };
  await folium.playback.playSong(song);
  folium.playback.enqueue(song);
  folium.playback.seek(-4);
  folium.playback.setVolume(2);
  folium.playback.setMuted(true);
  folium.playback.setLoopMode('one');
  await folium.playback.replaceQueue([{ title: 'Queued', ref: 'song-1' }], { expectedVersion: 'v1' });
}
"#,
    );
    let host = Arc::new(RecordingPayloadHost::default());
    let registries = RuntimeRegistries::default();
    let (runtime, _) = ModRuntime::start(manifest(&root), root.clone(), RuntimeConfig::new(host.clone(), registries)).unwrap();
    runtime.stop().unwrap();
    let calls = host.calls.lock().unwrap();
    assert_eq!(calls.len(), 7, "{calls:?}");
    assert_eq!(calls[0].0, "playback");
    assert_eq!(calls[0].1, "playSongRef");
    assert_eq!(calls[0].2.get("ref").and_then(Value::as_str), Some("ref-1"));
    assert_eq!(calls[1].1, "enqueueSongRef");
    assert_eq!(calls[1].2.get("ref").and_then(Value::as_str), Some("ref-1"));
    assert_eq!(calls[2].2.get("seconds").and_then(Value::as_f64), Some(0.0));
    assert_eq!(calls[3].2.get("volume").and_then(Value::as_f64), Some(1.0));
    assert_eq!(calls[4].2.get("muted").and_then(Value::as_bool), Some(true));
    assert_eq!(calls[5].2.get("mode").and_then(Value::as_str), Some("one"));
    assert_eq!(calls[6].1, "replaceQueue");
    assert_eq!(calls[6].2.get("refs").and_then(Value::as_array).map(|items| items.iter().filter_map(Value::as_str).collect::<Vec<_>>()), Some(vec!["song-1"]));
    assert_eq!(calls[6].2.get("expectedVersion").and_then(Value::as_str), Some("v1"));
    drop(calls);
    let _ = std::fs::remove_dir_all(root.parent().unwrap());
}

#[test]
fn ui_service_prefixes_panel_tabs_validates_navigation_and_home_tabs() {
    let root = write_mod(
        "ui-shape",
        r#"{"folium":1,"id":"ui-shape","name":"Ui shape","version":"1.0.0","client":"client.mjs"}"#,
        r#"export default function activate(folium) {
  folium.registries.homeTabs.register({ id: 'mine', label: { en: 'Mine' }, mount() {} });
  folium.ui.openPlayerPanel('details');
  let badView = '';
  try { folium.ui.navigate('lattice'); } catch (error) { badView = error.message; }
  let missingTab = '';
  try { folium.ui.openHomeTab('missing'); } catch (error) { missingTab = error.message; }
  if (badView !== 'ui.navigate: unknown view "lattice"') throw new Error(`bad view error: ${badView}`);
  if (missingTab !== 'home-tab-not-registered:missing') throw new Error(`bad tab error: ${missingTab}`);
  folium.ui.openHomeTab('mine');
}
"#,
    );
    let host = Arc::new(RecordingPayloadHost::default());
    let registries = RuntimeRegistries::default();
    let (runtime, _) = ModRuntime::start(manifest(&root), root.clone(), RuntimeConfig::new(host.clone(), registries)).unwrap();
    runtime.stop().unwrap();
    let calls = host.calls.lock().unwrap();
    let panel = calls.iter().find(|(_, action, _)| action == "openPlayerPanel").unwrap();
    assert_eq!(panel.2.get("tab").and_then(Value::as_str), Some("folium:ui-shape:details"), "{calls:?}");
    let home = calls.iter().find(|(_, action, _)| action == "openHomeTab").unwrap();
    assert_eq!(home.2.get("tabId").and_then(Value::as_str), Some("mine"), "{calls:?}");
    assert!(!calls.iter().any(|(_, action, _)| action == "navigate"), "{calls:?}");
    drop(calls);
    let _ = std::fs::remove_dir_all(root.parent().unwrap());
}

#[test]
fn equalizer_service_uses_the_upstream_payload_shape_and_permission() {
    let root = write_mod(
        "equalizer-shape",
        r#"{"folium":1,"id":"equalizer-shape","name":"Equalizer shape","version":"1.0.0","client":"client.mjs","permissions":["equalizer.control"]}"#,
        "export default function activate(folium) { folium.equalizer.setMode({kind:'preset',id:'bass'}); folium.equalizer.applyCurve([1,2]); folium.equalizer.releaseCurve(); }
",
    );
    let host = Arc::new(RecordingPayloadHost::default());
    let registries = RuntimeRegistries::default();
    let (runtime, _) = ModRuntime::start(manifest(&root), root.clone(), RuntimeConfig::new(host.clone(), registries)).unwrap();
    runtime.stop().unwrap();
    let calls = host.calls.lock().unwrap();
    assert_eq!(calls.len(), 3, "{calls:?}");
    assert_eq!(calls[0].1, "setMode");
    assert_eq!(calls[0].2.pointer("/mode/id").and_then(Value::as_str), Some("bass"));
    assert_eq!(calls[1].2.get("gains").and_then(Value::as_array).unwrap().len(), 2);
    assert!(calls[1].2.get("bands").is_none());
    assert!(calls[1].2.get("key").is_none());
    assert_eq!(calls[2].1, "releaseCurve");
    drop(calls);
    let _ = std::fs::remove_dir_all(root.parent().unwrap());

    let denied = write_mod(
        "equalizer-denied",
        r#"{"folium":1,"id":"equalizer-denied","name":"Equalizer denied","version":"1.0.0","client":"client.mjs"}"#,
        "export default function activate(folium) { folium.equalizer.applyCurve([1]); }
",
    );
    let host = Arc::new(RecordingPayloadHost::default());
    let result = ModRuntime::start(manifest(&denied), denied.clone(), RuntimeConfig::new(host, RuntimeRegistries::default()));
    let error = result.err().map(|error| error.to_string()).unwrap_or_default();
    assert!(error.contains("permission-denied:equalizer.control"), "{error}");
    let _ = std::fs::remove_dir_all(denied.parent().unwrap());
}

#[test]
fn theme_service_uses_the_upstream_sync_surface_and_permission() {
    let root = write_mod(
        "theme-shape",
        r#"{"folium":1,"id":"theme-shape","name":"Theme shape","version":"1.0.0","client":"client.mjs","permissions":["theme.write"]}"#,
        r#"export default function activate(folium) {
    if (folium.theme.resolveFontWeight({ fontWeight: 714 }, 400) !== 710) throw new Error('bad weight');
    if (!folium.theme.resolveFontStack({ fontStyle: 'sans', fontFamily: 'A B' }).startsWith('"A B", "Inter"')) throw new Error('bad stack');
    folium.theme.getCurrent();
    folium.theme.getOverride();
    folium.theme.fromColors(['#abc']);
    folium.theme.apply({ light: { backgroundColor: '#abc' }, dark: { backgroundColor: '#001122' } });
    folium.theme.release();
}
"#,
    );
    let host = Arc::new(RecordingPayloadHost::default());
    let (runtime, _) = ModRuntime::start(manifest(&root), root.clone(), RuntimeConfig::new(host.clone(), RuntimeRegistries::default())).unwrap();
    runtime.stop().unwrap();
    let calls = host.calls.lock().unwrap();
    assert_eq!(calls.len(), 5, "{calls:?}");
    assert_eq!(calls[0].1, "getCurrent");
    assert_eq!(calls[1].1, "getOverride");
    assert_eq!(calls[2].1, "fromColors");
    assert_eq!(calls[2].2.get("colors").and_then(Value::as_array).unwrap()[0].as_str(), Some("#abc"));
    assert_eq!(calls[3].1, "apply");
    assert_eq!(calls[3].2.pointer("/theme/light/backgroundColor").and_then(Value::as_str), Some("#abc"));
    assert_eq!(calls[4].1, "release");
    assert_eq!(calls[4].2, serde_json::json!({}));
    drop(calls);
    let _ = std::fs::remove_dir_all(root.parent().unwrap());

    let denied = write_mod(
        "theme-denied",
        r#"{"folium":1,"id":"theme-denied","name":"Theme denied","version":"1.0.0","client":"client.mjs"}"#,
        "export default function activate(folium) { folium.theme.apply({ light: {}, dark: {} }); }
",
    );
    let host = Arc::new(RecordingPayloadHost::default());
    let result = ModRuntime::start(manifest(&denied), denied.clone(), RuntimeConfig::new(host.clone(), RuntimeRegistries::default()));
    let error = result.err().map(|error| error.to_string()).unwrap_or_default();
    assert!(error.contains("permission-denied:theme.write"), "{error}");
    assert!(host.calls.lock().unwrap().is_empty());
    let _ = std::fs::remove_dir_all(denied.parent().unwrap());
}

#[test]
fn lyrics_service_exposes_upstream_helpers_and_wire_shape() {
    let root = write_mod(
        "lyrics-shape",
        r#"{"folium":2,"id":"lyrics-shape","name":"Lyrics shape","version":"1.0.0","client":"client.mjs"}"#,
        r#"export default function activate(folium) {
    const ranges = folium.lyrics.buildWordColorRanges('love 愛', [{ word: 'love', color: '#f00' }, { word: '愛', color: '#0f0' }]);
    if (ranges.length !== 2 || ranges[0].color !== '#f00' || ranges[1].color !== '#0f0') throw new Error('bad ranges');
    if (folium.lyrics.resolveWordColor('LOVE!', [{ word: 'love', color: '#f00' }], '#fff') !== '#f00') throw new Error('bad color');
    folium.lyrics.getLineRenderEndTime({ startTime: 0, endTime: 2, fullText: 'x' });
    folium.lyrics.segmentWords({ fullText: 'one two' });
    folium.lyrics.getRecentCompletedLine([], -1, 0);
    folium.lyrics.getUpcomingLine([], -1, 0);
    folium.lyrics.getUpcomingLines([], 0, 2);
    folium.lyrics.isPureMusicText('纯音乐，请欣赏');
    folium.lyrics.getLines();
    folium.lyrics.refresh();
}
"#,
    );
    let host = Arc::new(RecordingPayloadHost::default());
    let (runtime, _) = ModRuntime::start(manifest(&root), root.clone(), RuntimeConfig::new(host.clone(), RuntimeRegistries::default())).unwrap();
    runtime.stop().unwrap();
    let calls = host.calls.lock().unwrap();
    let actions = calls.iter().map(|(_, action, _)| action.as_str()).collect::<Vec<_>>();
    assert_eq!(actions, vec!["getLineRenderEndTime", "segmentWords", "getRecentCompletedLine", "getUpcomingLine", "getUpcomingLines", "isPureMusicText", "getLines", "refresh"], "{calls:?}");
    assert_eq!(calls[6].2, serde_json::json!({}));
    assert_eq!(calls[7].2, serde_json::json!({}));
    drop(calls);
    let _ = std::fs::remove_dir_all(root.parent().unwrap());
}

#[test]
fn activation_timer_surface_clamps_like_upstream() {
    let root = write_mod(
        "timer-shape",
        r#"{"folium":1,"id":"timer-shape","name":"Timer shape","version":"1.0.0","client":"client.mjs"}"#,
        r#"export default function activate(folium) {
  if ('onFrame' in folium || 'onResize' in folium) throw new Error('client leaked mount-only frame helpers');
  let badMs = '';
  try { folium.every(Number.NaN, () => {}); } catch (error) { badMs = error.message; }
  if (badMs !== 'client every: ms must be a number') throw new Error(`bad every error: ${badMs}`);
  folium.every(1, () => folium.ui.openPlayerPanel('tick'));
}
"#,
    );
    let host = Arc::new(RecordingPayloadHost::default());
    let (runtime, _) = ModRuntime::start(manifest(&root), root.clone(), RuntimeConfig::new(host.clone(), RuntimeRegistries::default())).unwrap();
    let errors = runtime.tick(9_000_000_000_000.0).unwrap();
    assert!(errors.is_empty(), "{errors:?}");
    runtime.stop().unwrap();
    let tabs = host.calls.lock().unwrap().iter()
        .filter(|(_, action, _)| action == "openPlayerPanel")
        .filter_map(|(_, _, payload)| payload.get("tab").and_then(Value::as_str).map(str::to_owned))
        .collect::<Vec<_>>();
    assert_eq!(tabs, vec!["folium:timer-shape:tick"], "{tabs:?}");
    let _ = std::fs::remove_dir_all(root.parent().unwrap());
}

#[test]
fn omni_service_validates_and_sends_the_upstream_arguments() {
    let root = write_mod(
        "omni-shape",
        r#"{"folium":1,"id":"omni-shape","name":"Omni shape","version":"1.0.0","client":"client.mjs"}"#,
        r#"export default async function activate(folium) {
  for (const key of ['getPlaybackState', 'getPreferences', 'setPreferences', 'getCapabilities']) {
    if (key in folium.omni) throw new Error(`omni leaked non-upstream ${key}`);
  }
  let badQuery = '';
  await folium.omni.searchSongs('   ').catch((error) => { badQuery = error.message; });
  if (badQuery !== 'invalid-arguments: query must be 1-200 characters after trimming') throw new Error(`bad query error: ${badQuery}`);
  let badSong = '';
  await folium.omni.getLyrics({ ref: 'collection-1' }).catch((error) => { badSong = error.message; });
  if (badSong !== 'invalid-arguments: pass a song DTO that came from the host') throw new Error(`bad song error: ${badSong}`);
  await folium.omni.searchSongs('  abc  ', { providerId: 'netease', cursor: 'next', limit: 999 });
  await folium.omni.resolveSongs([{ source: 'netease', id: '1' }]);
  await folium.omni.getLyrics({ ref: 'song-1' });
  await folium.omni.resolveCollection({ source: 'netease', kind: 'album', id: '2' });
  await folium.omni.getTracks({ ref: 'collection-1' }, { limit: 0.4 });
  folium.omni.describeSong({ ref: 'song-1' });
}
"#,
    );
    let host = Arc::new(RecordingPayloadHost::default());
    let (runtime, _) = ModRuntime::start(manifest(&root), root.clone(), RuntimeConfig::new(host.clone(), RuntimeRegistries::default())).unwrap();
    runtime.stop().unwrap();
    let calls = host.calls.lock().unwrap();
    let omni = calls.iter().filter(|(service, _, _)| service == "omni").collect::<Vec<_>>();
    assert_eq!(omni.len(), 6, "{calls:?}");
    assert_eq!(omni[0].1, "searchSongs");
    assert_eq!(omni[0].2.get("query").and_then(Value::as_str), Some("abc"), "{calls:?}");
    assert_eq!(omni[0].2.pointer("/page/limit").and_then(Value::as_u64), Some(50), "{calls:?}");
    assert_eq!(omni[0].2.pointer("/page/cursor").and_then(Value::as_str), Some("next"), "{calls:?}");
    assert_eq!(omni[1].1, "resolveSongs");
    assert_eq!(omni[2].1, "getLyrics");
    assert_eq!(omni[3].1, "resolveCollection");
    assert_eq!(omni[4].1, "getTracks");
    assert_eq!(omni[4].2.pointer("/page/limit").and_then(Value::as_u64), Some(1), "{calls:?}");
    assert_eq!(omni[5].1, "describeSong");
    drop(calls);
    let _ = std::fs::remove_dir_all(root.parent().unwrap());
}

#[test]
fn account_service_exposes_only_upstream_get_state() {
    let root = write_mod(
        "account-shape",
        r#"{"folium":1,"id":"account-shape","name":"Account shape","version":"1.0.0","client":"client.mjs"}"#,
        r#"export default function activate(folium) {
  for (const key of ['list', 'getCurrent', 'signIn', 'signOut', 'refresh']) {
    if (key in folium.account) throw new Error(`account leaked non-upstream ${key}`);
  }
  if (folium.account.getState(1) !== null) throw new Error('non-string provider id must answer null');
  folium.account.getState();
  folium.account.getState('netease');
}
"#,
    );
    let host = Arc::new(RecordingPayloadHost::default());
    let (runtime, _) = ModRuntime::start(manifest(&root), root.clone(), RuntimeConfig::new(host.clone(), RuntimeRegistries::default())).unwrap();
    runtime.stop().unwrap();
    let calls = host.calls.lock().unwrap();
    let providers = calls.iter()
        .filter(|(service, action, _)| service == "account" && action == "getState")
        .map(|(_, _, payload)| payload.get("providerId").cloned().unwrap_or(Value::Null))
        .collect::<Vec<_>>();
    assert_eq!(providers, vec![Value::Null, Value::String("netease".to_owned())], "{calls:?}");
    drop(calls);
    let _ = std::fs::remove_dir_all(root.parent().unwrap());
}

#[test]
fn rpc_on_validates_and_delivers_the_upstream_shared_payload() {
    let root = write_mod(
        "rpc-shape",
        r#"{"folium":1,"id":"rpc-shape","name":"Rpc shape","version":"1.0.0","client":"client.mjs"}"#,
        r#"export default function activate(folium) {
  if ('expose' in folium.rpc) throw new Error('client rpc leaked non-upstream expose');
  let badName = '';
  try { folium.rpc.on('bad name', () => {}); } catch (error) { badName = error.message; }
  if (badName !== 'rpc.on requires a name matching /^[a-zA-Z0-9][a-zA-Z0-9._-]*$/') throw new Error(`bad rpc name error: ${badName}`);
  folium.rpc.on('main.message', (payload) => { payload.seen = true; folium.ui.openPlayerPanel('one'); });
  folium.rpc.on('main.message', (payload) => { if (!payload.seen) throw new Error('payload was not shared'); folium.ui.openPlayerPanel('two'); });
  const off = folium.rpc.on('main.message', () => folium.ui.openPlayerPanel('three'));
  off();
}
"#,
    );
    let host = Arc::new(RecordingPayloadHost::default());
    let (runtime, _) = ModRuntime::start(manifest(&root), root.clone(), RuntimeConfig::new(host.clone(), RuntimeRegistries::default())).unwrap();
    let errors = runtime.emit_rpc("main.message", serde_json::json!({"seen":false})).unwrap();
    assert!(errors.is_empty(), "{errors:?}");
    runtime.stop().unwrap();
    let calls = host.calls.lock().unwrap();
    let tabs = calls.iter()
        .filter(|(service, action, _)| service == "ui" && action == "openPlayerPanel")
        .map(|(_, _, payload)| payload.get("tab").and_then(Value::as_str).unwrap().to_owned())
        .collect::<Vec<_>>();
    assert_eq!(tabs, vec!["folium:rpc-shape:one", "folium:rpc-shape:two"], "{calls:?}");
    drop(calls);
    let _ = std::fs::remove_dir_all(root.parent().unwrap());
}

#[test]
fn storage_service_has_the_upstream_members_and_undefined_misses() {
    let root = write_mod(
        "storage-shape",
        r#"{"folium":1,"id":"storage-shape","name":"Storage shape","version":"1.0.0","client":"client.mjs","permissions":["filesystem.data"]}"#,
        r#"export default async function activate(folium) {
  if ('clear' in folium.storage) throw new Error('storage leaked non-upstream clear');
  if (!('has' in folium.storage)) throw new Error('storage lacks upstream has');
  const missing = await folium.storage.get('missing');
  if (missing !== undefined) throw new Error('storage miss must be undefined');
  await folium.storage.has('missing');
  await folium.storage.set('key', { a: 1 });
  await folium.storage.delete('key');
  await folium.storage.keys();
}
"#,
    );
    let host = Arc::new(RecordingPayloadHost::default());
    let (runtime, _) = ModRuntime::start(manifest(&root), root.clone(), RuntimeConfig::new(host.clone(), RuntimeRegistries::default())).unwrap();
    runtime.stop().unwrap();
    let actions = host.calls.lock().unwrap().iter().filter(|(service, _, _)| service == "storage").map(|(_, action, _)| action.clone()).collect::<Vec<_>>();
    assert_eq!(actions, vec!["get", "has", "set", "delete", "keys"], "{actions:?}");
    let _ = std::fs::remove_dir_all(root.parent().unwrap());
}

#[test]
fn net_response_matches_the_upstream_frozen_shape() {
    let root = write_mod(
        "net-shape",
        r#"{"folium":1,"id":"net-shape","name":"Net shape","version":"1.0.0","client":"client.mjs","permissions":["net.fetch"]}"#,
        r#"export default async function activate(folium) {
  const response = await folium.net.fetch('https://example.test/data', { responseType: 'arrayBuffer', session: 'hidden' });
  if (response.status !== 200 || !response.ok || response.statusText !== 'OK') throw new Error('bad status');
  if (response.text() !== '{"a":1}') throw new Error(`bad text: ${response.text()}`);
  if (response.json().a !== 1) throw new Error('bad json');
  if ('arrayBuffer' in response) throw new Error('ordinary mods must not receive arrayBuffer');
  if ('url' in response || 'redirected' in response || 'clone' in response) throw new Error('response leaked non-upstream fields');
  if (typeof response.headers.get === 'function') throw new Error('headers must be the upstream frozen object');
  if (response.headers['content-type'] !== 'application/json') throw new Error('bad headers');
}
"#,
    );
    let host = Arc::new(RecordingPayloadHost::default());
    let (runtime, _) = ModRuntime::start(manifest(&root), root.clone(), RuntimeConfig::new(host.clone(), RuntimeRegistries::default())).unwrap();
    runtime.stop().unwrap();
    let calls = host.calls.lock().unwrap();
    let fetch = calls.iter().find(|(_, action, _)| action == "fetch").unwrap();
    assert_eq!(fetch.2.get("url").and_then(Value::as_str), Some("https://example.test/data"), "{calls:?}");
    assert!(fetch.2.get("responseType").is_none(), "{calls:?}");
    assert!(fetch.2.get("session").is_none(), "{calls:?}");
    drop(calls);
    let _ = std::fs::remove_dir_all(root.parent().unwrap());
}

#[test]
fn source_mod_net_fetch_is_exempt_and_can_read_bytes() {
    let root = write_mod(
        "source-net-shape",
        r#"{"folium":2,"id":"source-net-shape","name":"Source net shape","version":"1.0.0","client":"client.mjs","sources":[{"id":"main","name":"Main","requires":["search@1"]}]}"#,
        r#"export default async function activate(folium) {
  folium.sources.register({ id: 'main', displayName: 'Main', capabilities: { 'search@1': { searchSongs() { return { items: [] }; } } } });
  const response = await folium.net.fetch('https://example.test/data', { responseType: 'arrayBuffer', session: 'own' });
  if (typeof response.arrayBuffer !== 'function') throw new Error('source response lacks arrayBuffer');
  const bytes = new Uint8Array(response.arrayBuffer());
  if (bytes.length !== 7 || bytes[0] !== 123) throw new Error(`bad bytes: ${bytes.length}`);
  if (response.text() !== '{"a":1}') throw new Error('bad decoded text');
}
"#,
    );
    let host = Arc::new(RecordingPayloadHost::default());
    let result = ModRuntime::start(manifest(&root), root.clone(), RuntimeConfig::new(host.clone(), RuntimeRegistries::default()));
    let (runtime, _) = result.unwrap();
    runtime.stop().unwrap();
    let calls = host.calls.lock().unwrap();
    let fetch = calls.iter().find(|(_, action, _)| action == "fetch").unwrap();
    assert_eq!(fetch.2.get("responseType").and_then(Value::as_str), Some("base64"), "{calls:?}");
    assert_eq!(fetch.2.get("session").and_then(Value::as_str), Some("own"), "{calls:?}");
    assert_eq!(fetch.2.get("_sourceExempt").and_then(Value::as_bool), Some(true), "{calls:?}");
    drop(calls);
    let _ = std::fs::remove_dir_all(root.parent().unwrap());
}

#[test]
fn folium_one_hides_the_folium_two_lyrics_helper() {
    let root = write_mod(
        "lyrics-version-shape",
        r#"{"folium":1,"id":"lyrics-version-shape","name":"Lyrics version shape","version":"1.0.0","client":"client.mjs"}"#,
        "export default function activate(folium) { if ('isPureMusicText' in folium.lyrics) throw new Error('folium 1 leaked isPureMusicText'); }\n",
    );
    let host = Arc::new(RecordingPayloadHost::default());
    let (runtime, _) = ModRuntime::start(manifest(&root), root.clone(), RuntimeConfig::new(host, RuntimeRegistries::default())).unwrap();
    runtime.stop().unwrap();

    std::fs::write(
        root.join("mod.json"),
        r#"{"folium":2,"id":"lyrics-version-shape-2","name":"Lyrics version shape 2","version":"1.0.0","client":"client.mjs"}"#,
    )
    .unwrap();
    std::fs::write(
        root.join("client.mjs"),
        "export default function activate(folium) { if (!('isPureMusicText' in folium.lyrics)) throw new Error('folium 2 lacks isPureMusicText'); }
",
    )
    .unwrap();
    let host = Arc::new(RecordingPayloadHost::default());
    let (runtime, _) = ModRuntime::start(manifest(&root), root.clone(), RuntimeConfig::new(host, RuntimeRegistries::default())).unwrap();
    runtime.stop().unwrap();
    let _ = std::fs::remove_dir_all(root.parent().unwrap());
}

#[test]
fn event_handlers_run_in_upstream_priority_order() {
    let root = write_mod(
        "event-priority",
        r#"{"folium":1,"id":"event-priority","name":"Event priority","version":"1.0.0","client":"client.mjs"}"#,
        r#"export default function activate(folium) {
    folium.events.on('playback.songChanged', () => folium.ui.openPlayerPanel('normal-first'));
    folium.events.on('playback.songChanged', () => folium.ui.openPlayerPanel('low'), { priority: 'low' });
    folium.events.on('playback.songChanged', () => folium.ui.openPlayerPanel('highest'), { priority: 'highest' });
    folium.events.on('playback.songChanged', () => folium.ui.openPlayerPanel('normal-second'));
    folium.events.on('playback.songChanged', () => folium.ui.openPlayerPanel('high'), { priority: 'high' });
}
"#,
    );
    let host = Arc::new(RecordingPayloadHost::default());
    let (runtime, _) = ModRuntime::start(manifest(&root), root.clone(), RuntimeConfig::new(host.clone(), RuntimeRegistries::default())).unwrap();
    runtime.emit("playback.songChanged", serde_json::json!({"song":null})).unwrap();
    runtime.stop().unwrap();
    let calls = host.calls.lock().unwrap();
    let tabs = calls.iter()
        .filter(|(service, action, _)| service == "ui" && action == "openPlayerPanel")
        .map(|(_, _, payload)| payload.get("tab").and_then(Value::as_str).unwrap().to_owned())
        .collect::<Vec<_>>();
    assert_eq!(tabs, vec![
        "folium:event-priority:highest",
        "folium:event-priority:high",
        "folium:event-priority:normal-first",
        "folium:event-priority:normal-second",
        "folium:event-priority:low",
    ], "{calls:?}");
    drop(calls);
    let _ = std::fs::remove_dir_all(root.parent().unwrap());
}

#[test]
fn activation_scoped_writes_return_stopped_without_reaching_the_host() {
    let root = write_mod(
        "stopped-writes",
        r#"{"folium":1,"id":"stopped-writes","name":"Stopped writes","version":"1.0.0","client":"client.mjs","permissions":["visualizer.mode","equalizer.control","theme.write"]}"#,
        r#"export default function activate(folium) {
  return () => {
    const mode = folium.visualizer.setMode('sonnet');
    const equalizer = folium.equalizer.setMode('off');
    const theme = folium.theme.apply({ name: 'Theme' });
    const releaseEqualizer = folium.equalizer.releaseCurve();
    const releaseTheme = folium.theme.release();
    const good = mode.ok === false && mode.reason === 'stopped'
      && equalizer.ok === false && equalizer.reason === 'stopped'
      && theme.ok === false && theme.reason === 'stopped'
      && releaseEqualizer === false && releaseTheme === false;
    if (!good) throw new Error(`bad stopped write result: ${JSON.stringify({ mode, equalizer, theme, releaseEqualizer, releaseTheme })}`);
  };
}
"#,
    );
    let host = Arc::new(RecordingPayloadHost::default());
    let registries = RuntimeRegistries::default();
    let (runtime, _) = ModRuntime::start(manifest(&root), root.clone(), RuntimeConfig::new(host.clone(), registries)).unwrap();
    let errors = runtime.stop().unwrap();
    assert!(errors.is_empty(), "{errors:?}");
    assert!(host.calls.lock().unwrap().is_empty());
    let _ = std::fs::remove_dir_all(root.parent().unwrap());
}

#[test]
fn replace_queue_requires_the_queue_permission_not_control() {
    let root = write_mod(
        "queue-permission",
        r#"{"folium":1,"id":"queue-permission","name":"Queue permission","version":"1.0.0","client":"client.mjs","permissions":["playback.control"]}"#,
        "export default async function activate(folium) { await folium.playback.replaceQueue([], { expectedVersion: 'v1' }); }
",
    );
    let host = Arc::new(RecordingPayloadHost::default());
    let registries = RuntimeRegistries::default();
    let result = ModRuntime::start(manifest(&root), root.clone(), RuntimeConfig::new(host.clone(), registries));
    let error = result.err().map(|error| error.to_string()).unwrap_or_default();
    assert!(error.contains("permission-denied:playback.queue"), "{error}");
    assert!(host.calls.lock().unwrap().is_empty());
    let _ = std::fs::remove_dir_all(root.parent().unwrap());
}

#[test]
fn malformed_playback_arguments_fail_before_the_host() {
    let root = write_mod(
        "playback-invalid",
        r#"{"folium":1,"id":"playback-invalid","name":"Playback invalid","version":"1.0.0","client":"client.mjs","permissions":["playback.control"]}"#,
        "export default function activate(folium) { folium.playback.setVolume(Number.NaN); }
",
    );
    let host = Arc::new(RecordingPayloadHost::default());
    let registries = RuntimeRegistries::default();
    let result = ModRuntime::start(manifest(&root), root.clone(), RuntimeConfig::new(host.clone(), registries));
    let error = result.err().map(|error| error.to_string()).unwrap_or_default();
    assert!(error.contains("playback.setVolume requires a finite number"), "{error}");
    assert!(host.calls.lock().unwrap().is_empty());
    let _ = std::fs::remove_dir_all(root.parent().unwrap());
}

#[test]
fn disabled_source_registration_is_inert_but_satisfies_activation() {
    let fixture = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("fixtures/sample-source-full");
    let text = std::fs::read_to_string(fixture.join("mod.json")).unwrap();
    let manifest = validate_manifest(&text).manifest.unwrap();
    let registries = RuntimeRegistries::default();
    let mut config = RuntimeConfig::new(Arc::new(NullHost), registries.clone());
    config.source_states.insert("fixture".to_owned(), SourceRuntimeState::Disabled);
    let (runtime, report) = ModRuntime::start(manifest, fixture, config).unwrap();
    assert!(report.sources.iter().all(|source| source.local_id != "fixture"));
    assert!(registries.source("folium.sample-source-full.fixture").is_none());
    assert!(registries.source("folium.sample-source-full.fixture-external").is_some());
    runtime.stop().unwrap();
}

#[test]
fn client_modules_may_import_only_files_inside_the_mod_tree() {
    let root = write_mod(
        "module-import",
        r#"{"folium":1,"id":"module-import","name":"Module import","version":"1.0.0","client":"client.mjs"}"#,
        "import { answer } from './lib/answer.mjs';
export default function activate() { if (answer !== 42) throw new Error('bad import'); }
",
    );
    std::fs::create_dir_all(root.join("lib")).unwrap();
    std::fs::write(root.join("lib/answer.mjs"), "export const answer = 42;
").unwrap();
    let registries = RuntimeRegistries::default();
    let (runtime, _) = ModRuntime::start(manifest(&root), root.clone(), RuntimeConfig::new(Arc::new(NullHost), registries)).unwrap();
    runtime.stop().unwrap();
    let _ = std::fs::remove_dir_all(root.parent().unwrap());
}


#[test]
fn production_page_store_persists_and_migrates_upstream_keys() {
    let unique = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos();
    let root = std::env::temp_dir().join(format!("folium-page-store-{}-{unique}", std::process::id()));
    std::fs::create_dir_all(&root).unwrap();
    std::fs::write(
        root.join("folium-page-storage.json"),
        serde_json::to_string(&vec![
            ("folia_ytm_account".to_owned(), "oldytm".to_owned()),
            ("netease_cookie".to_owned(), "oldcookie".to_owned()),
        ])
        .unwrap(),
    )
    .unwrap();
    let host = ProductionHost::new(root.clone(), format!("folium-page-test-{unique}")).unwrap();
    let call = |action: &str, payload: Value| HostCall {
        mod_id: "source-mod".to_owned(),
        service: "pageStore".to_owned(),
        action: action.to_owned(),
        payload,
    };
    host.invoke(call("create", serde_json::json!({"sourceId":"ytm"}))).unwrap();
    assert_eq!(
        host.invoke(call("get", serde_json::json!({"sourceId":"ytm","key":"account"}))).unwrap(),
        serde_json::json!("oldytm")
    );
    assert_eq!(
        host.invoke(call("keys", serde_json::json!({"sourceId":"ytm"}))).unwrap(),
        serde_json::json!(["account"])
    );
    host.invoke(call("set", serde_json::json!({"sourceId":"demo","key":"abc","value":"v"}))).unwrap();
    host.invoke(call("set", serde_json::json!({"sourceId":"demo","key":"a.b-c_1","value":"w"}))).unwrap();
    assert_eq!(
        host.invoke(call("keys", serde_json::json!({"sourceId":"demo"}))).unwrap(),
        serde_json::json!(["abc", "a.b-c_1"])
    );
    drop(host);
    let host = ProductionHost::new(root.clone(), format!("folium-page-test-{unique}")).unwrap();
    assert_eq!(
        host.invoke(call("get", serde_json::json!({"sourceId":"demo","key":"abc"}))).unwrap(),
        serde_json::json!("v")
    );
    assert_eq!(
        host.invoke(call("get", serde_json::json!({"sourceId":"demo","key":"abc"}))).unwrap(),
        serde_json::json!("v")
    );
    host.invoke(call("set", serde_json::json!({"sourceId":"demo","key":"abc","value":null}))).unwrap();
    assert_eq!(
        host.invoke(call("keys", serde_json::json!({"sourceId":"demo"}))).unwrap(),
        serde_json::json!(["a.b-c_1"])
    );
    let _ = std::fs::remove_dir_all(root);
}


#[test]
fn source_registration_validates_definition_in_upstream_order() {
    let root = write_mod(
        "source-definition-shape",
        r#"{"folium":2,"id":"source-definition-shape","name":"source-definition-shape","version":"1.0.0","client":"client.mjs","sources":[{"id":"main","name":"Main","requires":["search@1"]}]}"#,
        r#"export default function activate(folium) {
  const valid = () => ({ id: 'main', displayName: 'Main', capabilities: { 'search@1': { searchSongs() { return { items: [] }; } } } });
  folium.sources.register(valid());
  const capture = (value) => { try { folium.sources.register(value); return null; } catch (error) { return error.message; } };
  folium.registries.commands.register({
    id: 'probe',
    label: 'Probe',
    run: () => ({
      object: capture(null),
      id: capture({ id: '' }),
      display: capture({ id: 'main', displayName: 42 }),
      short: capture({ id: 'main', displayName: 'Main', shortName: 42 }),
      capabilities: capture({ id: 'main', displayName: 'Main', capabilities: null }),
      missing: capture({ id: 'missing', displayName: 'Main', capabilities: {} }),
      badError: (() => { try { folium.sources.error('bad-code'); return null; } catch (error) { return error.message; } })(),
      errorShape: (() => {
        const cause = { why: 'x' };
        const error = folium.sources.error('unavailable', 42, { cause, httpStatus: 429, retryAfterMs: 250, retryAfter: 999 });
        return { name: error.name, code: error.code, message: error.message, causeIs: error.cause === cause, status: error.httpStatus, retry: error.retryAfterMs, alias: Object.hasOwn(error, 'retryAfter') };
      })(),
    }),
  });
}
"#,
    );
    let registries = RuntimeRegistries::default();
    let (runtime, _) = ModRuntime::start(manifest(&root), root.clone(), RuntimeConfig::new(Arc::new(NullHost), registries.clone())).unwrap();
    let entry = registries.entry("commands", "source-definition-shape:probe").unwrap();
    let result = runtime.invoke_command_token(&entry.token, serde_json::json!({"values":{}})).unwrap();
    assert_eq!(result["object"], serde_json::json!("sources.register requires a source definition"), "{result}");
    assert_eq!(result["id"], serde_json::json!("sources.register: id must be the id of a source in mod.json"), "{result}");
    assert_eq!(result["display"], serde_json::json!("sources.register: displayName must be a FoliumText"), "{result}");
    assert_eq!(result["short"], serde_json::json!("sources.register: shortName must be a FoliumText"), "{result}");
    assert_eq!(result["capabilities"], serde_json::json!("sources.register: capabilities must be an object"), "{result}");
    assert_eq!(result["missing"], serde_json::json!("sources.register: \"missing\" is not a source of this mod's mod.json"), "{result}");
    assert_eq!(result["badError"], serde_json::json!("sources.error: code must be one of auth-required, unsupported, not-public, unavailable, not-playable, preview-only, subscription-required, region-restricted, network, invalid-response"), "{result}");
    assert_eq!(
        result["errorShape"],
        serde_json::json!({"name":"OnlineProviderError","code":"unavailable","message":"source error","causeIs":true,"status":429,"retry":250,"alias":false}),
        "{result}"
    );
    runtime.stop().unwrap();
    let _ = std::fs::remove_dir_all(root);
}


#[test]
fn registries_validate_shape_and_duplicates_in_upstream_order() {
    let root = write_mod(
        "registry-order-shape",
        r#"{"folium":1,"id":"registry-order-shape","name":"registry-order-shape","version":"1.0.0","client":"client.mjs","permissions":["stageLayers"]}"#,
        r#"export default function activate(folium) {
  folium.registries.commands.register({ id: 'alpha', label: 'Alpha', run() {} });
  const capture = (kind, value) => { try { folium.registries[kind].register(value); return null; } catch (error) { return error.message; } };
  folium.registries.commands.register({
    id: 'probe',
    label: 'Probe',
    run: () => ({
      nullDef: capture('commands', null),
      missingId: capture('commands', {}),
      badId: capture('commands', { id: 'Bad', run() {} }),
      duplicateBeforeRun: capture('commands', { id: 'alpha' }),
      missingRun: capture('commands', { id: 'beta' }),
      emptySettingsBeforePanel: capture('settingsSections', { id: 'empty', label: 'Empty', settings: [], settingsPanel: 42 }),
      badSettingsPanel: capture('settingsSections', { id: 'panel', label: 'Panel', settingsPanel: 42, settings: [{ key: 'enabled', type: 'boolean', label: 'Enabled', defaultValue: false }] }),
      visualizerMountFirst: capture('visualizers', { id: 'vizbad', label: {}, settingsPanel: 42 }),
      visualizerPanelType: capture('visualizers', { id: 'vizpanel', label: {}, mount() {}, settingsPanel: 42 }),
      visualizerPanelSchema: capture('visualizers', { id: 'vizschema', label: {}, mount() {}, settingsPanel() {}, settings: [] }),
      backgroundPanelSchema: capture('backgrounds', { id: 'bgschema', label: {}, mount() {}, settingsPanel: 1, settings: [] }),
      stageSlotFirst: capture('stageLayers', { id: 'layerbad', slot: 'bad' }),
      progressSlotFirst: capture('progressButtons', { id: 'progressbad', slot: 'bad' }),
      progressHideType: capture('progressButtons', { id: 'progresshide', slot: 'progress.leading', mount() {}, hideWhenCollapsed: null }),
      homeMountFirst: capture('homeTabs', { id: 'homebad', label: 42 }),
      homeLabel: capture('homeTabs', { id: 'homelabel', mount() {}, label: { en: 42 } }),
      homeOrder: capture('homeTabs', { id: 'homeorder', mount() {}, label: {}, order: NaN }),
      styleType: capture('styles', { id: 'styletype', css: 42 }),
      tuningTarget: capture('tunings', { id: 'tunebad', target: 'latent', label: {}, settings: [{ key: 'cameraScale', type: 'number', label: 'Camera' }] }),
      tuningValid: (() => { try {
        folium.registries.tunings.register({ id: 'tuneok', target: 'sonnet', label: {}, settings: [{ key: 'cameraScale', type: 'number', label: 'Camera', min: -1, max: 4, defaultValue: 99 }] });
        return null;
      } catch (error) { return error.message; } })(),
    }),
  });
}
"#,
    );
    let registries = RuntimeRegistries::default();
    let (runtime, _) = ModRuntime::start(manifest(&root), root.clone(), RuntimeConfig::new(Arc::new(NullHost), registries.clone())).unwrap();
    let entry = registries.entry("commands", "registry-order-shape:probe").unwrap();
    let result = runtime.invoke_command_token(&entry.token, serde_json::json!({"values":{}})).unwrap();
    let generic = "[Folium] commands.register: id must match /^[a-z0-9][a-z0-9-]*$/";
    assert_eq!(result["nullDef"], serde_json::json!(generic), "{result}");
    assert_eq!(result["missingId"], serde_json::json!(generic), "{result}");
    assert_eq!(result["badId"], serde_json::json!(generic), "{result}");
    assert_eq!(result["duplicateBeforeRun"], serde_json::json!("[Folium] commands.register: duplicate id \"registry-order-shape:alpha\""), "{result}");
    assert_eq!(result["missingRun"], serde_json::json!("commands.register: run must be a function"), "{result}");
    assert_eq!(result["emptySettingsBeforePanel"], serde_json::json!("settingsSections.register: settings must declare at least one valid field"), "{result}");
    assert_eq!(result["badSettingsPanel"], serde_json::json!("settingsSections.register: settingsPanel must be a mount function"), "{result}");
    assert_eq!(result["visualizerMountFirst"], serde_json::json!("visualizers.register: mount must be a function"), "{result}");
    assert_eq!(result["visualizerPanelType"], serde_json::json!("visualizers.register: settingsPanel must be a mount function"), "{result}");
    assert_eq!(result["visualizerPanelSchema"], serde_json::json!("visualizers.register: settingsPanel needs a settings schema (it decides keys, defaults and validation)"), "{result}");
    assert_eq!(result["backgroundPanelSchema"], serde_json::json!("backgrounds.register: settingsPanel needs a settings schema"), "{result}");
    assert_eq!(result["stageSlotFirst"], serde_json::json!("stageLayers.register: slot must be one of player.stage.back, player.stage.front, app.overlay"), "{result}");
    assert_eq!(result["progressSlotFirst"], serde_json::json!("progressButtons.register: slot must be one of progress.leading, progress.trailing"), "{result}");
    assert_eq!(result["progressHideType"], serde_json::json!("progressButtons.register: hideWhenCollapsed must be a boolean"), "{result}");
    assert_eq!(result["homeMountFirst"], serde_json::json!("homeTabs.register: mount must be a function"), "{result}");
    assert_eq!(result["homeLabel"], serde_json::json!("homeTabs.register: label must contain localized text"), "{result}");
    assert_eq!(result["homeOrder"], serde_json::json!("homeTabs.register: order must be finite"), "{result}");
    assert_eq!(result["styleType"], serde_json::json!("styles.register: css must be a string"), "{result}");
    assert_eq!(result["tuningTarget"], serde_json::json!("tunings.register: \"latent\" is not a mode with Folium tunables"), "{result}");
    assert_eq!(result["tuningValid"], serde_json::Value::Null, "{result}");
    let tuning = registries.entry("tunings", "registry-order-shape:tuneok").unwrap();
    let setting = &tuning.definition["settings"][0];
    assert_eq!(setting["min"], serde_json::json!(0));
    assert_eq!(setting["max"], serde_json::json!(3));
    assert_eq!(setting["defaultValue"], serde_json::json!(3));
    runtime.stop().unwrap();
    let _ = std::fs::remove_dir_all(root);
}


struct FixedLanguageHost(&'static str);

impl RuntimeHost for FixedLanguageHost {
    fn language_code(&self) -> String {
        self.0.to_owned()
    }
}

#[test]
fn folium2_i18n_loads_mod_locale_files_with_upstream_fallback() {
    let root = write_mod(
        "i18n-shape",
        r#"{"folium":2,"id":"i18n-shape","name":"I18n shape","version":"1.0.0","client":"client.mjs","locales":"locales"}"#,
        r#"export default function activate(folium) {
  folium.registries.commands.register({
    id: 'probe',
    label: 'Probe',
    run: () => ({
      name: folium.i18n.text('source.name'),
      greeting: folium.i18n.text('greeting', { name: 'Folia', ignored: true }),
      fallback: folium.i18n.text('englishOnly'),
      zhOnly: folium.i18n.text('zhOnly'),
      missing: folium.i18n.text('missing.key'),
    }),
  });
}
"#,
    );
    let locales = root.join("locales");
    std::fs::create_dir_all(&locales).unwrap();
    std::fs::write(locales.join("en.json"), r#"{"source":{"name":"Contract test source"},"greeting":"Hello {{name}} {{count}}","englishOnly":"English"}"#).unwrap();
    std::fs::write(locales.join("zh-CN.json"), r#"{"source":{"name":"契约测试音源"},"zhOnly":"只有中文"}"#).unwrap();

    let run = |language: &'static str| {
        let registries = RuntimeRegistries::default();
        let (runtime, _) = ModRuntime::start(manifest(&root), root.clone(), RuntimeConfig::new(Arc::new(FixedLanguageHost(language)), registries.clone())).unwrap();
        let entry = registries.entry("commands", "i18n-shape:probe").unwrap();
        let result = runtime.invoke_command_token(&entry.token, serde_json::json!({"values":{}})).unwrap();
        runtime.stop().unwrap();
        result
    };
    let en = run("en");
    assert_eq!(en["name"], serde_json::json!("Contract test source"), "{en}");
    assert_eq!(en["greeting"], serde_json::json!("Hello Folia {{count}}"), "{en}");
    assert_eq!(en["fallback"], serde_json::json!("English"), "{en}");
    assert_eq!(en["zhOnly"], serde_json::json!(""), "{en}");
    assert_eq!(en["missing"], serde_json::json!(""), "{en}");
    let zh = run("zh-CN");
    assert_eq!(zh["name"], serde_json::json!("契约测试音源"), "{zh}");
    assert_eq!(zh["fallback"], serde_json::json!("English"), "{zh}");
    assert_eq!(zh["zhOnly"], serde_json::json!("只有中文"), "{zh}");
    let _ = std::fs::remove_dir_all(root.parent().unwrap());
}


#[test]
fn source_changed_rereads_the_mutable_registration_object() {
    let root = write_mod(
        "source-change-live",
        r#"{"folium":2,"id":"source-change-live","name":"source-change-live","version":"1.0.0","client":"client.mjs","sources":[{"id":"main","name":"Main","requires":["search@1","lyrics@1"]}]}"#,
        r#"export default function activate(folium) {
  const def = {
    id: 'main',
    displayName: 'Before',
    capabilities: { 'search@1': { searchSongs() { return { items: [] }; } } },
  };
  const handle = folium.sources.register(def);
  folium.registries.commands.register({
    id: 'mutate',
    label: 'Mutate',
    run: () => {
      def.displayName = 'After';
      def.shortName = 'After short';
      def.capabilities = { 'lyrics@1': { getLyrics() { return null; } } };
      handle.changed();
      return true;
    },
  });
}
"#,
    );
    let registries = RuntimeRegistries::default();
    let (runtime, report) = ModRuntime::start(manifest(&root), root.clone(), RuntimeConfig::new(Arc::new(NullHost), registries.clone())).unwrap();
    let source = report.sources.iter().find(|source| source.local_id == "main").unwrap();
    let token = source.token.clone();
    assert!(runtime.source_registration(&token).unwrap().supported_capabilities.contains("search@1"));
    let entry = registries.entry("commands", "source-change-live:mutate").unwrap();
    runtime.invoke_command_token(&entry.token, serde_json::json!({"values":{}})).unwrap();
    let changed = runtime.source_registration(&token).unwrap();
    assert!(!changed.supported_capabilities.contains("search@1"));
    assert!(changed.supported_capabilities.contains("lyrics@1"));
    assert_eq!(changed.display_name, "After");
    assert_eq!(changed.short_name, "After short");
    assert!(source.supported_capabilities.contains("search@1"), "the activation copy remains a snapshot");
    runtime.stop().unwrap();
    let _ = std::fs::remove_dir_all(root.parent().unwrap());
}

