#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod ai;
mod check;
mod dialogs;
mod fsops;
mod git;
mod menu;
mod plugins;
mod search;
mod settings;
mod state;
mod terminal;
mod util;
mod watcher;

use std::sync::atomic::Ordering;

use tauri::{AppHandle, Manager, WebviewUrl, WebviewWindow, WebviewWindowBuilder, WindowEvent};

use state::AppState;

/// Opens a new editor window. The first one is labelled `main`.
pub fn create_window(app: &AppHandle) -> tauri::Result<WebviewWindow> {
    let n = app.state::<AppState>().window_counter.fetch_add(1, Ordering::SeqCst);
    let label = if n == 0 { "main".to_string() } else { format!("window-{n}") };
    WebviewWindowBuilder::new(app, label, WebviewUrl::App("index.html".into()))
        .title("Patch")
        .theme(Some(tauri::Theme::Dark))
        .inner_size(1400.0, 900.0)
        .min_inner_size(800.0, 600.0)
        // Dark from the first frame, so the window never flashes white while loading.
        .background_color(tauri::window::Color(0x1e, 0x1e, 0x1e, 0xff))
        // Debug builds only: PATCH_HIDDEN=1 runs without showing a window (for testing).
        .visible(!(cfg!(debug_assertions) && std::env::var_os("PATCH_HIDDEN").is_some()))
        // The editor is a single page: never navigate away from it.
        .on_navigation(|url| {
            url.scheme() == "tauri"
                || url.host_str() == Some("tauri.localhost")
                || (cfg!(debug_assertions) && url.host_str() == Some("localhost"))
        })
        .build()
}

/// Frontend errors and notices, printed to the terminal that started the app.
#[tauri::command]
fn frontend_log(level: String, message: String) {
    eprintln!("[ui {level}] {message}");
}

/// Themes the native parts of the window (dropdown lists, dialogs, menu bar).
#[tauri::command]
fn app_set_theme(window: WebviewWindow, dark: bool) -> Result<(), String> {
    let theme = if dark { tauri::Theme::Dark } else { tauri::Theme::Light };
    window.set_theme(Some(theme)).map_err(util::err)
}

#[tauri::command]
fn app_set_title(window: WebviewWindow, title: String) -> Result<(), String> {
    window.set_title(&title).map_err(util::err)
}

fn main() {
    if git::run_as_askpass() {
        return;
    }

    // WebKitGTK's DMA-BUF renderer shows a blank white window on many Linux
    // GPU/driver setups (notably Wayland with AMD or NVIDIA). Turn it off
    // unless the user has chosen otherwise.
    #[cfg(target_os = "linux")]
    if std::env::var_os("WEBKIT_DISABLE_DMABUF_RENDERER").is_none() {
        std::env::set_var("WEBKIT_DISABLE_DMABUF_RENDERER", "1");
    }

    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .manage(AppState::new())
        .setup(|app| {
            menu::install(app.handle())?;
            create_window(app.handle())?;
            Ok(())
        })
        .on_menu_event(menu::handle)
        .on_window_event(|window, event| {
            match event {
                WindowEvent::CloseRequested { api, .. } => {
                    let names = dialogs::unsaved(window.app_handle(), Some(window.label()));
                    if names.is_empty() {
                        return;
                    }
                    let Some(win) = window.app_handle().get_webview_window(window.label()) else { return };
                    api.prevent_close();
                    dialogs::ask_then(win, names, "Close", |w| {
                        let _ = w.destroy();
                    });
                }
                WindowEvent::Destroyed => window.state::<AppState>().cleanup_window(window.label()),
                _ => {}
            }
        })
        .invoke_handler(tauri::generate_handler![
            app_set_title,
            app_set_theme,
            frontend_log,
            dialogs::app_confirm,
            dialogs::app_alert,
            dialogs::app_set_unsaved,
            fsops::dialog_open_folder,
            fsops::fs_get_file_tree,
            fsops::fs_read_file,
            fsops::fs_write_file,
            fsops::fs_create_file,
            fsops::fs_create_directory,
            dialogs::fs_delete_entry,
            fsops::fs_rename_entry,
            fsops::fs_move_entry,
            fsops::fs_get_file_content,
            fsops::fs_copy_file,
            fsops::fs_is_directory,
            search::fs_search_files,
            watcher::fs_watch_folder,
            git::git_status,
            git::git_branch,
            git::git_log,
            git::git_add,
            git::git_unstage,
            git::git_commit,
            git::git_diff,
            git::git_push,
            git::git_pull,
            settings::settings_load,
            settings::settings_save,
            settings::ai_load_messages,
            settings::ai_save_messages,
            ai::ai_chat,
            ai::ai_models,
            check::check_syntax,
            check::check_imports,
            check::check_project,
            terminal::terminal_create,
            terminal::terminal_write,
            terminal::terminal_resize,
            terminal::terminal_kill,
            terminal::terminal_kill_window,
            plugins::plugins_scan,
            plugins::plugins_read,
            plugins::plugins_exec,
            plugins::plugins_readme,
            plugins::plugins_uninstall,
            plugins::plugins_marketplace_list,
            plugins::plugins_marketplace_readme,
            plugins::plugins_marketplace_install,
            plugins::plugins_marketplace_get_repos,
            plugins::plugins_marketplace_add_repo,
            plugins::plugins_marketplace_remove_repo,
        ])
        .run(tauri::generate_context!())
        .expect("error while running Patch");
}
