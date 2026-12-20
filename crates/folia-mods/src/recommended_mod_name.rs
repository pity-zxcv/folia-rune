use serde_json::Value;

pub fn recommended_mod_name(catalog: Option<&Value>, awesome: &str) -> Option<String> {
    catalog?
        .get("awesome")
        .and_then(Value::as_array)?
        .iter()
        .find(|entry| entry.get("id").and_then(Value::as_str) == Some(awesome))?
        .get("name")
        .and_then(Value::as_str)
        .map(str::to_owned)
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RecommendedModNameStart {
    pub generation: u64,
    pub name: Option<String>,
    pub should_subscribe: bool,
    pub should_load: bool,
}

#[derive(Default)]
pub struct RecommendedModNameController {
    generation: u64,
    active_generation: u64,
    pub name: Option<String>,
    attached: bool,
}

impl RecommendedModNameController {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn apply_awesome(
        &mut self,
        awesome: Option<&str>,
        catalog: Option<&Value>,
        loading: bool,
    ) -> Option<RecommendedModNameStart> {
        self.generation += 1;
        self.active_generation = self.generation;
        self.name = None;
        self.attached = false;
        let awesome = awesome.filter(|awesome| !awesome.is_empty())?;
        self.attached = true;
        let name = recommended_mod_name(catalog, awesome);
        self.name = name.clone();
        Some(RecommendedModNameStart {
            generation: self.generation,
            name,
            should_subscribe: true,
            should_load: catalog.is_none() && !loading,
        })
    }

    pub fn catalog_changed(&mut self, awesome: &str, catalog: Option<&Value>) -> Option<String> {
        if !self.attached {
            return self.name.clone();
        }
        self.name = recommended_mod_name(catalog, awesome);
        self.name.clone()
    }

    pub fn cancel(&mut self, generation: u64) -> bool {
        if generation != self.active_generation {
            return false;
        }
        self.attached = false;
        true
    }
}
