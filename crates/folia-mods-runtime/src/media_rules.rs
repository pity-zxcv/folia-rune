//! Port of `electron/modSystem/mediaRules.cjs`: the media cross-origin rules a source mod registers with
//! `api.media.allow`. Pure registry logic; the webRequest listener itself is a host effect. `test` callbacks
//! are host-injected (upstream runs the mod's function synchronously in its isolate; here a rule carries a
//! closure the runtime bridges to the mod).

use std::collections::HashMap;

use url::Url;

pub const MAX_URLS_PER_MOD: usize = 2048;
pub const DEFAULT_RESOURCE_TYPES: [&str; 3] = ["media", "xhr", "image"];
const READ_METHODS: [&str; 3] = ["GET", "HEAD", "OPTIONS"];

/// `/^(\*\.)?[a-z0-9]([a-z0-9-]*[a-z0-9])?(\.[a-z0-9]([a-z0-9-]*[a-z0-9])?)+$/` — at least one dot, labels
/// may not start or end with a dash, lowercase digits/letters only.
pub fn host_pattern_valid(host: &str) -> bool {
    let bare = host.strip_prefix("*.").unwrap_or(host);
    if bare.is_empty() {
        return false;
    }
    let labels: Vec<&str> = bare.split('.').collect();
    if labels.len() < 2 {
        return false;
    }
    fn label_valid(label: &str) -> bool {
        !label.is_empty()
            && label.bytes().all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'-')
            && !label.starts_with('-')
            && !label.ends_with('-')
    }
    labels.iter().all(|label| label_valid(label))
}

/// `hostMatches`: `*.domain` covers the domain itself and every subdomain; a plain pattern is exact only.
pub fn host_matches(pattern: &str, hostname: &str) -> bool {
    if let Some(bare) = pattern.strip_prefix("*.") {
        hostname == bare || hostname.ends_with(&format!(".{bare}"))
    } else {
        hostname == pattern
    }
}

/// `normalizeUrl`: an http(s) URL without credentials or fragment, in the URL serializer's normalized
/// form; `None` for anything else (unparseable, wrong scheme, credentials present).
pub fn normalize_url(value: &str) -> Option<String> {
    let url = Url::parse(value).ok()?;
    if !matches!(url.scheme(), "http" | "https") || !url.username().is_empty() || url.password().is_some() {
        return None;
    }
    let mut url = url;
    url.set_fragment(None);
    Some(url.as_str().to_owned())
}

/// The frozen copy of a request a rule's `test` is asked about, per `requestOf`.
#[derive(Clone)]
pub struct MediaRequest {
    pub url: String,
    pub method: String,
    pub resource_type: Option<String>,
    pub response_headers: HashMap<String, Vec<String>>,
}

impl MediaRequest {
    pub fn of_details(url: &str, method: Option<&str>, resource_type: Option<&str>, response_headers: HashMap<String, Vec<String>>) -> Self {
        MediaRequest {
            url: url.to_owned(),
            // `String(details.method ?? 'GET').toUpperCase()`.
            method: method.unwrap_or("GET").to_uppercase(),
            resource_type: resource_type.map(str::to_owned),
            response_headers,
        }
    }
}

pub type TestCallback = Box<dyn Fn(&MediaRequest) -> bool + Send + Sync>;

/// One registered rule. `urls` is insertion-ordered like upstream's Map: an added-then-readded URL moves
/// to the back, and overflow evicts the front.
struct RuleEntry {
    hosts: Vec<String>,
    test: Option<TestCallback>,
    urls: Vec<(String, f64)>,
    ttl_ms: Option<f64>,
    follow_redirects: bool,
    resource_types: Vec<String>,
}

impl RuleEntry {
    fn url_index(&self, href: &str) -> Option<usize> {
        self.urls.iter().position(|(url, _)| url == href)
    }
}

/// What `matching` reports about the rule that let a request through.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum MatchVia {
    Url,
    Host,
    Test,
}

/// `media.allow: hosts must be host names, or "*.domain"` — upstream's exact validation message.
pub fn validate_rule_hosts(hosts: &[String]) -> Result<(), String> {
    if hosts.iter().all(|host| host_pattern_valid(host)) {
        Ok(())
    } else {
        Err("media.allow: hosts must be host names, or \"*.domain\"".to_owned())
    }
}

/// The rules registry. Mod order is first-registration insertion order, matching upstream's Map.
pub struct MediaRules<F: Fn() -> f64> {
    now: F,
    rules: Vec<(String, Vec<RuleEntry>)>,
    /// Host-facing registration ids, one per entry in insertion order of `allow_tracked`; the parallel
    /// side table keeps the plain `Vec` shape upstream's iteration order depends on.
    entry_ids: Vec<(String, u64)>,
    next_entry_id: u64,
}

impl<F: Fn() -> f64> MediaRules<F> {
    pub fn new(now: F) -> Self {
        MediaRules { now, rules: Vec::new(), entry_ids: Vec::new(), next_entry_id: 1 }
    }

    fn now(&self) -> f64 {
        (self.now)()
    }

