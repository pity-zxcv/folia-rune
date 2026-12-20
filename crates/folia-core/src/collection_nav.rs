//! The collection navigation stack's pure rules — upstream
//! `library/core/collection/collectionNavigation.ts` and
//! `collectionIdentity.ts` verbatim.
//!
//! Only adjacent round-trips collapse (album ↔ artist back-and-forth reads
//! as a back, not another layer); the stack may hold duplicate collections
//! otherwise and depth is unbounded — upstream's deliberate answer to losing
//! middle layers on long chains.

/// A collection's stable identity fields (upstream
/// `LibraryCollectionIdentity`). Online collections carry the provider:
/// playlist ids collide across providers.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct CollectionIdentity {
    pub source: String,
    pub provider_id: Option<String>,
    pub kind: String,
    pub id: String,
    /// The descriptor's display name — the crumb projection passes it
    /// through verbatim (empty when the descriptor has none).
    #[serde(default)]
    pub name: String,
}

/// Upstream `collectionKey`: `source:type:id`, online
/// `online:providerId:type:id`.
pub fn collection_key(collection: &CollectionIdentity) -> String {
    if collection.source == "online" {
        return format!(
            "online:{}:{}:{}",
            collection.provider_id.clone().unwrap_or_default(),
            collection.kind,
            collection.id
        );
    }
    format!("{}:{}:{}", collection.source, collection.kind, collection.id)
}

/// A navigation snapshot: where the root was opened from plus the stack.
/// Descriptors are identities here — the port resolves display data when
/// rendering, upstream carries the full descriptor for the same reason
/// (display is a projection either way).
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct CollectionNavigationSnapshot {
    pub origin: String,
    pub stack: Vec<CollectionIdentity>,
}

/// Upstream `CollectionPushDecision`.
#[derive(Debug, Clone, PartialEq)]
pub enum CollectionPushDecision {
    Push(CollectionNavigationSnapshot),
    Back(CollectionNavigationSnapshot),
    Noop,
}

/// Upstream `resolveCollectionPush` verbatim: same as the top → noop, same
/// as the second-from-top → back (pop one), otherwise push.
pub fn resolve_collection_push(
    snapshot: Option<&CollectionNavigationSnapshot>,
    collection: &CollectionIdentity,
) -> CollectionPushDecision {
    let Some(snapshot) = snapshot else { return CollectionPushDecision::Noop };
    if snapshot.stack.is_empty() {
        return CollectionPushDecision::Noop;
    }
    let key = collection_key(collection);
    let depth = snapshot.stack.len();
    if collection_key(&snapshot.stack[depth - 1]) == key {
        return CollectionPushDecision::Noop;
    }
    if depth >= 2 && collection_key(&snapshot.stack[depth - 2]) == key {
        let mut stack = snapshot.stack.clone();
        stack.pop();
        return CollectionPushDecision::Back(CollectionNavigationSnapshot { origin: snapshot.origin.clone(), stack });
    }
    let mut stack = snapshot.stack.clone();
    stack.push(collection.clone());
    CollectionPushDecision::Push(CollectionNavigationSnapshot { origin: snapshot.origin.clone(), stack })
}

/// Upstream `resolveCollectionPopTo`: the stack after a breadcrumb jump to
/// `depth` retained layers (0 closes it entirely — the None inside Some).
/// Outer None means "not a valid jump, do nothing" (undefined upstream).
pub fn resolve_collection_pop_to(
    snapshot: Option<&CollectionNavigationSnapshot>,
    depth: i64,
) -> Option<Option<CollectionNavigationSnapshot>> {
    let snapshot = snapshot?;
    if depth < 0 || depth >= snapshot.stack.len() as i64 {
        return None;
    }
    if depth == 0 {
        return Some(None);
    }
    Some(Some(CollectionNavigationSnapshot {
        origin: snapshot.origin.clone(),
        stack: snapshot.stack[..depth as usize].to_vec(),
    }))
}

/// One breadcrumb entry (upstream `LibraryNavigationCrumb`).
#[derive(Debug, Clone, PartialEq, serde::Serialize)]
pub struct NavigationCrumb {
    pub key: String,
    pub name: String,
    pub kind: String,
}

/// Upstream `projectNavigationTrail`: bottom-up, duplicates each get their
/// own entry; names are the suite's problem, empty here.
pub fn project_navigation_trail(snapshot: Option<&CollectionNavigationSnapshot>) -> Vec<NavigationCrumb> {
    snapshot
        .map(|snapshot| {
            snapshot
                .stack
                .iter()
                .map(|collection| NavigationCrumb {
                    key: collection_key(collection),
                    name: collection.name.clone(),
                    kind: collection.kind.clone(),
                })
                .collect()
        })
        .unwrap_or_default()
}

/// Upstream `isSameCollectionPath`: both empty, or same origin, same depth,
/// per-layer keys equal.
pub fn is_same_collection_path(
    a: Option<&CollectionNavigationSnapshot>,
    b: Option<&CollectionNavigationSnapshot>,
) -> bool {
    let a_empty = a.map(|a| a.stack.is_empty()).unwrap_or(true);
    let b_empty = b.map(|b| b.stack.is_empty()).unwrap_or(true);
    if a_empty || b_empty {
        return a_empty && b_empty;
    }
    let (a, b) = (a.unwrap(), b.unwrap());
    a.origin == b.origin
        && a.stack.len() == b.stack.len()
        && a.stack.iter().zip(b.stack.iter()).all(|(left, right)| collection_key(left) == collection_key(right))
}

