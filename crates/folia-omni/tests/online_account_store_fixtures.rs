use folia_omni::{
    OnlineProviderAccountPatch, OnlineProviderAccountStore, reconcile_provider_collections,
    resolve_effective_provider_id,
};
use serde_json::{Value, json};
use std::rc::Rc;

fn collection(id: &str, kind: &str) -> Rc<Value> {
    Rc::new(json!({"providerId":"p","id":id,"type":kind,"name":format!("name-{id}")}))
}

fn collection_one(cover_size: i64) -> Rc<Value> {
    Rc::new(
        json!({"providerId":"p","id":"1","type":"playlist","name":"name-1","cover":{"url":"u","size":cover_size},"count":2}),
    )
}

fn collections(items: Vec<Rc<Value>>) -> Rc<Vec<Rc<Value>>> {
    Rc::new(items)
}

#[test]
fn online_account_store_matches_upstream_fixture() {
    let fixture: Value = serde_json::from_str(include_str!("fixtures/online-account-store-fixture.json")).unwrap();
    let effective = vec![
        resolve_effective_provider_id("a", &["a", "b"], "a"),
        resolve_effective_provider_id("a", &["b", "c"], "b"),
        resolve_effective_provider_id("a", &["b", "c"], "x"),
        resolve_effective_provider_id("", &[], ""),
        resolve_effective_provider_id("x", &[], ""),
    ];

    let one = collection_one(1);
    let two = Rc::new(json!({"providerId":"p","id":"2","type":"cloud","name":"name-2"}));
    let rank = collection("r", "listening_rank");
    let equal_one = collection_one(1);
    let changed_one = collection_one(2);
    let reconciled = reconcile_provider_collections(
        &collections(vec![one.clone(), two.clone()]),
        vec![equal_one.clone(), two.clone()],
    );
    let prev = collections(vec![one.clone(), two.clone()]);
    let reordered =
        reconcile_provider_collections(&collections(vec![one.clone(), two.clone()]), vec![two.clone(), one.clone()]);
    let rank_reconciled =
        reconcile_provider_collections(&collections(vec![rank]), vec![collection("r", "listening_rank")]);
    let reconcile = json!({
        "firstPreserved": Rc::ptr_eq(&reconciled[0], &one),
        "secondPreserved": Rc::ptr_eq(&reconciled[1], &two),
        "exactArrayReference": Rc::ptr_eq(&reconcile_provider_collections(&prev, vec![one.clone(), two.clone()]), &prev),
        "equalCopyArrayReference": Rc::ptr_eq(&reconcile_provider_collections(&prev, vec![equal_one, two.clone()]), &prev),
        "changedFirstPreserved": Rc::ptr_eq(&reconcile_provider_collections(&collections(vec![one.clone(), two.clone()]), vec![changed_one.clone(), two.clone()])[0], &one),
        "changedFirstNew": Rc::ptr_eq(&reconcile_provider_collections(&collections(vec![one.clone(), two.clone()]), vec![changed_one.clone(), two.clone()])[0], &changed_one),
        "reorderedIdentity": reordered.iter().map(|x| x.get("id").cloned().unwrap()).collect::<Vec<_>>(),
        "rankKeys": rank_reconciled.iter().map(|x| x.get("type").cloned().unwrap()).collect::<Vec<_>>(),
    });

    let mut store = OnlineProviderAccountStore::default();
    store.update_account(
        "p",
        OnlineProviderAccountPatch {
            status: Some("authenticated".to_owned()),
            user: Some(json!({"id":"u"})),
            collections: Some(vec![
                collection("a", "playlist"),
                collection("cloud", "cloud"),
                collection("b", "playlist"),
                collection("rank", "listening_rank"),
            ]),
            ..Default::default()
        },
    );
    let store_first_collections: Vec<String> = store.accounts["p"]
        .collections
        .iter()
        .map(|x| {
            format!(
                "{}:{}",
                x.get("type").and_then(Value::as_str).unwrap(),
                x.get("id").and_then(Value::as_str).unwrap()
            )
        })
        .collect();
    let previous_collections = store.accounts["p"].collections.clone();
    store.update_account(
        "p",
        OnlineProviderAccountPatch {
            freshness: Some("refreshing".to_owned()),
            error: Some(None),
            ..Default::default()
        },
    );
    let patch_without = Rc::ptr_eq(&store.accounts["p"].collections, &previous_collections);
    let equivalent: Vec<Rc<Value>> = previous_collections.iter().map(|value| Rc::new((**value).clone())).collect();
    store.update_account("p", OnlineProviderAccountPatch { collections: Some(equivalent), ..Default::default() });
    let equivalent_array = Rc::ptr_eq(&store.accounts["p"].collections, &previous_collections);
    let equivalent_items: Vec<bool> = store.accounts["p"]
        .collections
        .iter()
        .zip(previous_collections.iter())
        .map(|(a, b)| Rc::ptr_eq(a, b))
        .collect();
    let account_after = store.account_json("p").unwrap();
    store.clear_account("p", Some("auth-required".to_owned()));
    let cleared = store.account_json("p").unwrap();
    store.clear_account("missing", None);
    let missing = store.account_json("missing").unwrap();

    let output = json!({
        "effective": effective,
        "reconcile": reconcile,
        "storeFirstCollections": store_first_collections,
        "patchWithoutCollectionsPreservesArray": patch_without,
        "equivalentCollectionsPreserveArray": equivalent_array,
        "equivalentItemsPreserved": equivalent_items,
        "accountAfterEquivalent": account_after,
        "cleared": cleared,
        "missingAfterClear": missing,
    });
    assert_eq!(output, fixture);
}
