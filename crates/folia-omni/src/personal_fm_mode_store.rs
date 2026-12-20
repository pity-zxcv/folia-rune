use crate::{
    DEFAULT_PERSONAL_FM_CATALOG, DEFAULT_PERSONAL_FM_SELECTION, PersonalFmCatalog, PersonalFmRequestOptions,
    PersonalFmSelection, is_default_personal_fm_selection, normalize_personal_fm_selection,
    to_personal_fm_request_options,
};
use serde_json::{Map, Value, json};
use std::collections::HashMap;
use std::sync::{Arc, LazyLock};

pub const STORAGE_KEY: &str = "folia.personalFm.selection";
pub const PROVIDERS_KEY: &str = "folia.personalFm.providerSelections";

pub type PersonalFmCatalogRef = Arc<PersonalFmCatalog>;
type ReadStorage = dyn Fn(&str, &str) -> String + Send + Sync;
type WriteStorage = dyn Fn(&str, &str) + Send + Sync;

static DEFAULT_PERSONAL_FM_CATALOG_REF: LazyLock<PersonalFmCatalogRef> =
    LazyLock::new(|| Arc::new(DEFAULT_PERSONAL_FM_CATALOG.clone()));

pub fn default_personal_fm_catalog_ref() -> PersonalFmCatalogRef {
    DEFAULT_PERSONAL_FM_CATALOG_REF.clone()
}

fn selection_json(selection: &PersonalFmSelection) -> Value {
    json!({"mode":selection.mode,"scene":selection.scene})
}

fn selection_of(value: &Value) -> Option<PersonalFmSelection> {
    Some(PersonalFmSelection {
        mode: value.get("mode")?.as_str()?.to_owned(),
        scene: value.get("scene").and_then(Value::as_str).map(str::to_owned),
    })
}

fn provider_selection_is_valid(value: &Value) -> bool {
    let Some(object) = value.as_object() else { return false };
    let mode_ok = object
        .get("mode")
        .and_then(Value::as_str)
        .is_some_and(|mode| matches!(mode, "DEFAULT" | "FAMILIAR" | "EXPLORE" | "SCENE_RCMD" | "PUZZLE_MODE_RCMD"));
    let scene_ok = object.get("scene").is_some_and(|scene| scene.is_null() || scene.is_string());
    mode_ok && scene_ok
}

#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize)]
pub struct ActivePersonalFmStation {
    pub id: String,
    pub selection: PersonalFmSelection,
}

/// In-memory Personal FM mode store. Storage is injected; upstream catches storage exceptions at its host boundary.
pub struct PersonalFmModeStore {
    pub selection: PersonalFmSelection,
    pub provider_selections: Map<String, Value>,
    pub catalogs: HashMap<String, PersonalFmCatalogRef>,
    pub stations: HashMap<String, ActivePersonalFmStation>,
    pub station_catalogs: HashMap<String, HashMap<String, PersonalFmCatalogRef>>,
    pub fm_runs: HashMap<String, u64>,
    read_storage: Arc<ReadStorage>,
    write_storage: Arc<WriteStorage>,
}

impl PersonalFmModeStore {
    pub fn new(read_storage: Arc<ReadStorage>, write_storage: Arc<WriteStorage>) -> Self {
        let read = |key: &str, fallback: &str| read_storage(key, fallback);
        let selection = serde_json::from_str::<Value>(&read(STORAGE_KEY, "null"))
            .ok()
            .map(|raw| normalize_personal_fm_selection(&raw, &DEFAULT_PERSONAL_FM_CATALOG))
            .unwrap_or_else(|| DEFAULT_PERSONAL_FM_SELECTION.clone());
        let mut provider_selections = Map::new();
        if let Ok(Value::Object(raw)) = serde_json::from_str::<Value>(&read(PROVIDERS_KEY, "{}")) {
            for (id, value) in raw {
                if id.len() < 100 && provider_selection_is_valid(&value) {
                    provider_selections.insert(id, value);
                }
            }
        }
        Self {
            selection,
            provider_selections,
            catalogs: HashMap::new(),
            stations: HashMap::new(),
            station_catalogs: HashMap::new(),
            fm_runs: HashMap::new(),
            read_storage,
            write_storage,
        }
    }

