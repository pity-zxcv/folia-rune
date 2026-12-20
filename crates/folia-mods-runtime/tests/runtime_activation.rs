#![allow(clippy::unwrap_used)]
use std::path::PathBuf;
use std::sync::Arc;

use folia_mods::validate_manifest;
use folia_mods_runtime::{ModRuntime, NullHost, ProductionHost, RuntimeConfig, RuntimeRegistries};

fn fixture(name: &str) -> (folia_mods::Manifest, PathBuf) {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../folia-mods/fixtures")
        .join(name);
    let text = std::fs::read_to_string(root.join("mod.json")).unwrap();
    let validation = validate_manifest(&text);
    assert!(validation.errors.is_empty(), "{}: {:?}", name, validation.errors);
    (validation.manifest.unwrap(), root)
}

fn source_fixture() -> (folia_mods::Manifest, PathBuf) {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("fixtures/sample-source-full");
    let text = std::fs::read_to_string(root.join("mod.json")).unwrap();
    let validation = validate_manifest(&text);
    assert!(validation.errors.is_empty(), "{:?}", validation.errors);
    (validation.manifest.unwrap(), root)
}

fn config(registries: RuntimeRegistries) -> RuntimeConfig {
    RuntimeConfig::new(Arc::new(NullHost), registries)
}

#[test]
fn activates_minimal_verified_client_and_stops_cleanly() {
    let registries = RuntimeRegistries::default();
    let (manifest, root) = fixture("sample-beta-hello");
    let has_main = manifest.main.is_some();
    let (runtime, report) = ModRuntime::start(manifest, root, config(registries.clone())).unwrap();
    assert_eq!(report.mod_id, "sample-beta-hello");
    if has_main {
        assert!(report.main_executed, "{report:?}");
    } else {
        assert!(!report.main_executed);
    }
    assert!(runtime.is_active());
    let errors = runtime.stop().unwrap();
    assert!(errors.is_empty(), "{errors:?}");
    assert!(!runtime.is_active());
}

#[test]
fn activates_registry_mod_and_unregisters_on_stop() {
    let registries = RuntimeRegistries::default();
    let (manifest, root) = fixture("more-progress-buttons");
    let (runtime, report) = ModRuntime::start(manifest, root, config(registries.clone())).unwrap();
    assert_eq!(report.mod_id, "more-progress-buttons");
    assert_eq!(registries.entries("settingsSections").len(), 1);
    assert_eq!(registries.entries("progressButtons").len(), 3);
    assert_eq!(registries.entries("styles").len(), 1);
    assert!(registries.entry("settingsSections", "more-progress-buttons:buttons").is_some());
    let errors = runtime.stop().unwrap();
    assert!(errors.is_empty(), "{errors:?}");
    assert!(registries.entries("settingsSections").is_empty());
    assert!(registries.entries("progressButtons").is_empty());
    assert!(registries.entries("styles").is_empty());
}

#[test]
fn activates_folium2_source_and_registers_declared_sources() {
    let registries = RuntimeRegistries::default();
    let (manifest, root) = source_fixture();
    let (runtime, report) = ModRuntime::start(manifest, root, config(registries.clone())).unwrap();
    assert_eq!(report.sources.len(), 2, "{report:?}");
    assert!(registries.source("folium.sample-source-full.fixture").is_some());
    assert!(registries.source("folium.sample-source-full.fixture-external").is_some());
    let errors = runtime.stop().unwrap();
    assert!(errors.is_empty(), "{errors:?}");
    assert!(registries.sources().is_empty());
}

