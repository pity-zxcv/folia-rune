use crate::{OnlineMusicProviderRegistry, ProviderRegistration};
use serde_json::Value;
use std::collections::HashMap;

#[derive(Clone, Debug, PartialEq)]
pub struct FoliumProviderHolder {
    pub mod_id: String,
    pub origin: String,
}

struct HeldProvider {
    token: u64,
    holder: FoliumProviderHolder,
    custom: HashMap<String, Value>,
}

#[derive(Default)]
pub struct FoliumHeldProviders {
    held: HashMap<String, HeldProvider>,
    next_token: u64,
}

impl FoliumHeldProviders {
    /// Registers a provider as held by one mod/origin. The returned token is the Rust ownership stand-in
    /// for upstream JavaScript object identity: only the current registration token can release it.
    pub fn hold(
        &mut self,
        registry: &mut OnlineMusicProviderRegistry,
        mod_id: &str,
        origin: &str,
        provider: ProviderRegistration,
        custom: HashMap<String, Value>,
    ) -> Result<u64, String> {
        let provider_id = provider.id.clone();
        let conflict = match self.held.get(&provider_id) {
            Some(current) => current.holder.mod_id != mod_id || current.holder.origin != origin,
            None => registry.get(&provider_id).is_some(),
        };
        if conflict { return Err(format!("provider \"{provider_id}\" already exists")); }
        self.next_token += 1;
        let token = self.next_token;
        self.held.insert(provider_id.clone(), HeldProvider { token, holder: FoliumProviderHolder { mod_id: mod_id.to_owned(), origin: origin.to_owned() }, custom });
        registry.register(provider);
        Ok(token)
    }

    pub fn release(&mut self, registry: &mut OnlineMusicProviderRegistry, provider_id: &str, token: u64) -> bool {
        if self.held.get(provider_id).map(|held| held.token) != Some(token) { return false; }
        self.held.remove(provider_id);
        if registry.get(provider_id).is_some() { registry.unregister(provider_id); }
        true
    }

    pub fn holder(&self, provider_id: &str) -> Option<&FoliumProviderHolder> {
        self.held.get(provider_id).map(|held| &held.holder)
    }

    pub fn capability(&self, source_id: &str, id: &str) -> Option<&Value> {
        self.held.get(source_id).and_then(|held| held.custom.get(id))
    }
}
