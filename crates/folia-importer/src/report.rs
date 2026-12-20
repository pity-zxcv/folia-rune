//! Import report types. Reports carry key names, target field paths and fixed reasons only;
//! raw setting values, session payloads, tokens and cookies never enter a report.

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ImportStatus {
    Imported,
    Skipped,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReportEntry {
    /// Where the value came from: `config.json`, `mod-system.json`, `localStorage`,
    /// `IndexedDB/<database>/<store>`, `library.db`, `keyring`.
    pub area: String,
    /// The Electron key, table key or descriptor. Never a value.
    pub key: String,
    /// The Rust field or destination when the entry was imported or planned.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub target: Option<String>,
    pub status: ImportStatus,
    /// Why an entry was skipped or partially handled. Never a value.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
}

impl ReportEntry {
    pub fn imported(area: impl Into<String>, key: impl Into<String>, target: impl Into<String>) -> Self {
        Self {
            area: area.into(),
            key: key.into(),
            target: Some(target.into()),
            status: ImportStatus::Imported,
            reason: None,
        }
    }

    pub fn skipped(area: impl Into<String>, key: impl Into<String>, reason: impl Into<String>) -> Self {
        Self {
            area: area.into(),
            key: key.into(),
            target: None,
            status: ImportStatus::Skipped,
            reason: Some(reason.into()),
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ImportReport {
    pub entries: Vec<ReportEntry>,
}

impl ImportReport {
    pub fn imported(&mut self, area: impl Into<String>, key: impl Into<String>, target: impl Into<String>) {
        self.entries.push(ReportEntry::imported(area, key, target));
    }

    pub fn skipped(&mut self, area: impl Into<String>, key: impl Into<String>, reason: impl Into<String>) {
        self.entries.push(ReportEntry::skipped(area, key, reason));
    }

    pub fn imported_count(&self) -> usize {
        self.entries.iter().filter(|entry| entry.status == ImportStatus::Imported).count()
    }

    pub fn skipped_count(&self) -> usize {
        self.entries.iter().filter(|entry| entry.status == ImportStatus::Skipped).count()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    pub fn sort(&mut self) {
        self.entries.sort_by(|a, b| {
            (&a.area, &a.key, &a.target, a.status as u8, &a.reason)
                .cmp(&(&b.area, &b.key, &b.target, b.status as u8, &b.reason))
        });
    }

    pub fn summary(&self) -> String {
        format!("{} entries: {} imported, {} skipped", self.entries.len(), self.imported_count(), self.skipped_count())
    }

    /// A stable plain-text rendering for the CLI. Contains no values.
    pub fn to_text(&self) -> String {
        let mut out = String::new();
        out.push_str(&format!("Electron Folia import: {}\n", self.summary()));
        for entry in &self.entries {
            let status = match entry.status {
                ImportStatus::Imported => "imported",
                ImportStatus::Skipped => "skipped ",
            };
            match (&entry.target, &entry.reason) {
                (Some(target), _) => out.push_str(&format!(
                    "  {status}  [{}] {} -> {target}\n",
                    entry.area, entry.key
                )),
                (None, Some(reason)) => {
                    out.push_str(&format!("  {status}  [{}] {}: {reason}\n", entry.area, entry.key))
                }
                (None, None) => out.push_str(&format!("  {status}  [{}] {}\n", entry.area, entry.key)),
            }
        }
        out
    }
}
