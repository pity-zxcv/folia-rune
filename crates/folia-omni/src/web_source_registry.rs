// Ordered web-source registration loop; the concrete platform factories stay injected by the host.

use std::sync::Arc;

pub struct WebSource {
    pub id: String,
    pub register: Arc<dyn Fn() + Send + Sync>,
}

impl WebSource {
    pub fn new(id: &str, register: impl Fn() + Send + Sync + 'static) -> Self {
        Self { id: id.to_owned(), register: Arc::new(register) }
    }
}

/// Upstream `registerWebSources`: call each entry in list order and return the ids.
pub fn register_web_sources(sources: &[WebSource]) -> Vec<String> {
    sources
        .iter()
        .map(|source| {
            (source.register)();
            source.id.clone()
        })
        .collect()
}
