// Replay fixtures for mediaRules.cjs and netFetch.cjs — branching replicated from the upstream sources.

use std::collections::HashMap;
use std::sync::Mutex;

use folia_mods_runtime::media_rules::*;
use folia_mods_runtime::net_fetch::*;

fn no_headers() -> HashMap<String, Vec<String>> {
    HashMap::new()
}

/* --- host patterns --- */

#[test]
fn host_patterns_match_upstream_regex() {
    assert!(host_pattern_valid("example.com"));
    assert!(host_pattern_valid("*.example.com"));
    assert!(host_pattern_valid("a.b.c.example.com"));
    assert!(host_pattern_valid("x1.2y.io"));
    // The regex requires at least one dot.
    assert!(!host_pattern_valid("localhost"));
    assert!(!host_pattern_valid("*.com"));
    // Labels may not start or end with a dash.
    assert!(!host_pattern_valid("-bad.example.com"));
    assert!(!host_pattern_valid("bad-.example.com"));
    // Lowercase alnum only — the regex has no `i` flag.
    assert!(!host_pattern_valid("EXAMPLE.com"));
    assert!(!host_pattern_valid("under_score.com"));
    assert!(!host_pattern_valid(""));
    // hostMatches semantics.
    assert!(host_matches("*.example.com", "example.com"));
    assert!(host_matches("*.example.com", "cdn.example.com"));
    assert!(host_matches("*.example.com", "deep.cdn.example.com"));
    assert!(!host_matches("*.example.com", "notexample.com"));
    assert!(!host_matches("example.com", "cdn.example.com"));
    assert!(host_matches("example.com", "example.com"));
}

/* --- normalizeUrl --- */

#[test]
fn normalize_url_matches_upstream() {
    assert_eq!(normalize_url("https://example.com/a#frag"), Some("https://example.com/a".to_owned()));
    assert_eq!(normalize_url("http://example.com"), Some("http://example.com/".to_owned()));
    assert_eq!(normalize_url("https://user@example.com/"), None);
    assert_eq!(normalize_url("https://user:pw@example.com/"), None);
    assert_eq!(normalize_url("ftp://example.com/"), None);
    assert_eq!(normalize_url("not a url"), None);
}

/* --- rule validation --- */

fn clock(start: f64) -> impl Fn() -> f64 {
    let time = Mutex::new(start);
    move || *time.lock().unwrap()
}

#[test]
fn rule_validation_errors_match_upstream() {
    let mut rules = MediaRules::new(clock(0.0));
    assert_eq!(
        rules.allow("m", vec!["bad host!".to_owned()], None, &[], None, false, None).unwrap_err(),
        "media.allow: hosts must be host names, or \"*.domain\"",
    );
    assert_eq!(
        rules.allow("m", vec!["example.com".to_owned()], None, &[], Some(0.0), false, None).unwrap_err(),
        "media.allow: ttlMs must be a positive number",
    );
    assert_eq!(
        rules.allow("m", vec!["example.com".to_owned()], None, &[], Some(-5.0), false, None).unwrap_err(),
        "media.allow: ttlMs must be a positive number",
    );
    // NaN (Number("abc")) is also not > 0.
    assert_eq!(
        rules.allow("m", vec!["example.com".to_owned()], None, &[], Some(f64::NAN), false, None).unwrap_err(),
        "media.allow: ttlMs must be a positive number",
    );
    // A test without hosts is refused.
    assert_eq!(
        rules.allow("m", vec![], Some(Box::new(|_| true)), &[], None, false, None).unwrap_err(),
        "media.allow: a test needs the hosts it is asked for",
    );
}

/* --- matching --- */

