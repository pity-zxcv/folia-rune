// Outside-link opening policy; desktop and browser mechanisms are injected.

use std::future::Future;

pub fn opens_through_desktop_app(has_desktop_open_external_url: bool) -> bool {
    has_desktop_open_external_url
}

/// Open through the desktop app when present, otherwise in a new browser tab.
pub async fn open_outside_link_with<D, F>(
    url: &str,
    desktop_open: Option<D>,
    browser_open: impl FnOnce(&str, &str, &str),
) -> Result<(), String>
where
    D: FnOnce(String) -> F,
    F: Future<Output = Result<(), String>>,
{
    if let Some(desktop_open) = desktop_open {
        desktop_open(url.to_owned()).await?;
        return Ok(());
    }
    browser_open(url, "_blank", "noopener,noreferrer");
    Ok(())
}

/// Open a Ponder action URL; failure is logged rather than breaking the tutorial.
pub async fn open_ponder_action_url_with<D, F>(
    url: &str,
    desktop_open: Option<D>,
    browser_open: impl FnOnce(&str, &str, &str),
    log_error: impl FnOnce(String),
) where
    D: FnOnce(String) -> F,
    F: Future<Output = Result<(), String>>,
{
    if let Err(error) = open_outside_link_with(url, desktop_open, browser_open).await {
        log_error(error);
    }
}
