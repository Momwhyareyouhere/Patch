use std::path::{Component, Path, PathBuf};
use std::time::Duration;

use notify_debouncer_mini::{new_debouncer, notify::RecursiveMode, DebounceEventResult};
use tauri::{Emitter, EventTarget, Manager, State, WebviewWindow};

use crate::state::AppState;
use crate::util::err;

/// Changes inside hidden folders (such as .git) and node_modules don't affect
/// the file tree, and they are often very noisy.
fn is_relevant(root: &Path, path: &Path) -> bool {
    let rel = path.strip_prefix(root).unwrap_or(path);
    !rel.components().any(|c| match c {
        Component::Normal(name) => {
            let name = name.to_string_lossy();
            name.starts_with('.') || name == "node_modules"
        }
        _ => false,
    })
}

/// Watches the window's open folder and sends it one `fs-file-changed` event
/// per burst of changes (debounced), instead of one per changed file.
#[tauri::command]
pub async fn fs_watch_folder(window: WebviewWindow, state: State<'_, AppState>, dir_path: String) -> Result<bool, String> {
    let label = window.label().to_string();
    let root = PathBuf::from(&dir_path);
    state.roots.lock().unwrap().insert(label.clone(), root.clone());

    let app = window.app_handle().clone();
    let target = label.clone();
    let watch_root = root.clone();
    let mut debouncer = new_debouncer(Duration::from_millis(250), move |res: DebounceEventResult| {
        if let Ok(events) = res {
            if events.iter().any(|e| is_relevant(&watch_root, &e.path)) {
                let _ = app.emit_to(EventTarget::webview_window(target.as_str()), "fs-file-changed", ());
            }
        }
    })
    .map_err(err)?;
    debouncer.watcher().watch(&root, RecursiveMode::Recursive).map_err(err)?;
    // Replacing the previous watcher drops it, which stops it.
    state.watchers.lock().unwrap().insert(label, debouncer);
    Ok(true)
}
