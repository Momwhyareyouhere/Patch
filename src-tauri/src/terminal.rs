use std::io::{Read, Write};
use std::sync::atomic::{AtomicU64, Ordering};

use portable_pty::{native_pty_system, Child, CommandBuilder, MasterPty, PtySize};
use serde::Serialize;
use tauri::{AppHandle, Emitter, EventTarget, Manager, State, WebviewWindow};

use crate::state::AppState;
use crate::util::err;

pub struct Term {
    generation: u64,
    master: Box<dyn MasterPty + Send>,
    writer: Box<dyn Write + Send>,
    child: Box<dyn Child + Send + Sync>,
}

impl Term {
    fn kill(mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

static GENERATION: AtomicU64 = AtomicU64::new(0);

#[derive(Serialize, Clone)]
struct Output {
    id: String,
    data: String,
}

fn key(window: &WebviewWindow, id: &str) -> String {
    format!("{}:{id}", window.label())
}

fn default_shell() -> String {
    if cfg!(windows) {
        "powershell.exe".into()
    } else {
        std::env::var("SHELL").unwrap_or_else(|_| "/bin/bash".into())
    }
}

/// Sends output to the window that owns the terminal. A multi-byte UTF-8
/// character split across two reads is held back until it is complete.
fn pump_output(app: AppHandle, label: String, id: String, key: String, generation: u64, mut reader: Box<dyn Read + Send>) {
    let target = EventTarget::webview_window(label.as_str());
    let mut buf = [0u8; 16 * 1024];
    let mut pending: Vec<u8> = Vec::new();
    loop {
        match reader.read(&mut buf) {
            Ok(0) | Err(_) => break,
            Ok(n) => {
                pending.extend_from_slice(&buf[..n]);
                let complete = match std::str::from_utf8(&pending) {
                    Ok(_) => pending.len(),
                    Err(e) if e.error_len().is_none() => e.valid_up_to(),
                    Err(_) => pending.len(),
                };
                let chunk: Vec<u8> = pending.drain(..complete).collect();
                if !chunk.is_empty() {
                    let data = String::from_utf8_lossy(&chunk).into_owned();
                    let _ = app.emit_to(target.clone(), "terminal-output", Output { id: id.clone(), data });
                }
            }
        }
    }
    let _ = app.emit_to(target, "terminal-exit", id);
    let state = app.state::<AppState>();
    let mut terms = state.terminals.lock().unwrap();
    // The id may already belong to a newer terminal (after a reload): leave it alone.
    if terms.get(&key).is_some_and(|t| t.generation == generation) {
        let term = terms.remove(&key).unwrap();
        drop(terms);
        term.kill();
    }
}

#[tauri::command]
pub async fn terminal_create(window: WebviewWindow, state: State<'_, AppState>, id: String) -> Result<bool, String> {
    let pair = native_pty_system()
        .openpty(PtySize { rows: 24, cols: 80, pixel_width: 0, pixel_height: 0 })
        .map_err(err)?;
    let mut cmd = CommandBuilder::new(default_shell());
    cmd.cwd(state.root_for(window.label()));
    cmd.env("TERM", "xterm-256color");
    cmd.env("COLORTERM", "truecolor");
    let child = pair.slave.spawn_command(cmd).map_err(err)?;
    drop(pair.slave);
    let reader = pair.master.try_clone_reader().map_err(err)?;
    let writer = pair.master.take_writer().map_err(err)?;

    let generation = GENERATION.fetch_add(1, Ordering::Relaxed);
    let key = key(&window, &id);
    let old = state.terminals.lock().unwrap().insert(key.clone(), Term { generation, master: pair.master, writer, child });
    if let Some(old) = old {
        old.kill();
    }

    let app = window.app_handle().clone();
    let label = window.label().to_string();
    std::thread::Builder::new()
        .name(format!("pty-{key}"))
        .spawn(move || pump_output(app, label, id, key, generation, reader))
        .map_err(err)?;
    Ok(true)
}

#[tauri::command]
pub async fn terminal_write(window: WebviewWindow, state: State<'_, AppState>, id: String, data: String) -> Result<bool, String> {
    if let Some(term) = state.terminals.lock().unwrap().get_mut(&key(&window, &id)) {
        term.writer.write_all(data.as_bytes()).map_err(err)?;
        let _ = term.writer.flush();
    }
    Ok(true)
}

#[tauri::command]
pub async fn terminal_resize(window: WebviewWindow, state: State<'_, AppState>, id: String, cols: u16, rows: u16) -> Result<bool, String> {
    if cols == 0 || rows == 0 {
        return Ok(false);
    }
    if let Some(term) = state.terminals.lock().unwrap().get(&key(&window, &id)) {
        term.master.resize(PtySize { rows, cols, pixel_width: 0, pixel_height: 0 }).map_err(err)?;
    }
    Ok(true)
}

#[tauri::command]
pub async fn terminal_kill(window: WebviewWindow, state: State<'_, AppState>, id: String) -> Result<bool, String> {
    let term = state.terminals.lock().unwrap().remove(&key(&window, &id));
    if let Some(term) = term {
        term.kill();
    }
    Ok(true)
}

pub fn kill_window_terminals(state: &AppState, label: &str) {
    let prefix = format!("{label}:");
    let killed: Vec<Term> = {
        let mut terms = state.terminals.lock().unwrap();
        let keys: Vec<String> = terms.keys().filter(|k| k.starts_with(&prefix)).cloned().collect();
        keys.iter().filter_map(|k| terms.remove(k)).collect()
    };
    killed.into_iter().for_each(Term::kill);
}

/// Called when a page (re)loads: shells left over from before a reload are
/// no longer attached to anything.
#[tauri::command]
pub async fn terminal_kill_window(window: WebviewWindow, state: State<'_, AppState>) -> Result<(), String> {
    kill_window_terminals(&state, window.label());
    Ok(())
}