/// Upstream `isSameCollectionVisit`: same origin and same root, any depth.
pub fn is_same_collection_visit(
    a: Option<&CollectionNavigationSnapshot>,
    b: Option<&CollectionNavigationSnapshot>,
) -> bool {
    match (a, b) {
        (Some(a), Some(b)) => {
            !a.stack.is_empty()
                && !b.stack.is_empty()
                && a.origin == b.origin
                && collection_key(&a.stack[0]) == collection_key(&b.stack[0])
        }
        _ => false,
    }
}

/// Upstream `isCollectionPop` (useCollectionNavigationStore): `to` is `from`
/// minus some layers — closed entirely, or same origin, shallower, every
/// retained layer the original one.
pub fn is_collection_pop(
    from: Option<&CollectionNavigationSnapshot>,
    to: Option<&CollectionNavigationSnapshot>,
) -> bool {
    let Some(from) = from else { return false };
    if from.stack.is_empty() {
        return false;
    }
    let Some(to) = to else { return true };
    to.origin == from.origin
        && to.stack.len() < from.stack.len()
        && to
            .stack
            .iter()
            .enumerate()
            .all(|(index, collection)| collection_key(collection) == collection_key(&from.stack[index]))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn coll(source: &str, kind: &str, id: &str) -> CollectionIdentity {
        CollectionIdentity {
            source: source.to_string(),
            provider_id: None,
            kind: kind.to_string(),
            id: id.to_string(),
            name: String::new(),
        }
    }

    fn snap(origin: &str, stack: Vec<CollectionIdentity>) -> CollectionNavigationSnapshot {
        CollectionNavigationSnapshot { origin: origin.to_string(), stack }
    }

    #[test]
    fn key_verbatim() {
        assert_eq!(collection_key(&coll("local", "album", "42")), "local:album:42");
        let online = CollectionIdentity {
            source: "online".to_string(),
            provider_id: Some("netease".to_string()),
            kind: "playlist".to_string(),
            id: "7".to_string(),
            name: String::new(),
        };
        assert_eq!(collection_key(&online), "online:netease:playlist:7");
    }

    #[test]
    fn push_rules() {
        let a = coll("local", "album", "1");
        let b = coll("local", "artist", "2");
        let base = snap("home", vec![a.clone()]);
        // Same as the top: noop.
        assert_eq!(resolve_collection_push(Some(&base), &a), CollectionPushDecision::Noop);
        // Empty/no snapshot: noop.
        assert_eq!(resolve_collection_push(None, &b), CollectionPushDecision::Noop);
        // New: push.
        match resolve_collection_push(Some(&base), &b) {
            CollectionPushDecision::Push(snapshot) => assert_eq!(snapshot.stack.len(), 2),
            other => panic!("expected push, got {other:?}"),
        }
        // Adjacent round-trip: back.
        let deep = snap("home", vec![a.clone(), b.clone()]);
        match resolve_collection_push(Some(&deep), &a) {
            CollectionPushDecision::Back(to) => assert_eq!(to.stack.len(), 1),
            other => panic!("expected back, got {other:?}"),
        }
        // Non-adjacent repeat still pushes (A B C then A again).
        let c = coll("local", "album", "3");
        let chain = snap("home", vec![a.clone(), b.clone(), c.clone()]);
        match resolve_collection_push(Some(&chain), &a) {
            CollectionPushDecision::Push(snapshot) => assert_eq!(snapshot.stack.len(), 4),
            other => panic!("expected push, got {other:?}"),
        }
    }

    #[test]
    fn pop_to_rules() {
        let snap3 =
            snap("home", vec![coll("local", "album", "1"), coll("local", "artist", "2"), coll("local", "album", "3")]);
        assert_eq!(resolve_collection_pop_to(Some(&snap3), 0), Some(None));
        let jumped = resolve_collection_pop_to(Some(&snap3), 2).unwrap().unwrap();
        assert_eq!(jumped.stack.len(), 2);
        // Equal-or-deeper and out-of-range depths are undefined upstream.
        assert_eq!(resolve_collection_pop_to(Some(&snap3), 3), None);
        assert_eq!(resolve_collection_pop_to(Some(&snap3), -1), None);
    }

    #[test]
    fn path_and_visit() {
        let x = snap("home", vec![coll("local", "album", "1")]);
        let y = snap("home", vec![coll("local", "album", "1")]);
        let z = snap("search", vec![coll("local", "album", "1")]);
        assert!(is_same_collection_path(Some(&x), Some(&y)));
        assert!(!is_same_collection_path(Some(&x), Some(&z)));
        assert!(is_same_collection_path(None, None));
        assert!(!is_same_collection_path(Some(&x), None));
        assert!(is_same_collection_visit(Some(&x), Some(&z)) == false);
        let deeper = snap("home", vec![coll("local", "album", "1"), coll("local", "artist", "2")]);
        assert!(is_same_collection_visit(Some(&x), Some(&deeper)));
        assert!(!is_same_collection_path(Some(&x), Some(&deeper)));
    }

    #[test]
    fn pop_detection() {
        let deep = snap("home", vec![coll("local", "album", "1"), coll("local", "artist", "2")]);
        let shallow = snap("home", vec![coll("local", "album", "1")]);
        assert!(is_collection_pop(Some(&deep), Some(&shallow)));
        assert!(is_collection_pop(Some(&deep), None));
        assert!(!is_collection_pop(Some(&shallow), Some(&deep)));
        assert!(!is_collection_pop(None, Some(&shallow)));
        let other = snap("search", vec![coll("local", "album", "1")]);
        assert!(!is_collection_pop(Some(&deep), Some(&other)));
    }
}
