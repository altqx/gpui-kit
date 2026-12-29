use anyhow::anyhow;
use gpui::{App, AssetSource, AsyncApp, Global, Result, SharedString};
use std::borrow::Cow;
use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::{Rc, Weak};
use std::sync::{Arc, RwLock};
use wasm_bindgen::prelude::wasm_bindgen;
use wasm_bindgen_futures::spawn_local;

#[wasm_bindgen]
extern "C" {
    #[wasm_bindgen(js_namespace = location, js_name = toString)]
    fn page_url() -> String;
}

struct DownloadObserver {
    _app: Rc<AsyncApp>,
}

impl Global for DownloadObserver {}

thread_local! {
    static OBSERVING_APP: RefCell<Weak<AsyncApp>> = const { RefCell::new(Weak::new()) };
}

pub fn refresh_windows_on_download(cx: &mut App) {
    let app = Rc::new(cx.to_async());
    OBSERVING_APP.set(Rc::downgrade(&app));
    cx.set_global(DownloadObserver { _app: app });
}

fn icon_url(endpoint: &str, path: &str) -> Result<reqwest::Url> {
    let page = reqwest::Url::parse(&page_url())?;
    Ok(page.join(&format!("{endpoint}/assets/{path}"))?)
}

/// WASM implementation - download assets on-demand
pub struct Assets {
    endpoint: SharedString,
    cache: Arc<RwLock<HashMap<String, Vec<u8>>>>,
    pending: Arc<RwLock<HashMap<String, bool>>>,
}

impl Assets {
    pub fn new(endpoint: impl Into<SharedString>) -> Self {
        Self {
            endpoint: endpoint.into(),
            cache: Arc::new(RwLock::new(HashMap::new())),
            pending: Arc::new(RwLock::new(HashMap::new())),
        }
    }
}

impl Default for Assets {
    fn default() -> Self {
        Self::new("")
    }
}

impl AssetSource for Assets {
    fn load(&self, path: &str) -> Result<Option<Cow<'static, [u8]>>> {
        if path.is_empty() {
            return Ok(None);
        }

        if path.starts_with("icons/") && path.ends_with(".svg") {
            // Check if already cached
            if let Ok(cache) = self.cache.read() {
                if let Some(data) = cache.get(path) {
                    return Ok(Some(Cow::Owned(data.clone())));
                }
            }

            // Check if download is already pending
            let is_pending = self
                .pending
                .read()
                .map(|p| p.contains_key(path))
                .unwrap_or(false);

            if !is_pending {
                let url = icon_url(&self.endpoint, path)?;

                // Mark as pending and start download
                if let Ok(mut pending) = self.pending.write() {
                    pending.insert(path.to_string(), true);
                }

                let path_clone = path.to_string();
                let cache = self.cache.clone();
                let pending = self.pending.clone();

                spawn_local(async move {
                    match reqwest::get(url).await {
                        Ok(response) => {
                            if response.status().is_success() {
                                match response.bytes().await {
                                    Ok(bytes) => {
                                        if let Ok(mut cache) = cache.write() {
                                            cache.insert(path_clone.clone(), bytes.to_vec());
                                        }
                                        let app = OBSERVING_APP.with_borrow(Weak::upgrade);
                                        if let Some(app) = app {
                                            app.update(|cx| cx.refresh_windows());
                                        }
                                    }
                                    Err(e) => {
                                        log::warn!("Failed to read icon {}: {}", path_clone, e);
                                    }
                                }
                            } else {
                                log::warn!(
                                    "Failed to download icon {}: HTTP {}",
                                    path_clone,
                                    response.status()
                                );
                                let may_succeed_later = matches!(
                                    response.status(),
                                    reqwest::StatusCode::REQUEST_TIMEOUT
                                        | reqwest::StatusCode::TOO_MANY_REQUESTS
                                );
                                if response.status().is_client_error() && !may_succeed_later {
                                    return;
                                }
                            }
                        }
                        Err(e) => {
                            log::warn!("Failed to fetch icon {}: {}", path_clone, e);
                        }
                    }

                    if let Ok(mut pending) = pending.write() {
                        pending.remove(&path_clone);
                    }
                });
            }

            Err(anyhow!("Wasm assets loading, will be available soon..."))
        } else {
            Ok(None)
        }
    }

    fn list(&self, path: &str) -> Result<Vec<SharedString>> {
        let _ = path;
        Ok(Vec::new())
    }
}
