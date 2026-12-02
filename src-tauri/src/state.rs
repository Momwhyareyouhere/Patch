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
    pub http: reqwest::Client,
    pub registry_cache: tokio::sync::Mutex<Option<Vec<Value>>>,
    /// Last API key written to the OS keyring, so unchanged keys are not rewritten.
    pub saved_api_key: Mutex<Option<String>>,
    pub window_counter: AtomicUsize,
}

impl AppState {
    pub fn new() -> Self {
        let http = reqwest::Client::builder()
            .user_agent(concat!("Patch/", env!("CARGO_PKG_VERSION")))
            .connect_timeout(Duration::from_secs(15))
            .build()
            .expect("failed to build HTTP client");
        Self {
            roots: Mutex::default(),
            watchers: Mutex::default(),
            terminals: Mutex::default(),
            zoom: Mutex::default(),
            http,
            registry_cache: tokio::sync::Mutex::new(None),
            saved_api_key: Mutex::default(),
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
        crate::terminal::kill_window_terminals(self, label);
    }
}
