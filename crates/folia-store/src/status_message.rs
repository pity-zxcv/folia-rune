//! Toast/status stack semantics of `src/stores/useStatusMessageStore.ts`.
//!
//! React/zustand identity and callback-valued fields cannot cross this boundary. Rust messages carry
//! the serializable card data; caller-owned actions stay in the rune UI. Time is advanced explicitly so
//! loader delay ordering remains deterministic rather than depending on executor scheduling.

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

pub const MAX_TOASTS: usize = 5;
pub const STATUS_LOADING_DELAY_MS: u64 = 300;

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StatusQuote {
    pub text: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub code: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StatusCountdown {
    pub text: String,
    pub seconds: u64,
    pub total_ms: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub is_running: Option<bool>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StatusMessage {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub channel: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub activity: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub activity_id: Option<u64>,
    #[serde(rename = "type")]
    pub kind: String,
    pub text: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub subtitle: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub quote: Option<StatusQuote>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub countdown: Option<StatusCountdown>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub provider_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub nonce: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub duration_ms: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub action_label: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cancel_label: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub persistent: Option<bool>,
}

impl StatusMessage {
    pub fn new(kind: &str, text: &str) -> Self {
        Self { kind: kind.to_owned(), text: text.to_owned(), ..StatusMessage::default() }
    }

    fn is_plain(&self) -> bool {
        self.channel.is_none() && self.activity.is_none() && self.activity_id.is_none()
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StatusToastEntry {
    pub key: String,
    pub revision: u64,
    pub message: StatusMessage,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StatusMessageSnapshot {
    pub message: Option<StatusMessage>,
    pub entries: Vec<StatusToastEntry>,
}

#[derive(Clone, Debug)]
struct PendingLoader {
    due_ms: u64,
    channel: String,
    message: StatusMessage,
}

#[derive(Debug)]
pub struct StatusMessageStore {
    entries: Vec<StatusToastEntry>,
    activity_sequence: u64,
    toast_sequence: u64,
    pending_loaders: BTreeMap<u64, PendingLoader>,
    now_ms: u64,
}

impl Default for StatusMessageStore {
    fn default() -> Self {
        Self { entries: Vec::new(), activity_sequence: 0, toast_sequence: 0, pending_loaders: BTreeMap::new(), now_ms: 0 }
    }
}

fn with_entries(entries: Vec<StatusToastEntry>) -> StatusMessageSnapshot {
    let message = entries.last().map(|entry| entry.message.clone());
    StatusMessageSnapshot { message, entries }
}

impl StatusMessageStore {
    pub fn snapshot(&self) -> StatusMessageSnapshot {
        with_entries(self.entries.clone())
    }

    /// Test/host reset matching upstream `setState({message:null, entries:[]})`; module sequences deliberately persist.
    pub fn reset(&mut self) {
        self.entries.clear();
        self.pending_loaders.clear();
    }

    fn newest(&self) -> Option<&StatusMessage> {
        self.entries.last().map(|entry| &entry.message)
    }

    fn with_activity_id(&mut self, mut message: StatusMessage) -> StatusMessage {
        if message.activity.as_deref() == Some("loading") && message.activity_id.is_none() {
            self.activity_sequence += 1;
            message.activity_id = Some(self.activity_sequence);
        }
        message
    }

    fn new_key(&mut self, message: &StatusMessage) -> String {
        self.toast_sequence += 1;
        let sequence = self.toast_sequence;
        if let Some(channel) = &message.channel {
            format!("channel:{channel}#{sequence}")
        } else if let Some(activity_id) = message.activity_id {
            format!("activity:{activity_id}#{sequence}")
        } else {
            format!("toast:{sequence}")
        }
    }

    fn place_of(entries: &[StatusToastEntry], message: &StatusMessage) -> Option<usize> {
        if let Some(activity_id) = message.activity_id {
            if let Some(at) = entries.iter().position(|entry| entry.message.activity_id == Some(activity_id)) {
                return Some(at);
            }
        }
        if let Some(channel) = &message.channel {
            return entries.iter().position(|entry| entry.message.channel.as_ref() == Some(channel));
        }
        if !message.is_plain() {
            return None;
        }
        entries.iter().position(|entry| {
            let shown = &entry.message;
            shown.is_plain()
                && shown.kind == message.kind
                && shown.text == message.text
                && shown.subtitle == message.subtitle
        })
    }

    fn replace_at(entries: &[StatusToastEntry], at: usize, message: StatusMessage) -> Vec<StatusToastEntry> {
        let replaced = &entries[at];
        let next = StatusToastEntry { key: replaced.key.clone(), message: message.clone(), revision: replaced.revision + 1 };
        entries
            .iter()
            .enumerate()
            .flat_map(|(index, entry)| {
                if index == at {
                    return vec![next.clone()];
                }
                let clash = message.channel.as_ref().is_some_and(|channel| entry.message.channel.as_ref() == Some(channel))
                    || message.activity_id.is_some_and(|activity_id| entry.message.activity_id == Some(activity_id));
                if clash { Vec::new() } else { vec![entry.clone()] }
            })
            .collect()
    }

    fn place_message(&mut self, entries: &[StatusToastEntry], message: StatusMessage) -> Vec<StatusToastEntry> {
        if let Some(at) = Self::place_of(entries, &message) {
            return Self::replace_at(entries, at, message);
        }
        let key = self.new_key(&message);
        let mut next = entries.to_vec();
        next.push(StatusToastEntry { key, message, revision: 0 });
        if next.len() > MAX_TOASTS {
            next = next.split_off(next.len() - MAX_TOASTS);
        }
        next
    }

    /// Places one new message object. Upstream object identity means every direct call is a new card
    /// version even when its serializable fields are equal; updater suppression is represented by
    /// `update_newest` instead.
    pub fn set_message(&mut self, message: Option<StatusMessage>) {
        let Some(message) = message else {
            self.entries.clear();
            return;
        };
        let message = self.with_activity_id(message);
        let entries = self.entries.clone();
        self.entries = self.place_message(&entries, message);
    }

    /// Upstream React updater form. Returning `None` clears the whole stack; returning the current
    /// message unchanged suppresses a new toast.
    pub fn update_newest(&mut self, update: impl FnOnce(Option<&StatusMessage>) -> Option<StatusMessage>) {
        let newest = self.newest().cloned();
        let next = update(newest.as_ref());
        if next == newest {
            return;
        }
        self.set_message(next);
    }

    /// Changes one activity card. `update` receives the current card; `None` drops only that card.
    /// Returning the input unchanged is detected structurally because Rust has no JS object identity.
    pub fn update_activity(&mut self, activity_id: u64, update: impl FnOnce(&StatusMessage) -> Option<StatusMessage>) {
        let Some(at) = self.entries.iter().position(|entry| entry.message.activity_id == Some(activity_id)) else { return };
        let current = self.entries[at].message.clone();
        let Some(next) = update(&current) else {
            self.entries.remove(at);
            return;
        };
        if next == current {
            return;
        }
        let next = self.with_activity_id(next);
        self.entries = Self::replace_at(&self.entries, at, next);
    }

    /// Changes one channel card, forcing the requested channel onto a replacement just as upstream does.
    pub fn update_channel(&mut self, channel: &str, update: impl FnOnce(Option<&StatusMessage>) -> Option<StatusMessage>) {
        let at = self.entries.iter().position(|entry| entry.message.channel.as_deref() == Some(channel));
        let current = at.map(|at| self.entries[at].message.clone());
        let next = update(current.as_ref());
        if next == current {
            return;
        }
        let Some(mut next) = next else {
            if let Some(at) = at {
                self.entries.remove(at);
            }
            return;
        };
        if next.channel.as_deref() != Some(channel) {
            next.channel = Some(channel.to_owned());
        }
        let next = self.with_activity_id(next);
        self.entries = if let Some(at) = at {
            Self::replace_at(&self.entries, at, next)
        } else {
            let entries = self.entries.clone();
            self.place_message(&entries, next)
        };
    }

    pub fn dismiss_toast(&mut self, key: &str) {
        self.entries.retain(|entry| entry.key != key);
    }

    pub fn dismiss_channel(&mut self, channel: &str) {
        self.update_channel(channel, |_| None);
    }

    fn settle_pending(&mut self, loading: &StatusMessage) -> bool {
        loading.activity_id.is_some_and(|id| self.pending_loaders.remove(&id).is_some())
    }

    pub fn settle_waiting_loaders_in(&mut self, channel: &str) {
        let ids = self
            .pending_loaders
            .iter()
            .filter_map(|(id, pending)| (pending.channel == channel).then_some(*id))
            .collect::<Vec<_>>();
        for id in ids {
            self.pending_loaders.remove(&id);
        }
    }

    fn show_loader(&mut self, message: StatusMessage) {
        let channel = message.channel.clone().unwrap_or_default();
        self.update_channel(&channel, |shown| {
            if shown.is_some_and(|shown| shown.kind == "error") { shown.cloned() } else { Some(message.clone()) }
        });
    }

    /// Starts an owned loading card. Its delayed publication is driven by `advance_time`.
    pub fn begin_status_loading(&mut self, text: &str, channel: &str) -> StatusMessage {
        self.activity_sequence += 1;
        let id = self.activity_sequence;
        let message = StatusMessage {
            kind: "info".to_owned(),
            activity: Some("loading".to_owned()),
            activity_id: Some(id),
            text: text.to_owned(),
            persistent: Some(true),
            channel: Some(channel.to_owned()),
            ..StatusMessage::default()
        };
        self.pending_loaders.insert(
            id,
            PendingLoader { due_ms: self.now_ms + STATUS_LOADING_DELAY_MS, channel: channel.to_owned(), message: message.clone() },
        );
        message
    }

    pub fn advance_time(&mut self, ms: u64) {
        self.now_ms += ms;
        let due = self
            .pending_loaders
            .iter()
            .filter_map(|(id, pending)| (pending.due_ms <= self.now_ms).then_some(*id))
            .collect::<Vec<_>>();
        for id in due {
            if let Some(pending) = self.pending_loaders.remove(&id) {
                self.show_loader(pending.message);
            }
        }
    }

    fn update_own_loader(&mut self, loading: &StatusMessage, update: impl FnOnce(&StatusMessage) -> Option<StatusMessage>) {
        if let Some(id) = loading.activity_id {
            self.update_activity(id, |shown| if shown.activity.as_deref() == Some("loading") { update(shown) } else { Some(shown.clone()) });
        }
    }

    pub fn complete_status_loading(&mut self, loading: Option<&StatusMessage>, text: &str) {
        let Some(loading) = loading else { return };
        if self.settle_pending(loading) {
            return;
        }
        self.update_own_loader(loading, |shown| {
            Some(StatusMessage {
                kind: "success".to_owned(),
                activity: Some("success".to_owned()),
                activity_id: shown.activity_id,
                channel: shown.channel.clone(),
                text: text.to_owned(),
                duration_ms: Some(850),
                ..StatusMessage::default()
            })
        });
    }

    pub fn fail_status_loading(&mut self, loading: Option<&StatusMessage>, text: &str) {
        let Some(loading) = loading else { return };
        if self.settle_pending(loading) {
            return;
        }
        self.update_own_loader(loading, |shown| {
            Some(StatusMessage {
                kind: "error".to_owned(),
                activity: Some("error".to_owned()),
                activity_id: shown.activity_id,
                channel: shown.channel.clone(),
                text: text.to_owned(),
                ..StatusMessage::default()
            })
        });
    }

    pub fn cancel_status_loading(&mut self, loading: Option<&StatusMessage>) {
        let Some(loading) = loading else { return };
        if self.settle_pending(loading) {
            return;
        }
        self.update_own_loader(loading, |_| None);
    }

    pub fn revise_status_loading(&mut self, loading: Option<&StatusMessage>, patch: impl FnOnce(&StatusMessage) -> StatusMessage) {
        let Some(loading) = loading else { return };
        if self.settle_pending(loading) {
            if loading.channel.is_some() {
                self.show_loader(patch(loading));
            }
            return;
        }
        self.update_own_loader(loading, |shown| Some(patch(shown)));
    }
}