#[test]
fn invokes_registered_source_search_audio_and_lyrics() {
    let registries = RuntimeRegistries::default();
    let (manifest, root) = source_fixture();
    let (runtime, _) = ModRuntime::start(manifest, root, config(registries.clone())).unwrap();
    let source = registries.source("folium.sample-source-full.fixture").unwrap();
    let page = runtime
        .invoke_source(&source, "search@1", "searchSongs", vec![serde_json::json!("雾"), serde_json::json!(10), serde_json::json!(0)])
        .unwrap();
    assert_eq!(page["items"][0]["id"], serde_json::json!("s-1"), "{page}");
    let audio = runtime
        .invoke_source(&source, "playback.audio@1", "getAudioSource", vec![serde_json::json!({"id":"s-2"}), serde_json::json!("high")])
        .unwrap();
    assert!(audio["url"].as_str().unwrap().starts_with("data:audio/wav;base64,"), "{audio}");
    let lyrics = runtime
        .invoke_source(&source, "lyrics@1", "getLyrics", vec![serde_json::json!({"id":"s-2"})])
        .unwrap();
    assert_eq!(lyrics["main"]["format"], serde_json::json!("lrc"), "{lyrics}");
    runtime.stop().unwrap();
}

#[test]
fn invokes_catalog_cloud_rank_subscription_and_resolve_members() {
    let registries = RuntimeRegistries::default();
    let (manifest, root) = source_fixture();
    let (runtime, _) = ModRuntime::start(manifest, root, config(registries.clone())).unwrap();
    let source = registries.source("folium.sample-source-full.fixture").unwrap();
    let cloud = runtime
        .invoke_source(&source, "catalog@1", "getCloudTracks", vec![serde_json::json!(2), serde_json::json!(0)])
        .unwrap();
    assert_eq!(cloud["items"].as_array().unwrap().len(), 2, "{cloud}");
    assert_eq!(cloud["items"][0]["id"], serde_json::json!("s-1"), "{cloud}");
    let rank = runtime
        .invoke_source(&source, "catalog@1", "getListeningRankTracks", vec![serde_json::json!("week"), serde_json::json!(50), serde_json::json!(0)])
        .unwrap();
    assert_eq!(rank["items"].as_array().unwrap().len(), 2, "{rank}");
    let subscribed = runtime
        .invoke_source(&source, "catalog@1", "getSubscriptionStatus", vec![serde_json::json!("playlist"), serde_json::json!("pl-1")])
        .unwrap();
    assert_eq!(subscribed, serde_json::json!(true), "{subscribed}");
    let unsubscribed = runtime
        .invoke_source(&source, "catalog@1", "getSubscriptionStatus", vec![serde_json::json!("album"), serde_json::json!("al-1")])
        .unwrap();
    assert_eq!(unsubscribed, serde_json::json!(false), "{unsubscribed}");
    let resolved = runtime
        .invoke_source(&source, "catalog@1", "resolveSongCatalogRefs", vec![serde_json::json!({"id":"s-3"})])
        .unwrap();
    assert_eq!(resolved["id"], serde_json::json!("s-3"), "{resolved}");
    runtime.stop().unwrap();
}

#[test]
fn invokes_registered_command_with_upstream_values_payload() {
    let unique = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos();
    let root = std::env::temp_dir().join(format!("folium-command-test-{}-{unique}", std::process::id()));
    std::fs::create_dir_all(&root).unwrap();
    std::fs::write(
        root.join("mod.json"),
        r#"{"folium":1,"id":"command-echo","name":"command-echo","version":"1.0.0","client":"client.mjs"}"#,
    )
    .unwrap();
    std::fs::write(
        root.join("client.mjs"),
        r#"export default function activate(folium) {
  folium.registries.commands.register({
    id: 'echo',
    label: 'Echo',
    globalShortcut: true,
    params: [
      { key: 'text', type: 'text', label: 'Text', defaultValue: '' },
      { key: 'bad', type: 'secret', label: 'Bad' },
      { key: 'text', type: 'text', label: 'Duplicate' },
    ],
    run: async ({ values }) => ({ message: values.text, warnings: ['kept'] }),
  });
}
"#,
    )
    .unwrap();
    let text = std::fs::read_to_string(root.join("mod.json")).unwrap();
    let validation = validate_manifest(&text);
    assert!(validation.errors.is_empty(), "{:?}", validation.errors);
    let registries = RuntimeRegistries::default();
    let (runtime, _) = ModRuntime::start(validation.manifest.unwrap(), root.clone(), config(registries.clone())).unwrap();
    let entry = registries.entry("commands", "command-echo:echo").unwrap();
    let params = entry.definition.get("params").and_then(serde_json::Value::as_array).unwrap();
    assert_eq!(params.len(), 1, "{params:?}");
    assert_eq!(params[0]["type"], serde_json::json!("text"));
    assert_eq!(entry.definition["globalShortcut"], serde_json::json!(false));
    let result = runtime
        .invoke_command_token(&entry.token, serde_json::json!({"values":{"text":"hello"}}))
        .unwrap();
    assert_eq!(result["message"], serde_json::json!("hello"), "{result}");
    assert_eq!(result["warnings"][0], serde_json::json!("kept"), "{result}");
    runtime.stop().unwrap();
    let _ = std::fs::remove_dir_all(root);
}

