//! Verbatim replication of the upstream vitest vectors of `test/unit/mod-system/modMarketView.test.ts`
//! (the merged list, the sections and the search), complementing the generated-fixture tests.

use folia_mods::{build_mod_view_items, compare_mod_versions, parse_mods_query, search_mod_view_items, section_mod_view_items};
use serde_json::{Value, json};

fn installed_mod(over: Value) -> Value {
    let mut x = json!({
        "id": "nice-mod", "name": "Nice mod", "version": "1.0.0", "author": "someone",
        "description": "Does nice things", "permissions": [], "status": "loaded", "error": null,
        "enabled": true, "trustStale": false, "signature": {"status": "unsigned"}, "devSource": false,
        "experimental": [], "embedOrigins": [], "folia": ">=0.7.0", "hasMain": false,
        "clientUrl": null, "tier": "user",
    });
    for (k, v) in over.as_object().unwrap() {
        x[k] = v.clone();
    }
    x
}

fn market_mod(over: Value) -> Value {
    let mut x = json!({
        "id": "nice-mod", "name": "Nice mod", "version": "1.1.0", "author": "someone",
        "description": "Does nice things", "origin": "community", "channel": "release", "kind": "standard",
        "category": "lyrics", "tags": ["network"], "permissions": [], "experimental": [], "embedOrigins": [],
        "depends": [], "folia": ">=0.7.0", "hasMain": false, "owners": [{"login": "someone", "url": null}],
        "source": null, "repository": null, "bugs": null, "readmeUrl": null, "keyLabel": null, "keyId": null,
        "signedAt": null, "addedAt": null, "updatedAt": "2026-11-01",
        "digest": format!("sha256:{}", "a".repeat(64)),
        "download": {"url": "https://market.example/downloads/x.zip", "sha256": "b".repeat(64), "size": 1},
        "preview": null, "page": "https://market.example/#mod-nice-mod", "hostRange": "ok", "communityBlocked": false,
    });
    for (k, v) in over.as_object().unwrap() {
        x[k] = v.clone();
    }
    x
}

fn awesome_entry(over: Value) -> Value {
    let mut x = json!({
        "id": "outside", "name": "Outside source", "kind": "source", "category": null,
        "description": "A source kept elsewhere", "url": "https://github.com/me/outside", "homepage": null,
        "bugs": null, "owners": [{"login": "me", "url": null}], "tags": [], "addedAt": null,
        "updatedAt": "2026-10-01", "download": null,
    });
    for (k, v) in over.as_object().unwrap() {
        x[k] = v.clone();
    }
    x
}

fn release_of(version: &str) -> Value {
    json!({
        "url": format!("https://github.com/me/outside/releases/download/v{version}/outside-{version}.zip"),
        "sha256": "c".repeat(64), "size": 1024, "version": version, "tag": format!("v{version}"),
        "publishedAt": null, "releasePage": format!("https://github.com/me/outside/releases/tag/v{version}"),
    })
}

fn catalog_of(mods: Vec<Value>, awesome: Vec<Value>) -> Value {
    json!({
        "version": 3, "commit": null, "origin": "https://market.example",
        "categories": [
            {"id": "lyrics", "label": {"zh-CN": "歌词显示", "en": "Lyrics"}},
            {"id": "visualizer", "label": {"zh-CN": "歌词动画", "en": "Visualizers"}},
        ],
        "mods": mods, "awesome": awesome,
    })
}

fn id_label(id: &str) -> String {
    id.to_owned()
}

fn keys(items: &[Value]) -> Vec<String> {
    items.iter().map(|item| item["key"].as_str().unwrap().to_owned()).collect()
}

#[test]
fn orders_versions_by_number() {
    assert!(compare_mod_versions(Some("1.10.0"), Some("1.9.9")) > 0);
    assert_eq!(compare_mod_versions(Some("1.0.0"), Some("1.0.0")), 0);
    assert!(compare_mod_versions(Some("nope"), Some("0.0.1")) < 0);
}

