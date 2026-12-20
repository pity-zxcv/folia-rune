// Scoped Folium dependency resolution: failures stay inside the dependency subgraph that caused them.

use std::collections::BTreeMap;

use crate::manifest::{Manifest, parse_dependency, satisfies_range};

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct LoadPlan {
    /// Loadable mod ids, dependencies before dependents.
    pub order: Vec<String>,
    /// Failure messages by the mod that cannot load. Unrelated mods are not poisoned by a broken subgraph.
    pub failures: BTreeMap<String, Vec<String>>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum VisitState {
    Visiting,
    Ok,
    Failed,
}

/// Resolves `roots` (or the whole map) in dependency-first order. `is_enabled` models the original rule that
/// a mod may not resolve through dependency code the user has not enabled.
pub fn resolve_load_plan<F>(
    manifests: &BTreeMap<String, Manifest>,
    roots: Option<&[String]>,
    source: &str,
    is_enabled: F,
) -> LoadPlan
where
    F: Fn(&str) -> bool,
{
    let mut plan = LoadPlan::default();
    let mut states: BTreeMap<String, VisitState> = BTreeMap::new();
    let root_manifests: Vec<&Manifest> = match roots {
        Some(roots) => roots.iter().filter_map(|id| manifests.get(id)).collect(),
        None => manifests.values().collect(),
    };
    for manifest in root_manifests {
        visit(manifest, manifests, source, &is_enabled, &mut states, &mut plan);
    }
    plan
}

fn visit<F>(
    manifest: &Manifest,
    manifests: &BTreeMap<String, Manifest>,
    source: &str,
    is_enabled: &F,
    states: &mut BTreeMap<String, VisitState>,
    plan: &mut LoadPlan,
) -> bool
where
    F: Fn(&str) -> bool,
{
    match states.get(&manifest.id) {
        Some(VisitState::Ok) => return true,
        Some(VisitState::Failed) => return false,
        Some(VisitState::Visiting) => {
            add_failure(
                plan,
                &manifest.id,
                format!("dependency cycle detected involving \"{}\" in {source}", manifest.id),
            );
            states.insert(manifest.id.clone(), VisitState::Failed);
            return false;
        }
        None => {}
    }
    states.insert(manifest.id.clone(), VisitState::Visiting);
    let mut resolved = true;
    for dependency in &manifest.depends {
        let parsed = match parse_dependency(dependency) {
            Ok(parsed) => parsed,
            Err(error) => {
                add_failure(plan, &manifest.id, error);
                resolved = false;
                continue;
            }
        };
        let Some(target) = manifests.get(&parsed.id) else {
            add_failure(
                plan,
                &manifest.id,
                format!("missing dependency \"{}\" required by \"{}\" in {source}", parsed.id, manifest.id),
            );
            resolved = false;
            continue;
        };
        if !satisfies_range(&target.version, parsed.range.as_deref()) {
            add_failure(
                plan,
                &manifest.id,
                format!(
                    "dependency \"{}\" requires \"{}@{}\" but version {} is installed in {source}",
                    manifest.id,
                    parsed.id,
                    parsed.range.as_deref().unwrap_or("*"),
                    target.version
                ),
            );
            resolved = false;
            continue;
        }
        if !is_enabled(&parsed.id) {
            add_failure(
                plan,
                &manifest.id,
                format!("dependency \"{}\" required by \"{}\" is not enabled in {source}", parsed.id, manifest.id),
            );
            resolved = false;
            continue;
        }
        if !visit(target, manifests, source, is_enabled, states, plan) {
            add_failure(
                plan,
                &manifest.id,
                format!("dependency \"{}\" required by \"{}\" failed to resolve in {source}", parsed.id, manifest.id),
            );
            resolved = false;
        }
    }
    if !resolved {
        states.insert(manifest.id.clone(), VisitState::Failed);
        return false;
    }
    states.insert(manifest.id.clone(), VisitState::Ok);
    plan.order.push(manifest.id.clone());
    true
}

fn add_failure(plan: &mut LoadPlan, mod_id: &str, message: String) {
    let messages = plan.failures.entry(mod_id.to_owned()).or_default();
    if !messages.contains(&message) {
        messages.push(message);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn manifest(id: &str, version: &str, depends: &[&str]) -> Manifest {
        Manifest {
            folium: 1,
            id: id.to_owned(),
            name: id.to_owned(),
            version: version.to_owned(),
            client: Some("client.mjs".to_owned()),
            depends: depends.iter().map(|dependency| (*dependency).to_owned()).collect(),
            ..Manifest::default()
        }
    }

    #[test]
    fn orders_dependencies_before_dependents() {
        let manifests = BTreeMap::from([
            ("base".to_owned(), manifest("base", "1.2.0", &[])),
            ("feature".to_owned(), manifest("feature", "1.0.0", &["base@^1.0.0"])),
        ]);
        let plan = resolve_load_plan(&manifests, None, "test", |_| true);
        assert_eq!(plan.order, vec!["base", "feature"]);
        assert!(plan.failures.is_empty());
    }

    #[test]
    fn missing_and_version_failures_stay_in_their_subgraph() {
        let manifests = BTreeMap::from([
            ("ok".to_owned(), manifest("ok", "1.0.0", &[])),
            ("base".to_owned(), manifest("base", "1.0.0", &[])),
            ("bad-version".to_owned(), manifest("bad-version", "1.0.0", &["base@^2.0.0"])),
            ("missing".to_owned(), manifest("missing", "1.0.0", &["absent"])),
        ]);
        let plan = resolve_load_plan(&manifests, None, "test", |_| true);
        assert_eq!(plan.order, vec!["base", "ok"]);
        assert!(plan.failures.contains_key("bad-version"));
        assert!(plan.failures.contains_key("missing"));
        assert!(!plan.failures.contains_key("ok"));
    }

    #[test]
    fn disabled_dependencies_do_not_resolve() {
        let manifests = BTreeMap::from([
            ("base".to_owned(), manifest("base", "1.0.0", &[])),
            ("feature".to_owned(), manifest("feature", "1.0.0", &["base"])),
        ]);
        let plan = resolve_load_plan(&manifests, Some(&["feature".to_owned()]), "test", |id| id != "base");
        assert!(plan.order.is_empty());
        assert!(plan.failures["feature"].iter().any(|message| message.contains("not enabled")));
    }

    #[test]
    fn cycles_fail_without_recursing_forever() {
        let manifests = BTreeMap::from([
            ("a".to_owned(), manifest("a", "1.0.0", &["b"])),
            ("b".to_owned(), manifest("b", "1.0.0", &["a"])),
        ]);
        let plan = resolve_load_plan(&manifests, None, "test", |_| true);
        assert!(plan.order.is_empty());
        assert!(
            plan.failures
                .values()
                .flatten()
                .any(|message| message.contains("cycle") || message.contains("failed to resolve"))
        );
    }
}