#[test]
fn rejects_settings_section_without_valid_fields() {
    let unique = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos();
    let root = std::env::temp_dir().join(format!("folium-bad-settings-{}-{unique}", std::process::id()));
    std::fs::create_dir_all(&root).unwrap();
    std::fs::write(
        root.join("mod.json"),
        r#"{"folium":1,"id":"bad-settings","name":"bad-settings","version":"1.0.0","client":"client.mjs"}"#,
    )
    .unwrap();
    std::fs::write(
        root.join("client.mjs"),
        r#"export default function activate(folium) {
  folium.registries.settingsSections.register({ id: 'bad', label: 'Bad', settings: [{ key: 'x', type: 'bogus' }] });
}
"#,
    )
    .unwrap();
    let validation = validate_manifest(&std::fs::read_to_string(root.join("mod.json")).unwrap());
    let result = ModRuntime::start(validation.manifest.unwrap(), root.clone(), config(RuntimeRegistries::default()));
    assert!(result.is_err());
    let error = result.err().unwrap().to_string();
    assert!(error.contains("settings must declare at least one valid field"), "{error}");
    let _ = std::fs::remove_dir_all(root);
}

#[test]
fn secret_settings_roundtrip_through_the_scoped_host_store() {
    let unique = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos();
    let mod_id = format!("secret-echo-{unique}");
    let root = std::env::temp_dir().join(format!("folium-secret-test-{}-{unique}", std::process::id()));
    std::fs::create_dir_all(&root).unwrap();
    std::fs::write(
        root.join("mod.json"),
        format!(r#"{{"folium":1,"id":"{mod_id}","name":"secret-echo","version":"1.0.0","client":"client.mjs"}}"#),
    )
    .unwrap();
    std::fs::write(
        root.join("client.mjs"),
        r#"export default function activate(folium) {
  const seen = [];
  folium.secrets.subscribe((key) => seen.push(key));
  folium.registries.settingsSections.register({
    id: 'main',
    label: 'Main',
    settings: [{ key: 'token', type: 'secret', label: 'Token' }],
  });
  folium.registries.commands.register({
    id: 'roundtrip',
    label: 'Roundtrip',
    run: async ({ values }) => {
      if (typeof values.value === 'string') await folium.secrets.set('token', values.value);
      let undeclared = '';
      try { await folium.secrets.set('other', 'x'); } catch (error) { undeclared = error.message; }
      return { has: await folium.secrets.has('token'), value: await folium.secrets.get('token'), seen, undeclared };
    },
  });
}
"#,
    )
    .unwrap();
    let text = std::fs::read_to_string(root.join("mod.json")).unwrap();
    let validation = validate_manifest(&text);
    assert!(validation.errors.is_empty(), "{:?}", validation.errors);
    let data = root.join("data");
    let host = ProductionHost::new(data, format!("folia-secret-test-{}-{unique}", std::process::id())).unwrap();
    let registries = RuntimeRegistries::default();
    let (runtime, _) = ModRuntime::start(validation.manifest.unwrap(), root.clone(), RuntimeConfig::new(host, registries.clone())).unwrap();
    let command = registries.entries("commands").iter().find(|entry| entry.id.ends_with(":roundtrip")).unwrap().clone();
    let result = runtime.invoke_command_token(&command.token, serde_json::json!({"values":{"value":"secret-value"}})).unwrap();
    assert_eq!(result.get("has").and_then(serde_json::Value::as_bool), Some(true), "{result}");
    assert_eq!(result.get("value").and_then(serde_json::Value::as_str), Some("secret-value"), "{result}");
    assert_eq!(result.get("seen").and_then(serde_json::Value::as_array).map(|items| items.iter().filter_map(serde_json::Value::as_str).collect::<Vec<_>>()), Some(vec!["token"]), "{result}");
    assert!(result.get("undeclared").and_then(serde_json::Value::as_str).unwrap_or_default().contains("secret-undeclared"), "{result}");
    let cleared = runtime.invoke_command_token(&command.token, serde_json::json!({"values":{"value":""}})).unwrap();
    assert_eq!(cleared.get("has").and_then(serde_json::Value::as_bool), Some(false), "{cleared}");
    runtime.stop().unwrap();
    let _ = std::fs::remove_dir_all(root);
}