#[test]
fn offers_an_update_only_to_a_user_mod_and_not_one_this_folia_is_too_old_for() {
    let catalog = catalog_of(
        vec![
            market_mod(json!({})),
            market_mod(json!({"id": "old-host", "hostRange": "too-old"})),
            market_mod(json!({"id": "builtin-mod"})),
            market_mod(json!({"id": "same", "version": "1.0.0"})),
        ],
        vec![],
    );
    let items = build_mod_view_items(
        &[
            installed_mod(json!({})),
            installed_mod(json!({"id": "old-host"})),
            installed_mod(json!({"id": "builtin-mod", "tier": "builtin"})),
            installed_mod(json!({"id": "same"})),
        ],
        Some(&catalog),
        &id_label,
    );
    let update: std::collections::BTreeMap<String, bool> =
        items.iter().map(|item| (item["id"].as_str().unwrap().to_owned(), item["hasUpdate"].as_bool().unwrap())).collect();
    assert_eq!(update["nice-mod"], true);
    assert_eq!(update["old-host"], false);
    assert_eq!(update["builtin-mod"], false);
    assert_eq!(update["same"], false);
}

#[test]
fn lists_each_id_once_then_the_market_then_awesome_entries() {
    let items = build_mod_view_items(
        &[installed_mod(json!({}))],
        Some(&catalog_of(vec![market_mod(json!({})), market_mod(json!({"id": "other-mod", "name": "Other"}))], vec![awesome_entry(json!({"id": "nice-mod"}))])),
        &id_label,
    );
    assert_eq!(keys(&items), ["mod:nice-mod", "mod:other-mod", "awesome:nice-mod"]);
    assert!(items[0]["installed"].is_object());
    assert!(items[0]["market"].is_object());
    assert_eq!(items[0]["version"], "1.0.0");
    assert_eq!(items[0]["category"], "lyrics");
}

#[test]
fn offers_an_awesome_entry_release_with_the_signed_copy_protections() {
    let release = awesome_entry(json!({"download": release_of("2.0.0"), "communityBlocked": false}));
    // Absent: the entry itself offers the install; a link-only entry opens its page.
    let absent = build_mod_view_items(&[], Some(&catalog_of(vec![], vec![release.clone(), awesome_entry(json!({"id": "link-only"}))])), &id_label);
    assert_eq!(keys(&absent), ["awesome:outside", "awesome:link-only"]);
    assert_eq!(absent[0]["version"], "2.0.0");
    assert_eq!(absent[0]["awesomeRelease"].is_object(), true);
    assert_eq!(absent[1]["version"], Value::Null);
    assert_eq!(absent[1]["awesomeRelease"].is_object(), false);

    // Installed: the mod's own line stands for the entry, and a newer release is an update.
    let installed = build_mod_view_items(&[installed_mod(json!({"id": "outside", "version": "1.0.0"}))], Some(&catalog_of(vec![], vec![release.clone()])), &id_label);
    assert_eq!(keys(&installed), ["mod:outside"]);
    assert_eq!(installed[0]["hasUpdate"], true);
    assert_eq!(installed[0]["updateVersion"], "2.0.0");
    // Already current: no update.
    let current = build_mod_view_items(&[installed_mod(json!({"id": "outside", "version": "2.0.0"}))], Some(&catalog_of(vec![], vec![release.clone()])), &id_label);
    assert_eq!(current[0]["hasUpdate"], false);
    assert_eq!(current[0]["updateVersion"], Value::Null);
    // An override copy is not the release's to replace.
    let override_ = build_mod_view_items(&[installed_mod(json!({"id": "outside", "version": "1.0.0", "tier": "override"}))], Some(&catalog_of(vec![], vec![release.clone()])), &id_label);
    assert_eq!(override_[0]["hasUpdate"], false);

    // A copy Folium signed is not the release's to replace; the awesome entry keeps its own line.
    let signed = build_mod_view_items(
        &[installed_mod(json!({"id": "outside", "version": "1.0.0", "signature": {"status": "verified"}}))],
        Some(&catalog_of(vec![], vec![release.clone()])),
        &id_label,
    );
    assert_eq!(keys(&signed), ["mod:outside", "awesome:outside"]);
    assert_eq!(signed[0]["hasUpdate"], false);
    assert_eq!(signed[0]["awesomeRelease"].is_object(), false);
    assert_eq!(signed[1]["awesomeRelease"].is_object(), true);
    // No update while community mods are off.
    let blocked_release = awesome_entry(json!({"download": release_of("2.0.0"), "communityBlocked": true}));
    let off = build_mod_view_items(&[installed_mod(json!({"id": "outside", "version": "1.0.0"}))], Some(&catalog_of(vec![], vec![blocked_release])), &id_label);
    assert_eq!(off[0]["hasUpdate"], false);

    // A market mod of the same id wins: its version, not the release's.
    let both = build_mod_view_items(
        &[installed_mod(json!({"id": "outside", "version": "1.0.0"}))],
        Some(&catalog_of(vec![market_mod(json!({"id": "outside", "version": "1.5.0"}))], vec![release])),
        &id_label,
    );
    assert_eq!(both[0]["updateVersion"], "1.5.0");
    assert_eq!(both[0]["awesomeRelease"], Value::Null);
}