    fn persist(&self, key: &str, value: &Value) {
        if let Ok(text) = serde_json::to_string(value) {
            (self.write_storage)(key, &text);
        }
    }

    pub fn select_station_catalog(&self, provider_id: &str, station: &str) -> Option<PersonalFmCatalogRef> {
        self.station_catalogs.get(provider_id)?.get(station).cloned()
    }

    pub fn select_fm_run(&self, provider_id: &str) -> u64 {
        self.fm_runs.get(provider_id).copied().unwrap_or(0)
    }

    fn select_catalog_for_selection(&self, provider_id: &str, station: Option<&str>) -> Option<PersonalFmCatalogRef> {
        station.and_then(|station| self.select_station_catalog(provider_id, station))
    }

    fn normalize_with_optional_catalog(
        &self,
        selection: &Value,
        catalog: Option<&PersonalFmCatalog>,
    ) -> PersonalFmSelection {
        normalize_personal_fm_selection(selection, catalog.unwrap_or(&DEFAULT_PERSONAL_FM_CATALOG))
    }

    pub fn start_station(&mut self, provider_id: &str, station: &str, selection: &Value) -> PersonalFmSelection {
        let catalog = self.select_catalog_for_selection(provider_id, Some(station));
        let normalized = self.normalize_with_optional_catalog(selection, catalog.as_deref());
        self.stations.insert(
            provider_id.to_owned(),
            ActivePersonalFmStation { id: station.to_owned(), selection: normalized.clone() },
        );
        self.fm_runs.insert(provider_id.to_owned(), self.select_fm_run(provider_id) + 1);
        normalized
    }

    pub fn end_station(&mut self, provider_id: &str) {
        self.stations.remove(provider_id);
        self.fm_runs.insert(provider_id.to_owned(), self.select_fm_run(provider_id) + 1);
    }

    pub fn reset_station_selections(&mut self) {
        if self.stations.values().all(|station| is_default_personal_fm_selection(&station.selection)) {
            return;
        }
        for station in self.stations.values_mut() {
            station.selection = DEFAULT_PERSONAL_FM_SELECTION.clone();
        }
    }

    pub fn set_station_selection(&mut self, provider_id: &str, selection: &Value) -> PersonalFmSelection {
        let Some(active) = self.stations.get(provider_id).cloned() else {
            return DEFAULT_PERSONAL_FM_SELECTION.clone();
        };
        let catalog = self.select_station_catalog(provider_id, &active.id);
        let normalized = self.normalize_with_optional_catalog(selection, catalog.as_deref());
        self.stations
            .insert(provider_id.to_owned(), ActivePersonalFmStation { id: active.id, selection: normalized.clone() });
        normalized
    }

    pub fn set_station_catalog(&mut self, provider_id: &str, station: &str, catalog: PersonalFmCatalogRef) {
        if self
            .station_catalogs
            .get(provider_id)
            .and_then(|known| known.get(station))
            .is_some_and(|known| Arc::ptr_eq(known, &catalog))
        {
            return;
        }
        if let Some(active) = self.stations.get_mut(provider_id).filter(|active| active.id == station) {
            active.selection = normalize_personal_fm_selection(&selection_json(&active.selection), &catalog);
        }
        self.station_catalogs.entry(provider_id.to_owned()).or_default().insert(station.to_owned(), catalog);
    }

    pub fn set_selection(&mut self, selection: &Value) -> PersonalFmSelection {
        let normalized = normalize_personal_fm_selection(selection, &DEFAULT_PERSONAL_FM_CATALOG);
        self.selection = normalized.clone();
        self.persist(STORAGE_KEY, &selection_json(&normalized));
        normalized
    }

    pub fn select_provider_personal_fm(&self, provider_id: &str) -> PersonalFmSelection {
        if self
            .catalogs
            .get(provider_id)
            .is_some_and(|catalog| Arc::ptr_eq(catalog, &default_personal_fm_catalog_ref()))
        {
            return self.selection.clone();
        }
        self.provider_selections
            .get(provider_id)
            .and_then(selection_of)
            .unwrap_or_else(|| DEFAULT_PERSONAL_FM_SELECTION.clone())
    }