#[test]
fn playback_service_validates_in_upstream_order() {
    let unique = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos();
    let root = std::env::temp_dir().join(format!("folium-playback-shape-{}-{unique}", std::process::id()));
    std::fs::create_dir_all(&root).unwrap();
    std::fs::write(
        root.join("mod.json"),
        r#"{"folium":1,"id":"playback-shape","name":"playback-shape","version":"1.0.0","client":"client.mjs","permissions":["playback.control","playback.queue"]}"#,
    )
    .unwrap();
    std::fs::write(
        root.join("client.mjs"),
        r#"export default function activate(folium) {
  const capture = async (fn) => { try { await fn(); return null; } catch (error) { return error.message; } };
  folium.registries.commands.register({
    id: 'shape',
    label: 'Shape',
    run: async () => ({
      seek: await capture(() => folium.playback.seek('x')),
      lyricSeek: await capture(() => folium.playback.seekToLyricTime(NaN)),
      volume: await capture(() => folium.playback.setVolume(undefined)),
      muted: await capture(() => folium.playback.setMuted('yes')),
      loop: await capture(() => folium.playback.setLoopMode('sideways')),
      item: await capture(() => folium.playback.playQueueItem(0.5)),
      replaceArray: await capture(() => folium.playback.replaceQueue(null, { expectedVersion: 'q' })),
      replaceRef: await capture(() => folium.playback.replaceQueue([{ ref: 'made-up' }], { expectedVersion: 'q' })),
      replaceVersion: await capture(() => folium.playback.replaceQueue([], {})),
    }),
  });
}
"#,
    )
    .unwrap();
    let validation = validate_manifest(&std::fs::read_to_string(root.join("mod.json")).unwrap());
    assert!(validation.errors.is_empty(), "{:?}", validation.errors);
    let registries = RuntimeRegistries::default();
    let (runtime, _) = ModRuntime::start(validation.manifest.unwrap(), root.clone(), config(registries.clone())).unwrap();
    let entry = registries.entry("commands", "playback-shape:shape").unwrap();
    let result = runtime.invoke_command_token(&entry.token, serde_json::json!({"values":{}})).unwrap();
    assert_eq!(result["seek"], serde_json::json!("playback.seek requires a finite number of seconds"), "{result}");
    assert_eq!(result["lyricSeek"], serde_json::json!("playback.seekToLyricTime requires a finite number of seconds"), "{result}");
    assert_eq!(result["volume"], serde_json::json!("playback.setVolume requires a finite number"), "{result}");
    assert_eq!(result["muted"], serde_json::json!("playback.setMuted requires a boolean"), "{result}");
    assert_eq!(result["loop"], serde_json::json!("playback.setLoopMode: unknown mode \"sideways\""), "{result}");
    assert_eq!(result["item"], serde_json::json!("playback.playQueueItem requires an integer index"), "{result}");
    assert_eq!(result["replaceArray"], serde_json::json!("invalid-arguments: songs must be an array"), "{result}");
    assert_eq!(result["replaceRef"], serde_json::json!("invalid-arguments: songs[0] is not a song DTO that came from the host"), "{result}");
    assert_eq!(result["replaceVersion"], serde_json::json!("invalid-arguments: expectedVersion must be a string"), "{result}");
    runtime.stop().unwrap();

    std::fs::write(
        root.join("mod.json"),
        r#"{"folium":1,"id":"playback-shape-denied","name":"playback-shape-denied","version":"1.0.0","client":"client.mjs"}"#,
    )
    .unwrap();
    let validation = validate_manifest(&std::fs::read_to_string(root.join("mod.json")).unwrap());
    assert!(validation.errors.is_empty(), "{:?}", validation.errors);
    let registries = RuntimeRegistries::default();
    let (runtime, _) = ModRuntime::start(validation.manifest.unwrap(), root.clone(), config(registries.clone())).unwrap();
    let entry = registries.entry("commands", "playback-shape-denied:shape").unwrap();
    let result = runtime.invoke_command_token(&entry.token, serde_json::json!({"values":{}})).unwrap();
    assert_eq!(result["seek"], serde_json::json!("playback.seek requires a finite number of seconds"), "{result}");
    runtime.stop().unwrap();
    let _ = std::fs::remove_dir_all(root);
}

