use std::path::PathBuf;

use tauri::{AppHandle, Manager, WebviewWindow};
use tauri_plugin_dialog::{DialogExt, MessageDialogButtons, MessageDialogKind};

use crate::state::AppState;

/// Shows a native confirmation dialog on the window and waits for the answer.
pub async fn confirm(window: &WebviewWindow, title: &str, message: String, ok: &str) -> bool {
    let (tx, rx) = tokio::sync::oneshot::channel();
    window
        .dialog()
        .message(message)
        .title(title)
        .kind(MessageDialogKind::Warning)
        .buttons(MessageDialogButtons::OkCancelCustom(ok.into(), "Cancel".into()))
        .parent(window)
        .show(move |answer| {
            let _ = tx.send(answer);
        });
    rx.await.unwrap_or(false)
}

#[tauri::command]
pub async fn app_confirm(window: WebviewWindow, title: String, message: String, ok: String) -> bool {
    confirm(&window, &title, message, &ok).await
}

#[tauri::command]
pub fn app_alert(window: WebviewWindow, title: String, message: String) {
    window.dialog().message(message).title(title).kind(MessageDialogKind::Error).parent(&window).show(|_| {});
}

/// The page reports the names of its unsaved files whenever they change.
#[tauri::command]
pub fn app_set_unsaved(window: WebviewWindow, names: Vec<String>) {
    window.state::<AppState>().unsaved.lock().unwrap().insert(window.label().to_string(), names);
}

/// The unsaved files of one window, or of every window.
pub fn unsaved(app: &AppHandle, label: Option<&str>) -> Vec<String> {
    let state = app.state::<AppState>();
    let all = state.unsaved.lock().unwrap();
    all.iter().filter(|(l, _)| label.is_none() || label == Some(l.as_str())).flat_map(|(_, n)| n.clone()).collect()
}

/// Runs `action` after asking whether to lose the unsaved files.
/// While a question is open, asking again does nothing.
pub fn ask_then(window: WebviewWindow, names: Vec<String>, verb: &'static str, action: impl FnOnce(WebviewWindow) + Send + 'static) {
    if window.state::<AppState>().asking.lock().unwrap().replace(()).is_some() {
        return;
    }
    tauri::async_runtime::spawn(async move {
        let mut list: Vec<String> = names.iter().take(8).cloned().collect();
        if names.len() > 8 {
            list.push(format!("and {} more", names.len() - 8));
        }
        let message = format!("These files have unsaved changes:\n\n{}\n\nYou will lose them.", list.join("\n"));
        let yes = confirm(&window, "Unsaved changes", message, &format!("{verb} without saving")).await;
        window.state::<AppState>().asking.lock().unwrap().take();
        if yes {
            action(window);
        }
    });
}

/// Moves a file or folder to the trash. With `permanent` it is deleted for good.
#[tauri::command]
pub async fn fs_delete_entry(entry_path: String, permanent: bool) -> Result<bool, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let path = PathBuf::from(entry_path);
        let meta = match std::fs::symlink_metadata(&path) {
            Ok(m) => m,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(true),
            Err(e) => return Err(e.to_string()),
        };
        if !permanent {
            trash::delete(&path).map_err(|e| e.to_string())?;
        } else if meta.is_dir() {
            std::fs::remove_dir_all(&path).map_err(|e| e.to_string())?;
        } else {
            std::fs::remove_file(&path).map_err(|e| e.to_string())?;
        }
        Ok(true)
    })
    .await
    .map_err(|e| e.to_string())?
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Uses the real trash, so it only runs when asked: `cargo test -- --ignored`
    #[test]
    #[ignore]
    fn delete_moves_to_the_trash() {
        tauri::async_runtime::block_on(async {
            let data = PathBuf::from(std::env::var("XDG_DATA_HOME").expect("set XDG_DATA_HOME to a test folder"));
            let file = data.join("patch-trash-test.txt");
            std::fs::write(&file, "keep me").unwrap();
            fs_delete_entry(file.to_string_lossy().into_owned(), false).await.unwrap();
            assert!(!file.exists());
            assert_eq!(std::fs::read_to_string(data.join("Trash/files/patch-trash-test.txt")).unwrap(), "keep me");
        });
    }
}