#[test]
fn matching_follows_upstream_order_and_filters() {
    let mut rules = MediaRules::new(clock(1000.0));
    rules.allow("m", vec!["cdn.example.com".to_owned()], None, &[], None, false, None).unwrap();
    // Only read methods pass.
    assert!(!rules.allows("https://cdn.example.com/x", Some("POST"), None, &no_headers()));
    assert!(!rules.allows("https://cdn.example.com/x", Some("DELETE"), None, &no_headers()));
    assert!(rules.allows("https://cdn.example.com/x", Some("GET"), None, &no_headers()));
    assert!(rules.allows("https://cdn.example.com/x", Some("HEAD"), None, &no_headers()));
    assert!(rules.allows("cdn.example.com-not-a-url", Some("GET"), None, &no_headers()) == false);
    // Method case: upstream uppercases, so lowercase get reads.
    assert!(rules.allows("https://cdn.example.com/x", Some("get"), None, &no_headers()));
    // A resourceType outside the rule's list filters it out.
    assert!(!rules.allows("https://cdn.example.com/x", Some("GET"), Some("script"), &no_headers()));
    assert!(rules.allows("https://cdn.example.com/x", Some("GET"), Some("media"), &no_headers()));
    assert!(rules.allows("https://cdn.example.com/x", Some("GET"), Some("xhr"), &no_headers()));
    assert!(rules.allows("https://cdn.example.com/x", Some("GET"), Some("image"), &no_headers()));
    // A missing resourceType never filters.
    assert!(rules.allows("https://cdn.example.com/x", Some("GET"), None, &no_headers()));
    // Unmatched hosts do not pass.
    assert!(!rules.allows("https://other.com/x", Some("GET"), None, &no_headers()));
    assert_eq!(rules.matching("https://cdn.example.com/x", Some("GET"), None, &no_headers()), Some(MatchVia::Host));
}

#[test]
fn url_rules_expire_and_prune() {
    let time = std::sync::Arc::new(Mutex::new(1000.0));
    let clock_time = time.clone();
    let mut rules = MediaRules::new(move || *clock_time.lock().unwrap());
    let url = "https://cdn.example.com/song.m4a";
    // A URL-only rule (no hosts, no test) with a 60s ttl.
    rules.allow("m", vec![], None, &[url.to_owned()], Some(60_000.0), false, None).unwrap();
    assert_eq!(rules.matching(url, Some("GET"), None, &no_headers()), Some(MatchVia::Url));
    // Past the expiry, the URL no longer passes and is pruned.
    *time.lock().unwrap() = 1000.0 + 61_000.0;
    assert_eq!(rules.matching(url, Some("GET"), None, &no_headers()), None);
    // A URL without a ttl never expires.
    rules.allow("m", vec![], None, &["https://cdn.example.com/forever".to_owned()], None, false, None).unwrap();
    *time.lock().unwrap() = f64::MAX / 4.0;
    assert_eq!(rules.matching("https://cdn.example.com/forever", Some("GET"), None, &no_headers()), Some(MatchVia::Url));
}

#[test]
fn test_rules_gate_on_callback() {
    let mut rules = MediaRules::new(clock(0.0));
    let test: TestCallback = Box::new(|request: &MediaRequest| {
        request.response_headers
            .get("content-type")
            .is_some_and(|values| values.iter().any(|value| value.starts_with("audio/")))
    });
    rules.allow("m", vec!["cdn.example.com".to_owned()], Some(test), &[], None, false, None).unwrap();
    let mut audio = HashMap::new();
    audio.insert("content-type".to_owned(), vec!["audio/mp4".to_owned()]);
    assert_eq!(rules.matching("https://cdn.example.com/x", Some("GET"), None, &audio), Some(MatchVia::Test));
    // Wrong content type: the test says no, and the host match alone is not enough.
    let mut text = HashMap::new();
    text.insert("content-type".to_owned(), vec!["text/html".to_owned()]);
    assert_eq!(rules.matching("https://cdn.example.com/x", Some("GET"), None, &text), None);
    // A test that throws counts as no: here a panic-free false stands in for the collapsed throw.
}

#[test]
fn resource_types_can_be_customized() {
    let mut rules = MediaRules::new(clock(0.0));
    rules.allow("m", vec!["cdn.example.com".to_owned()], None, &[], None, false, Some(vec!["media".to_owned()])).unwrap();
    assert!(rules.allows("https://cdn.example.com/x", Some("GET"), Some("media"), &no_headers()));
    assert!(!rules.allows("https://cdn.example.com/x", Some("GET"), Some("image"), &no_headers()));
}