#[test]
fn experimental_surface_uses_upstream_names_and_event_options() {
    let unique = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos();
    let root = std::env::temp_dir().join(format!("folium-experimental-shape-{}-{unique}", std::process::id()));
    std::fs::create_dir_all(&root).unwrap();
    std::fs::write(
        root.join("mod.json"),
        r#"{"folium":1,"id":"experimental-shape","name":"experimental-shape","version":"1.0.0","client":"client.mjs","experimental":["omni.providers","omni.hooks","ponder.targets","player.layout","remote.actions","platform.raw"]}"#,
    )
    .unwrap();
    std::fs::write(
        root.join("client.mjs"),
        r#"export default function activate(folium) {
  folium.registries.commands.register({
    id: 'shape',
    label: 'Shape',
    run: () => {
      const errors = {};
      try { folium.experimental['player.layout']; } catch (error) { errors.playerLayout = error.message; }
      try { folium.experimental.anything; } catch (error) { errors.anything = error.message; }
      try { folium.events.on('playback.stateChanged', () => {}, { priority: 'bogus' }); } catch (error) { errors.priority = error.message; }
      let stringOptionsAccepted = false;
      try { folium.events.on('playback.stateChanged', () => {}, 'bogus')(); stringOptionsAccepted = true; } catch {}
      return {
        keys: Object.keys(folium.experimental),
        providers: typeof folium.experimental['omni.providers'].register,
        hooks: typeof folium.experimental['omni.hooks'].on,
        ponder: typeof folium.experimental['ponder.targets'].register,
        remote: typeof folium.experimental['remote.actions'].register,
        platform: typeof folium.experimental['platform.raw'].request,
        errors,
        stringOptionsAccepted,
      };
    },
  });
}
"#,
    )
    .unwrap();
    let validation = validate_manifest(&std::fs::read_to_string(root.join("mod.json")).unwrap());
    assert!(validation.errors.is_empty(), "{:?}", validation.errors);
    let registries = RuntimeRegistries::default();
    let (runtime, _) = ModRuntime::start(validation.manifest.unwrap(), root.clone(), config(registries.clone())).unwrap();
    let entry = registries.entry("commands", "experimental-shape:shape").unwrap();
    let result = runtime.invoke_command_token(&entry.token, serde_json::json!({"values":{}})).unwrap();
    assert_eq!(result["keys"], serde_json::json!(["omni.providers","omni.hooks","ponder.targets","remote.actions","platform.raw"]), "{result}");
    assert_eq!(result["providers"], serde_json::json!("function"), "{result}");
    assert_eq!(result["hooks"], serde_json::json!("function"), "{result}");
    assert_eq!(result["ponder"], serde_json::json!("function"), "{result}");
    assert_eq!(result["remote"], serde_json::json!("function"), "{result}");
    assert_eq!(result["platform"], serde_json::json!("function"), "{result}");
    assert_eq!(result["errors"]["playerLayout"], serde_json::json!("experimental-unknown:player.layout"), "{result}");
    assert_eq!(result["errors"]["anything"], serde_json::json!("experimental-not-declared:anything (add it to \"experimental\" in mod.json)"), "{result}");
    assert_eq!(result["errors"]["priority"], serde_json::json!("events.on(playback.stateChanged): unknown priority \"bogus\""), "{result}");
    assert_eq!(result["stringOptionsAccepted"], serde_json::json!(true), "{result}");
    runtime.stop().unwrap();
    let _ = std::fs::remove_dir_all(root);
}

