use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::AtomicUsize;
use std::sync::Mutex;
use std::time::Duration;

use notify_debouncer_mini::{notify::RecommendedWatcher, Debouncer};
use serde_json::Value;

use crate::terminal::Term;

/// Process-wide state. Everything that belongs to one window is keyed by the
/// window's label so several editor windows can run side by side.
pub struct AppState {
    /// Folder each window has open; used as the cwd for terminals and commands.
    pub roots: Mutex<HashMap<String, PathBuf>>,
    pub watchers: Mutex<HashMap<String, Debouncer<RecommendedWatcher>>>,
    /// Keyed by `"{window label}:{terminal id}"`.
    pub terminals: Mutex<HashMap<String, Term>>,
    pub zoom: Mutex<HashMap<String, f64>>,
    /// Names of the unsaved files in each window.
    pub unsaved: Mutex<HashMap<String, Vec<String>>>,
    /// Set while an "unsaved changes" question is on screen.
    pub asking: Mutex<Option<()>>,
    pub http: reqwest::Client,
    /// Never follows redirects, so an API key is not passed on to another site.
    pub http_ai: reqwest::Client,
    pub registry_cache: tokio::sync::Mutex<Option<Vec<Value>>>,
    /// The API keys in the OS keyring by provider, so unchanged keys are not
    /// rewritten. None means a key is there but could not be read.
    pub saved_api_keys: Mutex<HashMap<String, Option<String>>>,
    pub window_counter: AtomicUsize,
}

impl AppState {
    pub fn new() -> Self {
        let http = reqwest::Client::builder()
            .user_agent(concat!("Patch/", env!("CARGO_PKG_VERSION")))
            .connect_timeout(Duration::from_secs(15))
            .build()
            .expect("failed to build HTTP client");
        let http_ai = reqwest::Client::builder()
            .user_agent(concat!("Patch/", env!("CARGO_PKG_VERSION")))
            .connect_timeout(Duration::from_secs(15))
            .redirect(reqwest::redirect::Policy::none())
            .build()
            .expect("failed to build HTTP client");
        Self {
            roots: Mutex::default(),
            watchers: Mutex::default(),
            terminals: Mutex::default(),
            zoom: Mutex::default(),
            unsaved: Mutex::default(),
            asking: Mutex::default(),
            http,
            http_ai,
            registry_cache: tokio::sync::Mutex::new(None),
            saved_api_keys: Mutex::default(),
            window_counter: AtomicUsize::new(0),
        }
    }

    /// The working directory for commands started from a window.
    pub fn root_for(&self, label: &str) -> PathBuf {
        self.roots
            .lock()
            .unwrap()
            .get(label)
            .cloned()
            .or_else(dirs::home_dir)
            .unwrap_or_else(|| PathBuf::from("."))
    }

    /// Releases everything a closed window was using.
    pub fn cleanup_window(&self, label: &str) {
        self.roots.lock().unwrap().remove(label);
        self.watchers.lock().unwrap().remove(label);
        self.zoom.lock().unwrap().remove(label);
        self.unsaved.lock().unwrap().remove(label);
        crate::terminal::kill_window_terminals(self, label);
    }
}