#[test]
fn remove_mod_and_size() {
    let mut rules = MediaRules::new(clock(0.0));
    rules.allow("m1", vec!["a.example.com".to_owned()], None, &[], None, false, None).unwrap();
    rules.allow("m2", vec!["b.example.com".to_owned()], None, &[], None, false, None).unwrap();
    rules.allow("m2", vec!["c.example.com".to_owned()], None, &[], None, false, None).unwrap();
    assert_eq!(rules.size(), 3);
    rules.remove_mod("m2");
    assert_eq!(rules.size(), 1);
    assert!(rules.allows("https://a.example.com/x", Some("GET"), None, &no_headers()));
    assert!(!rules.allows("https://b.example.com/x", Some("GET"), None, &no_headers()));
}

#[test]
fn follow_redirect_semantics() {
    let time = std::sync::Arc::new(Mutex::new(1000.0));
    let clock_time = time.clone();
    let mut rules = MediaRules::new(move || *clock_time.lock().unwrap());
    let issued = "https://cdn.example.com/issued";
    let redirect = "https://other-cdn.example.net/hopped";
    // URL-issued rule with followRedirects: the redirect target inherits the remaining lifetime.
    rules.allow("m", vec![], None, &[issued.to_owned()], Some(60_000.0), true, None).unwrap();
    assert!(rules.allows(issued, Some("GET"), None, &no_headers()));
    rules.follow_redirect(issued, redirect, Some("GET"), None, &no_headers());
    assert!(rules.allows(redirect, Some("GET"), None, &no_headers()));
    // The inherited expiry is the original's: past 60s it dies too.
    *time.lock().unwrap() = 1000.0 + 61_000.0;
    assert!(!rules.allows(redirect, Some("GET"), None, &no_headers()));

    // Host-only matches never follow redirects.
    let mut rules2 = MediaRules::new(clock(0.0));
    rules2.allow("m", vec!["cdn.example.com".to_owned()], None, &[], None, true, None).unwrap();
    rules2.follow_redirect("https://cdn.example.com/a", "https://elsewhere.example.org/b", Some("GET"), None, &no_headers());
    assert!(!rules2.allows("https://elsewhere.example.org/b", Some("GET"), None, &no_headers()));

    // A rule without followRedirects never follows, even for issued URLs.
    let mut rules3 = MediaRules::new(clock(0.0));
    rules3.allow("m", vec![], None, &["https://cdn.example.com/i".to_owned()], None, false, None).unwrap();
    rules3.follow_redirect("https://cdn.example.com/i", "https://hop.example.org/x", Some("GET"), None, &no_headers());
    assert!(!rules3.allows("https://hop.example.org/x", Some("GET"), None, &no_headers()));
}

#[test]
fn url_cap_evicts_oldest() {
    let mut rules = MediaRules::new(clock(0.0));
    let urls: Vec<String> = (0..MAX_URLS_PER_MOD + 5).map(|index| format!("https://cdn.example.com/{index}")).collect();
    rules.allow("m", vec![], None, &urls, None, false, None).unwrap();
    // The first five are evicted; the last one passes.
    assert!(!rules.allows("https://cdn.example.com/0", Some("GET"), None, &no_headers()));
    assert!(!rules.allows("https://cdn.example.com/4", Some("GET"), None, &no_headers()));
    assert!(rules.allows(&format!("https://cdn.example.com/{}", MAX_URLS_PER_MOD + 4), Some("GET"), None, &no_headers()));
}

/* --- netFetch planning --- */

fn source_plan(url: &str, method: Option<&str>, timeout: Option<f64>) -> Result<NetFetchPlan, String> {
    plan_net_fetch(true, &[], url, method, timeout, &[], None, false, None)
}

