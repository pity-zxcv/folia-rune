use folia_omni::{
    OnlineMusicProviderRegistry, ProviderRegistration, can_resolve_song_catalog_ref,
    resolve_collection_artist_catalog_id, resolve_song_catalog_ref, resolve_song_catalog_ref_set,
};
use serde_json::{Value, json};
use std::sync::Arc;

fn reference(kind: &str, id: &str) -> Value {
    json!({"providerId":"fixture","kind":kind,"id":id})
}

fn artist(id: impl Into<Value>, name: &str, catalog_ref: Option<Value>) -> Value {
    let mut value = json!({"id":id.into(),"name":name});
    if let Some(catalog_ref) = catalog_ref {
        value["catalogRef"] = catalog_ref;
    }
    value
}

fn album(id: impl Into<Value>, name: &str, catalog_ref: Option<Value>) -> Value {
    let mut value = json!({"id":id.into(),"name":name});
    if let Some(catalog_ref) = catalog_ref {
        value["catalogRef"] = catalog_ref;
    }
    value
}

fn song_with(album_value: Value, artists_value: Value) -> Value {
    json!({
        "id":"song",
        "title":"Song",
        "artists":artists_value,
        "album":album_value,
        "sourceRef":{"kind":"online","providerId":"fixture"},
    })
}

fn plain_registry() -> OnlineMusicProviderRegistry {
    let mut registry = OnlineMusicProviderRegistry::default();
    registry.register(ProviderRegistration::new("fixture"));
    registry
}

fn insert_present(object: &mut Value, key: &str, value: Option<Value>) {
    if let Some(value) = value {
        object[key] = value;
    }
}

