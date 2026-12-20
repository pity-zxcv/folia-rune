//! `runtime/omni/hostOmni.ts` failure classification and answer-staleness decisions.

/// Inputs that classify a source error without depending on the JS error prototype chain.
#[derive(Clone,Copy,Debug,Default)]
pub struct FoliumOmniFailureFacts{
    pub online_provider:bool,
    pub code:Option<&'static str>,
    pub http_status:Option<u64>,
    pub retry_after_ms_present:bool,
    pub abort_error:bool,
}

pub fn folium_omni_failure_code(facts:FoliumOmniFailureFacts,signed_in:bool,active_route:bool)->&'static str{
    if facts.online_provider{
        if facts.code==Some("auth-required"){return if signed_in{"session-expired"}else{"not-signed-in"}}
        if facts.code==Some("subscription-required"){return "vip-required"}
        if facts.code==Some("unsupported"){return "unsupported"}
        if facts.http_status==Some(429)||facts.retry_after_ms_present{return "rate-limited"}
        if facts.code==Some("unavailable"){return "unavailable"}
        if facts.code==Some("region-restricted"){return "region-restricted"}
        return "network"
    }
    if active_route&&facts.abort_error{return "account-changed"}
    "network"
}

/// The account/generation identity captured when a request was sent.
#[derive(Clone,Debug,PartialEq,Eq)]
pub struct FoliumOmniSentAs{
    pub generation:u64,
    pub account_key:Option<String>,
    pub signed_in:bool,
}

/// An answer is dropped when either the host's active-request generation moved on or the account
/// key now read for the same source differs from what the request was sent as.
pub fn folium_omni_answer_is_stale(sent_as:&FoliumOmniSentAs,current_generation:u64,current_account_key:Option<&str>)->bool{
    sent_as.generation!=current_generation||sent_as.account_key.as_deref()!=current_account_key
}