#[test]
fn sections_the_list_exactly_as_upstream() {
    let items = build_mod_view_items(
        &[
            installed_mod(json!({})),
            installed_mod(json!({"id": "old-mod", "name": "Old", "error": "host-range-expired", "status": "error"})),
        ],
        Some(&catalog_of(
            vec![
                market_mod(json!({})),
                market_mod(json!({"id": "show", "name": "Show", "category": "visualizer"})),
                market_mod(json!({"id": "stray", "name": "Stray", "category": "unknown-category"})),
            ],
            vec![awesome_entry(json!({}))],
        )),
        &id_label,
    );
    let sections = section_mod_view_items(&items, catalog_of(vec![], vec![])["categories"].as_array().unwrap(), "name");
    let projection: Vec<(String, Vec<String>)> = sections
        .iter()
        .map(|section| {
            (
                section["id"].as_str().unwrap().to_owned(),
                section["items"].as_array().unwrap().iter().map(|item| item["id"].as_str().unwrap().to_owned()).collect(),
            )
        })
        .collect();
    assert_eq!(
        projection,
        vec![
            ("updates".to_owned(), vec!["nice-mod".to_owned()]),
            ("expired".to_owned(), vec!["old-mod".to_owned()]),
            ("installed".to_owned(), vec!["nice-mod".to_owned(), "old-mod".to_owned()]),
            ("category:visualizer".to_owned(), vec!["show".to_owned()]),
            ("category:other".to_owned(), vec!["stray".to_owned()]),
            ("awesome".to_owned(), vec!["outside".to_owned()]),
        ]
    );
}

#[test]
fn searches_with_filters_and_words_installed_first() {
    let label = |id: &str| if id == "lyrics" { "歌词显示".to_owned() } else { id.to_owned() };
    let items = build_mod_view_items(
        &[installed_mod(json!({"id": "desk", "name": "Desk lyrics", "enabled": false}))],
        Some(&catalog_of(
            vec![
                market_mod(json!({"id": "lyric-wall", "name": "Lyric wall"})),
                market_mod(json!({"id": "beta-mod", "name": "Beta", "channel": "beta", "category": "visualizer"})),
            ],
            vec![awesome_entry(json!({}))],
        )),
        &label,
    );
    let ids = |query: &str| keys(&search_mod_view_items(&items, &parse_mods_query(query), "name"));
    assert_eq!(ids("lyric"), ["mod:desk", "mod:lyric-wall"]);
    assert_eq!(ids("@disabled"), ["mod:desk"]);
    assert_eq!(ids("@beta"), ["mod:beta-mod"]);
    assert_eq!(ids("@awesome"), ["awesome:outside"]);
    assert_eq!(ids("@source"), ["awesome:outside"]);
    assert_eq!(ids("歌词"), ["mod:lyric-wall"]);
    assert_eq!(ids("@category:lyrics wall"), ["mod:lyric-wall"]);
}