    pub fn set_provider_selection(&mut self, provider_id: &str, selection: &Value) -> PersonalFmSelection {
        let Some(catalog) = self.catalogs.get(provider_id).cloned() else {
            return self.select_provider_personal_fm(provider_id);
        };
        if Arc::ptr_eq(&catalog, &default_personal_fm_catalog_ref()) {
            return self.set_selection(selection);
        }
        let normalized = normalize_personal_fm_selection(selection, &catalog);
        self.provider_selections.insert(provider_id.to_owned(), selection_json(&normalized));
        self.persist(PROVIDERS_KEY, &Value::Object(self.provider_selections.clone()));
        normalized
    }

    pub fn set_catalog(&mut self, provider_id: &str, catalog: PersonalFmCatalogRef) {
        if self.catalogs.get(provider_id).is_some_and(|known| Arc::ptr_eq(known, &catalog)) {
            return;
        }
        let previous = self.provider_selections.get(provider_id).and_then(selection_of);
        if let Some(previous) = previous {
            let normalized = normalize_personal_fm_selection(&selection_json(&previous), &catalog);
            self.provider_selections.insert(provider_id.to_owned(), selection_json(&normalized));
        }
        self.catalogs.insert(provider_id.to_owned(), catalog);
        if self.provider_selections.contains_key(provider_id) {
            self.persist(PROVIDERS_KEY, &Value::Object(self.provider_selections.clone()));
        }
    }

    pub fn get_personal_fm_selection(&self, provider_id: Option<&str>) -> PersonalFmSelection {
        provider_id.map_or_else(|| self.selection.clone(), |provider_id| self.select_provider_personal_fm(provider_id))
    }

    pub fn get_station_request_options(&self, provider_id: &str) -> Option<PersonalFmRequestOptions> {
        self.stations.get(provider_id).map(|active| to_personal_fm_request_options(&active.selection, Some(&active.id)))
    }

    pub fn capture_active_stations(&self, provider_id: Option<&str>) -> Option<Map<String, Value>> {
        let provider_id = provider_id?;
        self.stations.get(provider_id).map(|station| {
            let mut object = Map::new();
            object.insert(provider_id.to_owned(), json!(station.id));
            object
        })
    }

    pub fn restore_active_stations(&mut self, stations: &Value) {
        let Some(entries) = stations.as_object() else { return };
        for (provider_id, station) in entries {
            if station.as_str().is_some_and(|station| !station.is_empty()) && provider_id.len() < 100 {
                self.start_station(
                    provider_id,
                    station.as_str().unwrap(),
                    &serde_json::to_value(&*DEFAULT_PERSONAL_FM_SELECTION).unwrap(),
                );
            }
        }
    }


    pub fn personal_fm_picker_context(&self, provider_id: &str, is_fm_mode: bool) -> Value {
        let station = if is_fm_mode { self.stations.get(provider_id) } else { None };
        let mut out = Map::new();
        if let Some(station) = station {
            out.insert("personalFmSelection".into(), selection_json(&station.selection));
            if let Some(catalog) = self.select_station_catalog(provider_id, &station.id) {
                out.insert("personalFmCatalog".into(), serde_json::to_value(&*catalog).unwrap_or(Value::Null));
            }
            out.insert("personalFmStation".into(), json!(station.id));
        } else {
            out.insert("personalFmSelection".into(), selection_json(&self.get_personal_fm_selection(Some(provider_id))));
            if let Some(catalog) = self.catalogs.get(provider_id) {
                out.insert("personalFmCatalog".into(), serde_json::to_value(&**catalog).unwrap_or(Value::Null));
            }
            out.insert("personalFmStation".into(), Value::Null);
        }
        Value::Object(out)
    }

    pub fn fm_mode_command_id_now(&self, provider_id: &str, is_fm_mode: bool) -> &'static str {
        if self.personal_fm_picker_context(provider_id, is_fm_mode).get("personalFmStation").is_some_and(Value::is_string) {
            "playback-station-mode"
        } else {
            "playback-fm-mode"
        }
    }

    pub fn get_personal_fm_request_options(&self, provider_id: Option<&str>) -> PersonalFmRequestOptions {
        to_personal_fm_request_options(&self.get_personal_fm_selection(provider_id), None)
    }
}
