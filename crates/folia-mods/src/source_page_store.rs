use regex::Regex;
use std::sync::OnceLock;

pub trait FoliumPageStorage {
    fn read(&self, key: &str) -> Option<String>;
    fn write(&mut self, key: &str, value: &str);
    fn remove(&mut self, key: &str);
    fn keys(&self) -> Vec<String>;
}

pub fn folium_page_store_key(source_id: &str, key: &str) -> String {
    format!("online_provider:{source_id}:{key}")
}

fn valid_key(key: &str) -> bool {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"^[A-Za-z0-9][A-Za-z0-9_.-]{0,127}$").expect("regex")).is_match(key)
}

fn moved_keys(source_id: &str) -> &'static [(&'static str, &'static str)] {
    match source_id {
        "ytm" => &[("account", "folia_ytm_account")],
        "netease" => &[("cookie", "netease_cookie"), ("anonymous_cookie", "netease_anonymous_cookie")],
        _ => &[],
    }
}

pub fn forget_old_page_keys<S: FoliumPageStorage>(storage: &mut S, source_id: &str) -> usize {
    let mut removed = 0;
    for (_, old_key) in moved_keys(source_id) {
        if storage.read(old_key).is_some() {
            storage.remove(old_key);
            removed += 1;
        }
    }
    removed
}

pub struct FoliumPageStore<'a, S: FoliumPageStorage> {
    source_id: String,
    prefix: String,
    storage: &'a mut S,
}

impl<'a, S: FoliumPageStorage> FoliumPageStore<'a, S> {
    pub fn create(storage: &'a mut S, source_id: &str) -> Self {
        for (key, old_key) in moved_keys(source_id) {
            if let Some(old) = storage.read(old_key) {
                let at = folium_page_store_key(source_id, key);
                if storage.read(&at).is_none() {
                    storage.write(&at, &old);
                }
                storage.remove(old_key);
            }
        }
        Self { source_id: source_id.to_owned(), prefix: folium_page_store_key(source_id, ""), storage }
    }

    fn checked(&self, key: &str) -> Result<String, String> {
        if valid_key(key) {
            Ok(format!("{}{key}", self.prefix))
        } else {
            Err("pageStore: a key is 1 to 128 letters, digits, _, . and -".to_owned())
        }
    }

    pub fn get(&self, key: &str) -> Result<Option<String>, String> {
        Ok(self.storage.read(&self.checked(key)?))
    }

    pub fn set(&mut self, key: &str, value: Option<&str>) -> Result<(), String> {
        let at = self.checked(key)?;
        match value {
            None => self.storage.remove(&at),
            Some(value) => self.storage.write(&at, value),
        }
        Ok(())
    }

    pub fn set_value(&mut self, key: &str, value: &serde_json::Value) -> Result<(), String> {
        match value {
            serde_json::Value::Null => self.set(key, None),
            serde_json::Value::String(value) => self.set(key, Some(value)),
            _ => Err("pageStore.set: a value is a string, or null to remove it".to_owned()),
        }
    }


    pub fn set_dynamic(&mut self, key: &serde_json::Value, value: &serde_json::Value) -> Result<(), String> {
        let Some(key) = key.as_str() else {
            return Err("pageStore: a key is 1 to 128 letters, digits, _, . and -".to_owned());
        };
        self.set_value(key, value)
    }

    pub fn backing_read(&self, key: &str) -> Option<String> {
        self.storage.read(key)
    }

    pub fn keys(&self) -> Vec<String> {
        self.storage.keys().into_iter().filter(|key| key.starts_with(&self.prefix)).map(|key| key[self.prefix.len()..].to_owned()).collect()
    }

    pub fn source_id(&self) -> &str { &self.source_id }
}

#[derive(Default)]
pub struct MemoryPageStorage {
    entries: Vec<(String, String)>,
}

impl FoliumPageStorage for MemoryPageStorage {
    fn read(&self, key: &str) -> Option<String> {
        self.entries.iter().find(|(name, _)| name == key).map(|(_, value)| value.clone())
    }
    fn write(&mut self, key: &str, value: &str) {
        if let Some((_, existing)) = self.entries.iter_mut().find(|(name, _)| name == key) {
            *existing = value.to_owned();
        } else {
            self.entries.push((key.to_owned(), value.to_owned()));
        }
    }
    fn remove(&mut self, key: &str) {
        self.entries.retain(|(name, _)| name != key);
    }
    fn keys(&self) -> Vec<String> {
        self.entries.iter().map(|(name, _)| name.clone()).collect()
    }
}
