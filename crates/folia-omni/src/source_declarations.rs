use serde_json::Value;

#[derive(Clone, Debug)]
struct SourceDeclarationEntry {
    declaration: Value,
    token: u64,
}

#[derive(Default)]
pub struct SourceDeclarations {
    entries: Vec<(String, SourceDeclarationEntry)>,
    next_token: u64,
    next_listener: u64,
    listeners: Vec<(u64, Box<dyn FnMut() + Send + Sync>)>,
}

impl SourceDeclarations {
    pub fn declare(&mut self, source_id: &str, declaration: Value) -> u64 {
        self.next_token += 1;
        let token = self.next_token;
        let entry = SourceDeclarationEntry { declaration, token };
        if let Some((_, existing)) = self.entries.iter_mut().find(|(id, _)| id == source_id) {
            *existing = entry;
        } else {
            self.entries.push((source_id.to_owned(), entry));
        }
        self.announce();
        token
    }

    pub fn undeclare(&mut self, source_id: &str, token: u64) {
        let Some(index) = self.entries.iter().position(|(id, entry)| id == source_id && entry.token == token) else {
            return;
        };
        self.entries.remove(index);
        self.announce();
    }

    pub fn undeclare_source_id(&mut self, source_id: &str) {
        let before = self.entries.len();
        self.entries.retain(|(id, _)| id != source_id);
        if self.entries.len() != before {
            self.announce();
        }
    }

    pub fn get(&self, source_id: &str) -> Option<&Value> {
        self.entries.iter().find(|(id, _)| id == source_id).map(|(_, entry)| &entry.declaration)
    }

    pub fn list(&self) -> Vec<(&str, &Value)> {
        self.entries.iter().map(|(id, entry)| (id.as_str(), &entry.declaration)).collect()
    }

    pub fn subscribe(&mut self, listener: Box<dyn FnMut() + Send + Sync>) -> u64 {
        self.next_listener += 1;
        let token = self.next_listener;
        self.listeners.push((token, listener));
        token
    }

    pub fn unsubscribe(&mut self, token: u64) {
        self.listeners.retain(|(id, _)| *id != token);
    }

    fn announce(&mut self) {
        for (_, listener) in &mut self.listeners {
            listener();
        }
    }
}