    fn mod_rules(&mut self, mod_id: &str) -> &mut Vec<RuleEntry> {
        if !self.rules.iter().any(|(id, _)| id == mod_id) {
            self.rules.push((mod_id.to_owned(), Vec::new()));
        }
        &mut self.rules.iter_mut().find(|(id, _)| id == mod_id).unwrap().1
    }

    /// `addUrl` on an entry: invalid URLs are refused (`false`); a re-added URL is refreshed and moved
    /// newest; over `MAX_URLS_PER_MOD` the oldest evict one at a time.
    fn add_url(entry: &mut RuleEntry, value: &str, now: f64) -> bool {
        let Some(href) = normalize_url(value) else { return false };
        if let Some(index) = entry.url_index(&href) {
            entry.urls.remove(index);
        }
        let expiry = entry.ttl_ms.map_or(f64::INFINITY, |ttl| now + ttl);
        entry.urls.push((href, expiry));
        while entry.urls.len() > MAX_URLS_PER_MOD {
            entry.urls.remove(0);
        }
        true
    }

    /// `allow`. `ttl_ms` is pre-coerced by the caller from the mod's value with JS `Number()` semantics;
    /// a present-but-not-positive value throws upstream's exact message.
    #[allow(clippy::too_many_arguments)]
    pub fn allow(
        &mut self,
        mod_id: &str,
        hosts: Vec<String>,
        test: Option<TestCallback>,
        urls: &[String],
        ttl_ms: Option<f64>,
        follow_redirects: bool,
        resource_types: Option<Vec<String>>,
    ) -> Result<(), String> {
        validate_rule_hosts(&hosts)?;
        if let Some(ttl) = ttl_ms {
            // `!(ttlMs > 0)` also throws for NaN, which Rust callers represent as Some(NaN).
            if !(ttl > 0.0) {
                return Err("media.allow: ttlMs must be a positive number".to_owned());
            }
        }
        if test.is_some() && hosts.is_empty() {
            return Err("media.allow: a test needs the hosts it is asked for".to_owned());
        }
        let mut entry = RuleEntry {
            hosts,
            test,
            urls: Vec::new(),
            ttl_ms,
            follow_redirects,
            resource_types: resource_types
                .unwrap_or_else(|| DEFAULT_RESOURCE_TYPES.iter().map(|type_| type_.to_string()).collect()),
        };
        let now = self.now();
        for url in urls {
            Self::add_url(&mut entry, url, now);
        }
        self.mod_rules(mod_id).push(entry);
        let id = self.next_entry_id;
        self.next_entry_id += 1;
        self.entry_ids.push((mod_id.to_owned(), id));
        Ok(())
    }

    /// Host-facing variant of `allow` that answers the registration id the mod-side bridge disposes
    /// and extends by, as upstream's returned `remove`/`remove.add` closure pair. Same validation,
    /// same insertion order.
    #[allow(clippy::too_many_arguments)]
    pub fn allow_tracked(
        &mut self,
        mod_id: &str,
        hosts: Vec<String>,
        test: Option<TestCallback>,
        urls: &[String],
        ttl_ms: Option<f64>,
        follow_redirects: bool,
        resource_types: Option<Vec<String>>,
    ) -> Result<u64, String> {
        self.allow(mod_id, hosts, test, urls, ttl_ms, follow_redirects, resource_types)?;
        Ok(self.next_entry_id - 1)
    }

    /// `remove()` on the registration: the entry goes, by registration order within its mod.
    pub fn remove_entry(&mut self, mod_id: &str, registration_id: u64) -> bool {
        let Some(position) = self
            .entry_ids
            .iter()
            .filter(|(id, _)| id == mod_id)
            .position(|(_, registration)| *registration == registration_id)
        else {
            return false;
        };
        // The position among this mod's surviving registrations is the index in its rules vec only
        // while removals mirror; removal below keeps the two parallel by removing both at once.
        let mut seen = 0usize;
        let mut vec_index = None;
        for (index, (id, _)) in self.entry_ids.iter().enumerate() {
            if id != mod_id {
                continue;
            }
            if seen == position {
                vec_index = Some(index);
                break;
            }
            seen += 1;
        }
        let Some(entry_index) = vec_index else { return false };
        if let Some((_, rules)) = self.rules.iter_mut().find(|(id, _)| id == mod_id) {
            // Count how many of this mod's entries before entry_index were already removed: entry_ids
            // removals happen in step with rules removals, so the live index is the position among
            // the mod's live registrations.
            let live_position = self
                .entry_ids
                .iter()
                .take(entry_index + 1)
                .filter(|(id, _)| id == mod_id)
                .count()
                - 1;
            if live_position < rules.len() {
                rules.remove(live_position);
            }
        }
        self.entry_ids.remove(entry_index);
        true
    }