#[test]
fn settings_section_values_persist_through_the_production_host() {
    let unique = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos();
    let root = std::env::temp_dir().join(format!("folium-settings-store-{}-{unique}", std::process::id()));
    let data = root.join("data");
    std::fs::create_dir_all(&root).unwrap();
    std::fs::write(
        root.join("mod.json"),
        r#"{"folium":1,"id":"settings-echo","name":"settings-echo","version":"1.0.0","client":"client.mjs"}"#,
    )
    .unwrap();
    std::fs::write(
        root.join("client.mjs"),
        r#"export default function activate(folium) {
  const section = folium.registries.settingsSections.register({
    id: 'main',
    label: 'Main',
    settings: [
      { key: 'text', type: 'text', label: 'Text', defaultValue: 'fallback' },
      { key: 'secret', type: 'secret', label: 'Secret' },
    ],
  });
  folium.registries.commands.register({
    id: 'roundtrip',
    label: 'Roundtrip',
    run: ({ values }) => {
      if (typeof values.setText === 'string') section.settings.set({ text: values.setText, bogus: true });
      if (values.reset === true) section.settings.reset();
      return section.settings.get();
    },
  });
}
"#,
    )
    .unwrap();
    let validation = validate_manifest(&std::fs::read_to_string(root.join("mod.json")).unwrap());
    let manifest = validation.manifest.unwrap();
    let registries = RuntimeRegistries::default();
    let host = ProductionHost::new(data.clone(), format!("folium-settings-test-{}", std::process::id())).unwrap();
    let (runtime, _) = ModRuntime::start(manifest.clone(), root.clone(), RuntimeConfig::new(host, registries.clone())).unwrap();
    let entry = registries.entry("commands", "settings-echo:roundtrip").unwrap();
    let result = runtime
        .invoke_command_token(&entry.token, serde_json::json!({"values":{"setText":"hello"}}))
        .unwrap();
    assert_eq!(result["text"], serde_json::json!("hello"), "{result}");
    assert!(result.get("secret").is_none(), "{result}");
    assert!(result.get("bogus").is_none(), "{result}");
    runtime.stop().unwrap();

    let host = ProductionHost::new(data, format!("folium-settings-test-{}", std::process::id())).unwrap();
    let (runtime, _) = ModRuntime::start(manifest, root.clone(), RuntimeConfig::new(host, registries.clone())).unwrap();
    let entry = registries.entry("commands", "settings-echo:roundtrip").unwrap();
    let result = runtime.invoke_command_token(&entry.token, serde_json::json!({"values":{}})).unwrap();
    assert_eq!(result["text"], serde_json::json!("hello"), "{result}");
    let result = runtime
        .invoke_command_token(&entry.token, serde_json::json!({"values":{"reset":true}}))
        .unwrap();
    assert_eq!(result["text"], serde_json::json!("fallback"), "{result}");
    runtime.stop().unwrap();
    let _ = std::fs::remove_dir_all(root);
}