#[tokio::test]
async fn catalog_refs_match_upstream_fixture() {
    let fixture: Value = serde_json::from_str(include_str!("fixtures/catalog-refs-fixture.json")).unwrap();
    let registry = plain_registry();
    let direct_album = album("ignored", "Album", Some(reference("album", "album-id")));
    let direct_song = song_with(direct_album.clone(), json!([]));
    let fallback_album = album("legacy-album", "Album", None);
    let fallback_song = song_with(fallback_album.clone(), json!([]));
    let wrong_provider = album("x", "Album", Some(json!({"providerId":"other","kind":"album","id":"album-id"})));
    let can_resolve = json!({
        "noRequested": can_resolve_song_catalog_ref(&registry, &direct_song, "album", None),
        "local": can_resolve_song_catalog_ref(&registry, &json!({"sourceRef":{"kind":"local"},"album":direct_album}), "album", Some(&direct_album)),
        "direct": can_resolve_song_catalog_ref(&registry, &direct_song, "album", Some(&direct_album)),
        "fallbackId": can_resolve_song_catalog_ref(&registry, &fallback_song, "album", Some(&fallback_album)),
        "fallbackEmptyId": can_resolve_song_catalog_ref(&registry, &song_with(Value::Null, json!([])), "album", Some(&album("", "Album", None))),
        "wrongProvider": can_resolve_song_catalog_ref(&registry, &direct_song, "album", Some(&wrong_provider)),
    });
    assert_eq!(can_resolve, fixture["canResolve"]);
    let direct_resolve = json!({
        "album": resolve_song_catalog_ref(&registry, &direct_song, "album", Some(&direct_album)).await.unwrap(),
        "fallbackAlbum": resolve_song_catalog_ref(&registry, &fallback_song, "album", Some(&fallback_album)).await.unwrap(),
        "emptyFallback": resolve_song_catalog_ref(&registry, &song_with(Value::Null, json!([])), "album", Some(&album("", "Album", None))).await.unwrap(),
        "missingRequested": resolve_song_catalog_ref(&registry, &direct_song, "album", None).await.unwrap(),
    });
    assert_eq!(direct_resolve, fixture["directResolve"]);

    let mut registry = OnlineMusicProviderRegistry::default();
    let mut registration = ProviderRegistration::new("fixture");
    registration.can_resolve_song_catalog_refs = Some(Arc::new(|_| json!(true)));
    registration.resolve_song_catalog_refs = Some(Arc::new(|song| {
        Box::pin(async move {
            let mut resolved = song;
            resolved["album"] =
                album("resolved-album", "Resolved Album", Some(reference("album", "resolved-album-id")));
            resolved["artists"] = json!([
                artist("ra1", " FIRST ", Some(reference("artist", "resolved-first"))),
                artist("other-id", "Second", Some(reference("artist", "resolved-second"))),
                artist("new", "Collaborator", Some(reference("artist", "collaborator"))),
                artist("empty", "", Some(reference("artist", "empty-name"))),
                artist("bad", "Wrong Provider", Some(json!({"providerId":"other","kind":"artist","id":"bad"}))),
            ]);
            Ok(resolved)
        })
    }));
    registry.register(registration);
    let resolving_song =
        song_with(album("old", "Old Album", None), json!([artist("a1", "First", None), artist("a2", "Second", None)]));
    let artist0 = resolving_song["artists"][0].clone();
    let artist1 = resolving_song["artists"][1].clone();
    let album_request = resolving_song["album"].clone();
    let mut resolving = json!({
        "canResolve": can_resolve_song_catalog_ref(&registry, &resolving_song, "artist", Some(&artist0)),
        "album": resolve_song_catalog_ref(&registry, &resolving_song, "album", Some(&album_request)).await.unwrap(),
        "artistByName": resolve_song_catalog_ref(&registry, &resolving_song, "artist", Some(&artist0)).await.unwrap(),
        "artistById": resolve_song_catalog_ref(&registry, &resolving_song, "artist", Some(&artist1)).await.unwrap(),
        "set": resolve_song_catalog_ref_set(&registry, &resolving_song, true, true).await.unwrap(),
        "artistsOnly": resolve_song_catalog_ref_set(&registry, &resolving_song, false, true).await.unwrap(),
        "noneKinds": resolve_song_catalog_ref_set(&registry, &resolving_song, false, false).await.unwrap(),
    });
    insert_present(
        &mut resolving,
        "collectionArtistWithRef",
        resolve_collection_artist_catalog_id(
            &registry,
            "fixture",
            &artist("stand-in", "A", Some(reference("artist", "catalog-id"))),
        ),
    );
    insert_present(
        &mut resolving,
        "collectionArtistNoRef",
        resolve_collection_artist_catalog_id(&registry, "fixture", &artist("raw-id", "A", None)),
    );
    assert_eq!(resolving, fixture["resolving"]);

    for null_resolver in [true, false] {
        let mut registry = OnlineMusicProviderRegistry::default();
        let mut registration = ProviderRegistration::new("fixture");
        if null_resolver {
            registration.resolve_song_catalog_refs = Some(Arc::new(|_| Box::pin(async { Ok(Value::Null) })));
        }
        registry.register(registration);
        let set_song = song_with(
            fallback_album.clone(),
            json!([artist("a1", "One", None), artist("a1", "Duplicate", None), artist("", "Empty", None)]),
        );
        let mut actual = json!({
            "set": resolve_song_catalog_ref_set(&registry, &set_song, true, true).await.unwrap(),
        });
        insert_present(
            &mut actual,
            "collectionNumeric",
            resolve_collection_artist_catalog_id(&registry, "fixture", &artist(42, "A", None)),
        );
        insert_present(
            &mut actual,
            "collectionZero",
            resolve_collection_artist_catalog_id(&registry, "fixture", &artist(0, "A", None)),
        );
        insert_present(
            &mut actual,
            "collectionStringZero",
            resolve_collection_artist_catalog_id(&registry, "fixture", &artist("0", "A", None)),
        );
        insert_present(
            &mut actual,
            "collectionEmpty",
            resolve_collection_artist_catalog_id(&registry, "fixture", &artist("", "A", None)),
        );
        assert_eq!(actual, fixture[if null_resolver { "nullResolver" } else { "noResolver" }]);
    }
}