#[test]
fn net_fetch_validation_order_and_errors() {
    // Ordinary mod without the permission: denied before any URL validation.
    assert_eq!(
        plan_net_fetch(false, &[], "not a url", None, None, &[], None, false, None).unwrap_err(),
        "permission-denied:net.fetch",
    );
    let permission = vec![NET_FETCH_PERMISSION.to_owned()];
    assert_eq!(
        plan_net_fetch(false, &permission, "not a url", None, None, &[], None, false, None).unwrap_err(),
        "net-invalid-url",
    );
    assert_eq!(
        plan_net_fetch(false, &permission, "ftp://example.com/x", None, None, &[], None, false, None).unwrap_err(),
        "net-unsupported-protocol",
    );
    assert_eq!(
        plan_net_fetch(false, &permission, "https://example.com", Some("OPTIONS"), None, &[], None, false, None).unwrap_err(),
        "net-unsupported-method:OPTIONS",
    );
    // Methods are uppercased before the check.
    assert!(plan_net_fetch(false, &permission, "https://example.com", Some("post"), None, &[], None, false, None).is_ok());
    // A source mod skips the permission entirely.
    assert!(source_plan("https://example.com", None, None).is_ok());
}

#[test]
fn net_fetch_timeout_clamping() {
    // Defaults: no timeout asked → 15s for both classes.
    assert_eq!(source_plan("https://example.com", None, None).unwrap().timeout_ms, 15_000.0);
    // Ordinary mod: ceiling 60s.
    let permission = vec![NET_FETCH_PERMISSION.to_owned()];
    let ordinary = plan_net_fetch(false, &permission, "https://example.com", None, Some(120_000.0), &[], None, false, None).unwrap();
    assert_eq!(ordinary.timeout_ms, 60_000.0);
    // Source mod: no ceiling.
    assert_eq!(source_plan("https://example.com", None, Some(120_000.0)).unwrap().timeout_ms, 120_000.0);
    // The 1s floor applies either way.
    assert_eq!(source_plan("https://example.com", None, Some(50.0)).unwrap().timeout_ms, 1000.0);
    // NaN/0 collapse to the default via the JS `||`.
    assert_eq!(resolve_timeout_ms(None, 15_000.0, None), 15_000.0);
    assert_eq!(resolve_timeout_ms(Some(0.0), 15_000.0, None), 15_000.0);
    assert_eq!(resolve_timeout_ms(Some(-5.0), 15_000.0, None), 1000.0);
}

#[test]
fn net_fetch_body_and_response_rules() {
    // GET and HEAD never carry a body, even when the mod passed one.
    let plan = source_plan("https://example.com", Some("GET"), None).unwrap();
    assert_eq!(plan.body, None);
    let posted = plan_net_fetch(true, &[], "https://example.com", Some("POST"), None, &[], Some("{}"), false, None).unwrap();
    assert_eq!(posted.body.as_deref(), Some("{}"));
    // responseType base64 is source-only.
    assert!(plan_net_fetch(true, &[], "https://example.com", None, None, &[], None, true, None).unwrap().binary_response);
    assert!(!plan_net_fetch(false, &[NET_FETCH_PERMISSION.to_owned()], "https://example.com", None, None, &[], None, true, None).unwrap().binary_response);
    // Body-size enforcement: ordinary capped at 5 MB, source uncapped.
    assert!(!body_within_limit(standard_limits::MAX_BODY_BYTES, 5 * 1024 * 1024 + 1));
    assert!(body_within_limit(standard_limits::MAX_BODY_BYTES, 5 * 1024 * 1024));
    assert!(body_within_limit(source_limits::MAX_BODY_BYTES, u64::MAX));
    // Session names pass through for source mods only.
    assert_eq!(
        plan_net_fetch(true, &[], "https://example.com", None, None, &[], None, false, Some("login")).unwrap().session.as_deref(),
        Some("login"),
    );
    assert_eq!(
        plan_net_fetch(false, &[NET_FETCH_PERMISSION.to_owned()], "https://example.com", None, None, &[], None, false, Some("login")).unwrap().session,
        None,
    );
    assert!(plan_net_fetch(false, &[NET_FETCH_PERMISSION.to_owned()], "https://example.com", None, None, &[], None, false, None).unwrap().through_source_stack == false);
    assert!(source_plan("https://example.com", None, None).unwrap().through_source_stack);
}