#[test]
fn export_context_keeps_pure_helpers_but_closes_host_services() {
    let unique = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos();
    let root = std::env::temp_dir().join(format!("folium-export-context-{}-{unique}", std::process::id()));
    std::fs::create_dir_all(&root).unwrap();
    std::fs::write(
        root.join("mod.json"),
        r#"{"folium":1,"id":"export-context","name":"export-context","version":"1.0.0","client":"client.mjs"}"#,
    )
    .unwrap();
    std::fs::write(
        root.join("client.mjs"),
        r#"export default function activate(folium) {
  const expectError = (what, fn) => {
    try { fn(); } catch (error) {
      if (error.message === what) return;
      throw new Error(`${what} expected, got ${error.message}`);
    }
    throw new Error(`${what} expected, call succeeded`);
  };
  expectError('playback-unavailable-in-export-context', () => folium.playback.getState());
  expectError('ui-unavailable-in-export-context', () => folium.ui.toast('x'));
  expectError('lyrics-unavailable-in-export-context', () => folium.lyrics.getLines());
  expectError('theme-unavailable-in-export-context', () => folium.theme.getCurrent());
  expectError('equalizer-unavailable-in-export-context', () => folium.equalizer.getState());
  expectError('visualizer-unavailable-in-export-context', () => folium.visualizer.getMode());
  if (typeof folium.lyrics.getRecentCompletedLine !== 'function') throw new Error('lyric helper missing');
  if (typeof folium.theme.resolveFontStack !== 'function') throw new Error('theme helper missing');
  if (folium.host.folium.major !== 1 || folium.host.folium.minor !== 10) throw new Error(`bad Folium 1 host version ${JSON.stringify(folium.host.folium)}`);
  if ('debug' in folium.log) throw new Error('non-upstream debug log surface present');

  const command = folium.registries.commands.register({ id: 'cmd', label: 'Command', run() {} });
  const home = folium.registries.homeTabs.register({ id: 'home', label: 'Home', mount() {} });
  const settings = folium.registries.settingsSections.register({ id: 'main', label: 'Main', settings: [{ key: 'enabled', type: 'boolean', label: 'Enabled', defaultValue: false }] });
  if (command.id !== 'export-context:cmd' || home.id !== 'export-context:home') throw new Error('inert handles are not namespaced');
  if (settings.id !== 'export-context:main') throw new Error(`live settings registration missing: ${settings.id}`);
  try {
    folium.registries.stageLayers.register({ id: 'layer', slot: 'background', mount() {} });
    throw new Error('stageLayers permission unexpectedly granted');
  } catch (error) {
    if (error.message !== 'permission-denied:stageLayers') throw error;
  }
}
"#,
    )
    .unwrap();
    let validation = validate_manifest(&std::fs::read_to_string(root.join("mod.json")).unwrap());
    assert!(validation.errors.is_empty(), "{:?}", validation.errors);
    let registries = RuntimeRegistries::default();
    let mut config = config(registries.clone());
    config.context = folia_mods_runtime::RuntimeContextKind::Export;
    let (runtime, _) = ModRuntime::start(validation.manifest.unwrap(), root.clone(), config).unwrap();
    assert!(registries.entries("commands").is_empty(), "UI-only commands must be inert in export");
    assert!(registries.entries("homeTabs").is_empty(), "UI-only home tabs must be inert in export");
    assert!(registries.entry("settingsSections", "export-context:main").is_some(), "settings sections stay live in export");
    runtime.stop().unwrap();
    let _ = std::fs::remove_dir_all(root);
}
