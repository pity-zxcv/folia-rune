//! `folia://` deep-link dispatch: the shell wiring for `folia-core`'s parser.
//!
//! Upstream Electron has no custom scheme — the port's links serve the jam
//! invite flow (`folia://jam/<code>?relay=`) and `folia://now-playing`, which
//! brings the now-playing surface (the rune window itself) forward. Rune owns
//! the transport: `rune::url_schemes` names the scheme so launch arguments on
//! it classify as links, `rune::single_instance` forwards a later launch's
//! links down the instance pipe, and the registry claim
//! (`AppHandle::register_url_scheme`, HKCU\Software\Classes\folia) makes the
//! running build the handler.

use crate::state::AppState;
use folia_core::DeepLink;

/// `App::on_open_url` hook: parse, bring the window forward, dispatch.
pub fn on_open_url(state: &mut AppState, url: &str, _tx: &mut rune::Tx) {
    let Some(link) = folia_core::parse_deep_link(url) else {
        return;
    };
    // Every deep link is an activation intent: restore-and-activate the window
    // exactly as the tray's Activate row does (`open`, not `show`, so the
    // window lands above whatever is maximized on the desktop).
    if let Some(shared) = crate::SHARED.get() {
        folia_shell_rune::shared::set_window_open(shared, true);
    }
    match link {
        // The rune window *is* the now-playing surface (engine.rs:373), so
        // the focus above is the whole dispatch.
        DeepLink::NowPlaying => {}
        // Jam invite: prefill the relay/code fields in Remote settings; the user
        // still presses Join so nothing connects automatically.
        DeepLink::Jam { code, relay } => {
            let code_for_state = code.clone();
            let relay_for_state = relay.clone();
            state.jam_prefill_invite(&code_for_state, relay_for_state.as_deref());
            state.pending_deep_link = Some(DeepLink::Jam { code, relay });
        }
    }
    state.last_deep_link = Some(url.to_owned());
}