    /// `remove.add(url)`: an issued URL joins its rule, refreshed and newest. False for an invalid URL
    /// or an unknown registration, as upstream's addUrl answers false for a URL it cannot read.
    pub fn add_entry_url(&mut self, mod_id: &str, registration_id: u64, url: &str) -> bool {
        let live_position = {
            let mut position = None;
            let mut live = 0usize;
            for (id, registration) in self.entry_ids.iter() {
                if id != mod_id {
                    continue;
                }
                if *registration == registration_id {
                    position = Some(live);
                    break;
                }
                live += 1;
            }
            match position {
                Some(position) => position,
                None => return false,
            }
        };
        let now = self.now();
        let Some((_, rules)) = self.rules.iter_mut().find(|(id, _)| id == mod_id) else { return false };
        let Some(entry) = rules.get_mut(live_position) else { return false };
        Self::add_url(entry, url, now)
    }

    /// `matching`: the first rule (first-registration mod order, then registration order within a mod)
    /// letting the request through. Read methods only, normalized URL, expired URL entries prune.
    pub fn matching(&mut self, url: &str, method: Option<&str>, resource_type: Option<&str>, headers: &HashMap<String, Vec<String>>) -> Option<MatchVia> {
        let method = method.unwrap_or("GET").to_uppercase();
        if !READ_METHODS.contains(&method.as_str()) {
            return None;
        }
        let href = normalize_url(url)?;
        let hostname = Url::parse(&href).ok()?.host_str()?.to_owned();
        let time = self.now();
        let request = MediaRequest::of_details(url, Some(&method), resource_type, headers.clone());
        for (_, rules) in &mut self.rules {
            for entry in rules.iter_mut() {
                // `details.resourceType && !has(...)` — a missing resourceType never filters.
                if let Some(resource_type) = resource_type {
                    if !entry.resource_types.iter().any(|type_| type_ == resource_type) {
                        continue;
                    }
                }
                if let Some(index) = entry.url_index(&href) {
                    let expiry = entry.urls[index].1;
                    if expiry > time {
                        return Some(MatchVia::Url);
                    }
                    entry.urls.remove(index);
                }
                if !entry.hosts.iter().any(|pattern| host_matches(pattern, &hostname)) {
                    continue;
                }
                match &entry.test {
                    None => return Some(MatchVia::Host),
                    Some(test) => {
                        // A throwing test counts as no; the closure interface already collapses that.
                        if test(&request) {
                            return Some(MatchVia::Test);
                        }
                    }
                }
            }
        }
        None
    }

    pub fn allows(&mut self, url: &str, method: Option<&str>, resource_type: Option<&str>, headers: &HashMap<String, Vec<String>>) -> bool {
        self.matching(url, method, resource_type, headers).is_some()
    }

    /// `followRedirect`: a rule that follows redirects also covers where a request it let through went.
    /// A URL the rule issued keeps its expiry; one its test let through gets the rule's lifetime. Hosts
    /// alone never follow.
    pub fn follow_redirect(&mut self, url: &str, redirect_url: &str, method: Option<&str>, resource_type: Option<&str>, headers: &HashMap<String, Vec<String>>) {
        let method = method.unwrap_or("GET").to_uppercase();
        if !READ_METHODS.contains(&method.as_str()) {
            return;
        }
        let Some(href) = normalize_url(url) else { return };
        let Some(redirect_href) = normalize_url(redirect_url) else { return };
        let hostname = match Url::parse(&href).ok().and_then(|parsed| parsed.host_str().map(str::to_owned)) {
            Some(host) => host,
            None => return,
        };
        let time = self.now();
        let request = MediaRequest::of_details(url, Some(&method), resource_type, headers.clone());
        for (_, rules) in &mut self.rules {
            for entry in rules.iter_mut() {
                if let Some(resource_type) = resource_type {
                    if !entry.resource_types.iter().any(|type_| type_ == resource_type) {
                        continue;
                    }
                }
                let mut via: Option<MatchVia> = None;
                if let Some(index) = entry.url_index(&href) {
                    let expiry = entry.urls[index].1;
                    if expiry > time {
                        via = Some(MatchVia::Url);
                    } else {
                        entry.urls.remove(index);
                    }
                }
                if via.is_none() && entry.hosts.iter().any(|pattern| host_matches(pattern, &hostname)) {
                    via = match &entry.test {
                        None => Some(MatchVia::Host),
                        Some(test) if test(&request) => Some(MatchVia::Test),
                        _ => None,
                    };
                }
                let Some(via) = via else { continue };
                if !entry.follow_redirects || via == MatchVia::Host {
                    return;
                }
                let expiry = match via {
                    MatchVia::Url => entry
                        .url_index(&href)
                        .map(|index| entry.urls[index].1)
                        .unwrap_or(f64::INFINITY),
                    _ => entry.ttl_ms.map_or(f64::INFINITY, |ttl| time + ttl),
                };
                if let Some(index) = entry.url_index(&redirect_href) {
                    entry.urls.remove(index);
                }
                entry.urls.push((redirect_href, expiry));
                while entry.urls.len() > MAX_URLS_PER_MOD {
                    entry.urls.remove(0);
                }
                return;
            }
        }
    }

    /// Every rule of `mod_id` goes: the mod stopped.
    pub fn remove_mod(&mut self, mod_id: &str) {
        self.rules.retain(|(id, _)| id != mod_id);
    }

    pub fn size(&self) -> usize {
        self.rules.iter().map(|(_, rules)| rules.len()).sum()
    }
}
