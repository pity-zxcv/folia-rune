use folia_core::{
    append_unique_strings, build_local_library_index, clean_local_library_name, create_local_library_assignment,
    follow_entity_redirect, get_active_entities, get_album_import_context_key, get_relative_parent_folder,
    normalize_local_library_name, resolve_entity_names, resolve_local_library_entity, split_local_library_artist_names,
};
use serde_json::{Value, json};

fn normalize_numbers(value: &Value) -> Value {
    match value {
        Value::Array(values) => Value::Array(values.iter().map(normalize_numbers).collect()),
        Value::Object(object) => {
            Value::Object(object.iter().map(|(key, value)| (key.clone(), normalize_numbers(value))).collect())
        }
        Value::Number(number) => number
            .as_f64()
            .filter(|number| number.fract() == 0.0 && *number >= 0.0 && *number <= u64::MAX as f64)
            .map(|number| json!(number as u64))
            .unwrap_or_else(|| value.clone()),
        _ => value.clone(),
    }
}

fn entities() -> Vec<Value> {
    vec![
        json!({"id":"a1","kind":"artist","displayName":"Alpha","aliases":["Alpha"],"normalizedAliases":["alpha"],"createdAt":1,"updatedAt":1}),
        json!({"id":"a2","kind":"artist","displayName":"Alpha2","aliases":["Alpha"],"normalizedAliases":["alpha"],"createdAt":1,"updatedAt":1}),
        json!({"id":"old","kind":"artist","displayName":"Old","aliases":["Old"],"normalizedAliases":["old"],"mergedInto":"a1","createdAt":1,"updatedAt":1}),
        json!({"id":"alb1","kind":"album","displayName":"Alb","aliases":["Alb"],"normalizedAliases":["alb"],"createdAt":1,"updatedAt":1}),
    ]
}

#[test]
fn local_library_catalog_matches_upstream_fixture() {
    let fixture: Value = serde_json::from_str(include_str!("fixtures/local-library-fixture.json")).unwrap();
    let normalize = ["  A\u{030a}  B  ", "\u{212a}B", "I\u{0307}", "　全角　空白　"]
        .into_iter()
        .map(normalize_local_library_name)
        .collect::<Vec<_>>();
    let clean =
        [None, Some(""), Some("  "), Some(" A  B ")].into_iter().map(clean_local_library_name).collect::<Vec<_>>();
    let split = [None, Some(""), Some("A;B；A/唐／ b "), Some("A; a ;A")]
        .into_iter()
        .map(split_local_library_artist_names)
        .collect::<Vec<_>>();
    let song = json!({"filePath":"music/root/sub/album/song.flac","folderName":"root"});
    let names = json!({
        "normalize": normalize,
        "clean": clean,
        "split": split,
        "parent": get_relative_parent_folder(&song),
        "context": get_album_import_context_key(&song, " Album Name "),
    });
    assert_eq!(names, fixture["names"]);

    let entities = entities();
    let assignments = vec![
        json!({"songId":"s1","artistEntityIds":["a1"],"artistOrigin":"imported","albumEntityId":"alb1","albumOrigin":"imported","updatedAt":5}),
    ];
    let index = build_local_library_index(&entities, &assignments);
    let mut entity_ids = index.entities_by_id.keys().cloned().collect::<Vec<_>>();
    entity_ids.sort();
    let mut expected_entity_ids = fixture["indexOut"]["entitiesById"].as_array().unwrap().iter().map(|id| id.as_str().unwrap().to_owned()).collect::<Vec<_>>();
    expected_entity_ids.sort();
    assert_eq!(json!(entity_ids), json!(expected_entity_ids));
    let alias_map = index
        .entity_ids_by_alias
        .iter()
        .map(|(key, ids)| (key.clone(), json!(ids)))
        .collect::<serde_json::Map<_, _>>();
    let expected_alias_map = fixture["indexOut"]["entityIdsByAlias"]
        .as_array()
        .unwrap()
        .iter()
        .map(|entry| {
            (
                entry[0].as_str().unwrap().to_owned(),
                json!(entry[1].as_array().unwrap().iter().map(|id| id.as_str().unwrap().to_owned()).collect::<Vec<_>>()),
            )
        })
        .collect::<serde_json::Map<_, _>>();
    assert_eq!(json!(alias_map), json!(expected_alias_map));
    let assignment_ids = index.assignments_by_song_id.keys().cloned().collect::<Vec<_>>();
    assert_eq!(json!(assignment_ids), fixture["indexOut"]["assignmentsBySongId"]);
    let follow = [
        follow_entity_redirect("old", &index.entities_by_id),
        follow_entity_redirect("missing", &index.entities_by_id),
    ];
    assert_eq!(json!(follow), fixture["indexOut"]["follow"]);
    let active = get_active_entities(&entities, Some("artist"))
        .iter()
        .filter_map(|entity| entity.get("id").and_then(Value::as_str).map(str::to_owned))
        .collect::<Vec<_>>();
    assert_eq!(json!(active), fixture["indexOut"]["active"]);

    let inputs = [
        (" alpha ", None, vec![]),
        (" alpha ", None, vec!["a2".to_owned()]),
        (" alpha ", Some("a1"), vec![]),
        ("new", None, vec![]),
        (" ", None, vec![]),
    ];
    let resolutions = inputs
        .iter()
        .enumerate()
        .map(|(i, (name, current, preferred))| {
            resolve_local_library_entity(&entities, None, "artist", name, *current, preferred, 50.0 + i as f64, || {
                format!("created-{i}")
            })
            .map(|resolved| json!({"created":resolved.created,"entity":resolved.entity}))
            .unwrap_or(Value::Null)
        })
        .collect::<Vec<_>>();
    assert_eq!(normalize_numbers(&json!(resolutions)), normalize_numbers(&fixture["resolutions"]));

    assert_eq!(
        json!(append_unique_strings(&["a".into(), "b".into(), "a".into(), "c".into()])),
        fixture["catalog"]["appendUnique"]
    );
    let mut entities_for_names = Vec::new();
    let mut uuid = 0;
    let resolved_ids = resolve_entity_names(
        &mut entities_for_names,
        "artist",
        &["One".into(), "".into(), "Two".into(), "one".into()],
        &["preferred".into()],
        123456.0,
        || {
            let id = format!("uuid-{uuid}");
            uuid += 1;
            id
        },
    );
    assert_eq!(json!(resolved_ids), fixture["catalog"]["resolvedIds"]);
    assert_eq!(
        normalize_numbers(&json!(entities_for_names)),
        normalize_numbers(&fixture["catalog"]["entitiesForNames"])
    );
    assert_eq!(
        normalize_numbers(&create_local_library_assignment(
            "song",
            &["a1".into(), "a2".into()],
            Some("alb1"),
            "matched",
            123456.0,
        )),
        normalize_numbers(&fixture["catalog"]["assignment"])
    );
}
