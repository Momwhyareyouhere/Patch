use tauri::menu::{Menu, MenuEvent, MenuItem, PredefinedMenuItem, Submenu};
use tauri::{AppHandle, Emitter, EventTarget, Manager, WebviewWindow};
use tauri_plugin_dialog::DialogExt;

use crate::state::AppState;

// Only shortcuts the page does not handle itself get a menu accelerator.
// The native menu takes a key before the page sees it, so a key bound in both
// places would run its action twice, or toggle on and straight back off.
pub fn install(app: &AppHandle) -> tauri::Result<()> {
    let item = |id: &str, text: &str, accel: Option<&str>| MenuItem::with_id(app, id, text, true, accel);
    let sep = || PredefinedMenuItem::separator(app);

    let file = Submenu::with_items(
        app,
        "File",
        true,
        &[
            &item("menu-open-folder", "Open Folder", Some("CmdOrCtrl+O"))?,
            &item("menu-save", "Save", Some("CmdOrCtrl+S"))?,
            &item("menu-save-all", "Save All", Some("CmdOrCtrl+Shift+S"))?,
            &sep()?,
            &item("menu-new-file", "New File", Some("CmdOrCtrl+N"))?,
            &item("app-new-window", "New Window", Some("CmdOrCtrl+Shift+N"))?,
            &sep()?,
            &item("menu-close-tab", "Close Tab", None)?,
            &sep()?,
            &item("menu-open-settings", "Settings", None)?,
            &sep()?,
            &item("app-quit", "Quit", Some("CmdOrCtrl+Q"))?,
        ],
    )?;

    let view = Submenu::with_items(
        app,
        "View",
        true,
        &[
            &item("app-reload", "Reload Window", None)?,
            #[cfg(debug_assertions)]
            &item("app-devtools", "Toggle Developer Tools", None)?,
            &sep()?,
            &item("app-zoom-in", "Zoom In", Some("CmdOrCtrl+="))?,
            &item("app-zoom-out", "Zoom Out", Some("CmdOrCtrl+-"))?,
            &item("app-zoom-reset", "Reset Zoom", Some("CmdOrCtrl+0"))?,
            &sep()?,
            &item("menu-command-palette", "Command Palette", None)?,
            &item("menu-search-files", "Search in Files", None)?,
            &item("menu-toggle-sidebar", "Toggle Sidebar", None)?,
            &item("menu-toggle-terminal", "Toggle Terminal", None)?,
            &item("menu-zen-mode", "Zen Mode", None)?,
            &sep()?,
            &item("menu-ai-toggle", "Toggle AI Chat", None)?,
            &item("menu-show-problems", "Problems", None)?,
        ],
    )?;

    let selection = Submenu::with_items(app, "Selection", true, &[&item("menu-go-to-line", "Go to Line", None)?])?;

    let help = Submenu::with_items(
        app,
        "Help",
        true,
        &[&item("app-about", "About Patch", None)?, &item("menu-shortcuts", "Keyboard Shortcuts", None)?],
    )?;

    // macOS webviews only get Cmd+C/V/X/Z through an Edit menu. Elsewhere the
    // editor handles those keys itself, so a menu would only intercept them.
    #[cfg(target_os = "macos")]
    let menu = {
        let edit = Submenu::with_items(
            app,
            "Edit",
            true,
            &[
                &PredefinedMenuItem::undo(app, None)?,
                &PredefinedMenuItem::redo(app, None)?,
                &sep()?,
                &PredefinedMenuItem::cut(app, None)?,
                &PredefinedMenuItem::copy(app, None)?,
                &PredefinedMenuItem::paste(app, None)?,
                &PredefinedMenuItem::select_all(app, None)?,
            ],
        )?;
        Menu::with_items(app, &[&file, &edit, &view, &selection, &help])?
    };
    #[cfg(not(target_os = "macos"))]
    let menu = Menu::with_items(app, &[&file, &view, &selection, &help])?;

    app.set_menu(menu)?;
    Ok(())
}

fn focused_window(app: &AppHandle) -> Option<WebviewWindow> {
    let windows = app.webview_windows();
    windows
        .values()
        .find(|w| w.is_focused().unwrap_or(false))
        .or_else(|| windows.get("main"))
        .or_else(|| windows.values().next())
        .cloned()
}

fn set_zoom(app: &AppHandle, window: &WebviewWindow, f: impl FnOnce(f64) -> f64) {
    let state = app.state::<AppState>();
    let mut zoom = state.zoom.lock().unwrap();
    let level = zoom.entry(window.label().to_string()).or_insert(1.0);
    *level = f(*level).clamp(0.5, 3.0);
    let _ = window.set_zoom(*level);
}

pub fn handle(app: &AppHandle, event: MenuEvent) {
    let id = event.id().0.as_str();
    match id {
        "app-new-window" => {
            let _ = crate::create_window(app);
        }
        "app-quit" => {
            let names = crate::dialogs::unsaved(app, None);
            match focused_window(app) {
                Some(window) if !names.is_empty() => {
                    crate::dialogs::ask_then(window, names, "Quit", |w| w.app_handle().exit(0));
                }
                _ => app.exit(0),
            }
        }
        "app-about" => {
            let version = app.package_info().version.to_string();
            app.dialog()
                .message(format!(
                    "Patch v{version}\n\nA lightweight code editor built with Tauri, Rust, Monaco Editor, and React.\n\nCreated by Momwhyareyouhere."
                ))
                .title("About Patch")
                .show(|_| {});
        }
        _ => {
            let Some(window) = focused_window(app) else { return };
            match id {
                "app-reload" => {
                    let names = crate::dialogs::unsaved(app, Some(window.label()));
                    let reload = |w: WebviewWindow| {
                        let _ = w.eval("location.reload()");
                    };
                    if names.is_empty() {
                        reload(window);
                    } else {
                        crate::dialogs::ask_then(window, names, "Reload", reload);
                    }
                }
                #[cfg(debug_assertions)]
                "app-devtools" => {
                    if window.is_devtools_open() {
                        window.close_devtools();
                    } else {
                        window.open_devtools();
                    }
                }
                "app-zoom-in" => set_zoom(app, &window, |z| z + 0.1),
                "app-zoom-out" => set_zoom(app, &window, |z| z - 0.1),
                "app-zoom-reset" => set_zoom(app, &window, |_| 1.0),
                _ if id.starts_with("menu-") => {
                    let _ = app.emit_to(EventTarget::webview_window(window.label()), id, ());
                }
                _ => {}
            }
        }
    }
}
