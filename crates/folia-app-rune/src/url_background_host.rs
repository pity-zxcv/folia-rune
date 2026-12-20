//! URL background image loading for the rune host.
//!
//! Upstream embeds any webpage in a sandboxed iframe. A native GPU scene cannot host that DOM
//! document, so this adaptation renders the portable subset directly: direct image URLs and the
//! native `file:` image entries already present in the stored list. Image pixels are decoded by
//! rune's asynchronous `ImageCache`; ordinary webpages remain the documented webview boundary.

use std::cell::RefCell;
use std::sync::{Arc, Mutex};

use folia_visualizer::url_background::{self, UrlBackgroundItem};

use crate::settings::AppSettings;

const MAX_REMOTE_IMAGE_BYTES: u64 = 24 * 1024 * 1024;

#[derive(Default)]
struct Inner {
    key: Option<String>,
    image: Option<rune::Image>,
    pending: Option<Arc<Mutex<Option<Vec<u8>>>>>,
}

/// Owns the selected image handle and one in-flight remote download. Interior mutability keeps
/// view reads non-mutating while cache completion still promotes on the next frame.
#[derive(Default)]
pub struct UrlBackgroundHost {
    inner: RefCell<Inner>,
}

pub fn selected_item(settings: &AppSettings) -> Option<UrlBackgroundItem> {
    let items = url_background::read_list(settings.visualizer.tables.get(url_background::LIST_KEY));
    let selected = url_background::read_selected(settings.visualizer.tables.get(url_background::SELECTED_KEY));
    url_background::selected_item(&items, selected.as_deref()).cloned()
}

fn fetch_remote(url: String, pending: Arc<Mutex<Option<Vec<u8>>>>) {
    std::thread::spawn(move || {
        let bytes = std::panic::catch_unwind(|| {
            let _ = rustls::crypto::ring::default_provider().install_default();
            let runtime = tokio::runtime::Builder::new_current_thread().enable_all().build().ok()?;
            runtime.block_on(async move {
                let client = reqwest::Client::builder()
                    .user_agent("Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/124.0 Safari/537.36")
                    .timeout(std::time::Duration::from_secs(12))
                    .build()
                    .ok()?;
                let response = client.get(&url).send().await.ok()?;
                if !response.status().is_success() || response.content_length().is_some_and(|len| len > MAX_REMOTE_IMAGE_BYTES) {
                    return None;
                }
                let html = response
                    .headers()
                    .get(reqwest::header::CONTENT_TYPE)
                    .and_then(|value| value.to_str().ok())
                    .is_some_and(|value| value.contains("text/html") || value.contains("application/xhtml"));
                if html {
                    return None;
                }
                let bytes = response.bytes().await.ok()?;
                (bytes.len() as u64 <= MAX_REMOTE_IMAGE_BYTES).then(|| bytes.to_vec())
            })
        })
        .ok()
        .flatten()
        .unwrap_or_default();
        if let Ok(mut slot) = pending.lock() {
            *slot = Some(bytes);
        }
        if let Some(waker) = crate::SCAN_WAKER.get() {
            waker();
        }
    });
}

impl UrlBackgroundHost {
    /// The decoded image handle for the selected direct image, if that image is renderable natively.
    /// The returned handle may still be decoding; rune paints it when pixels land and wakes the view.
    pub fn image(&self, settings: &AppSettings, cache: &rune::ImageCache, scale: f32) -> Option<rune::Image> {
        let item = selected_item(settings)?;
        let key = item.url.clone();
        let mut inner = self.inner.borrow_mut();
        if inner.key.as_deref() != Some(key.as_str()) {
            let mut next = Inner { key: Some(key.clone()), image: None, pending: None };
            if let Some(path) = url_background::local_image_path(&item.url) {
                next.image = Some(cache.file_scaled(path, 1920.0, scale.max(1.0)));
            } else if url::Url::parse(&item.url).is_ok_and(|url| matches!(url.scheme(), "http" | "https")) {
                // Web image URLs are not required to carry a filename extension upstream: the
                // response bytes decide decodability. HTML responses are discarded in the worker.
                let pending = Arc::new(Mutex::new(None));
                fetch_remote(item.url.clone(), Arc::clone(&pending));
                next.pending = Some(pending);
            }
            *inner = next;
        }

        let finished = inner.pending.as_ref().and_then(|pending| pending.lock().ok().and_then(|mut slot| slot.take()));
        if let Some(bytes) = finished {
            inner.pending = None;
            if !bytes.is_empty() {
                inner.image = Some(cache.load_scaled(bytes, 1920.0, scale.max(1.0)));
            }
        }
        inner.image.clone()
    }
}
