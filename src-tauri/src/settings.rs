use std::path::PathBuf;

use serde_json::{json, Map, Value};
use tauri::State;

use crate::state::AppState;
use crate::util::{err, home, write_atomic};

const KEYRING_SERVICE: &str = "patch-editor";
const KEYRING_USER: &str = "ai-api-key";
const KEY_IN_KEYRING: &str = "_apiKeyInKeyring";

fn settings_path() -> PathBuf {
    home().join(".patch-settings.json")
}

fn messages_path() -> PathBuf {
    home().join(".patch-ai-messages.json")
}

fn default_settings() -> Value {
    json!({
        "fontSize": 14,
        "fontFamily": "'Cascadia Code', 'JetBrains Mono', 'Fira Code', 'Consolas', monospace",
        "tabSize": 2, "wordWrap": "off", "minimap": true, "lineNumbers": "on",
        "autoSave": false, "autoSaveDelay": 1000, "theme": "vs-dark",
        "uiTheme": "dark", "accentColor": "#007acc",
        "showHiddenFiles": false, "recentFolders": [], "workspaceFolders": [], "zenMode": false,
        "ai": {
            "provider": "openai", "apiKey": "",
            "endpoint": "https://api.openai.com/v1/chat/completions", "model": "gpt-4o",
            "systemPrompt": "You are a concise AI coding assistant. Do the task and reply in as few words as possible. Never include \"how to run\" instructions, feature lists, pleasantries, or follow-up questions like \"let me know if you want changes\". Just state what was done and show the relevant code if needed. Use markdown only for code blocks — no headings, no lists, no formatting fluff.",
            "temperature": 0.7, "maxTokens": 4096, "toolsEnabled": true
        }
    })
}

fn keyring_entry() -> Option<keyring::Entry> {
    keyring::Entry::new(KEYRING_SERVICE, KEYRING_USER).ok()
}

fn load(state: &AppState) -> Value {
    let Ok(text) = std::fs::read_to_string(settings_path()) else { return default_settings() };
    let Ok(mut settings) = serde_json::from_str::<Value>(&text) else { return default_settings() };
    if let Some(ai) = settings.get_mut("ai").and_then(Value::as_object_mut) {
        // Keys encrypted by the old Electron build can't be read here.
        if ai.remove("_apiKeyEnc").is_some() {
            ai.insert("apiKey".into(), json!(""));
        }
        if ai.remove(KEY_IN_KEYRING).and_then(|v| v.as_bool()) == Some(true) {
            let key = keyring_entry().and_then(|e| e.get_password().ok()).unwrap_or_default();
            *state.saved_api_key.lock().unwrap() = Some(key.clone());
            ai.insert("apiKey".into(), json!(key));
        }
        // OpenCode was removed. Drop its key too, so it is never sent to another provider.
        if ai.get("provider").and_then(Value::as_str) == Some("opencode") {
            for (k, v) in [
                ("provider", "openai"),
                ("endpoint", "https://api.openai.com/v1/chat/completions"),
                ("model", "gpt-4o"),
                ("apiKey", ""),
            ] {
                ai.insert(k.into(), json!(v));
            }
        }
    }
    settings
}

/// Stores the API key in the OS keyring (Secret Service, Keychain or
/// Credential Manager). If no keyring is available, the key stays in the
/// settings file, as the Electron version did.
fn save(state: &AppState, mut settings: Value) -> Result<(), String> {
    if let Some(ai) = settings.get_mut("ai").and_then(Value::as_object_mut) {
        let key = ai.get("apiKey").and_then(Value::as_str).unwrap_or("").to_string();
        let mut saved = state.saved_api_key.lock().unwrap();
        if key.is_empty() {
            if saved.as_deref().is_some_and(|k| !k.is_empty()) {
                if let Some(entry) = keyring_entry() {
                    let _ = entry.delete_credential();
                }
            }
            *saved = Some(String::new());
        } else {
            let stored = saved.as_deref() == Some(key.as_str())
                || keyring_entry().is_some_and(|e| e.set_password(&key).is_ok());
            if stored {
                *saved = Some(key);
                ai.remove("apiKey");
                ai.insert(KEY_IN_KEYRING.into(), json!(true));
            }
        }
    }
    let text = serde_json::to_string_pretty(&settings).map_err(err)?;
    write_atomic(&settings_path(), text.as_bytes()).map_err(err)
}

#[tauri::command]
pub async fn settings_load(state: State<'_, AppState>) -> Result<Value, String> {
    Ok(load(&state))
}

#[tauri::command]
pub async fn settings_save(state: State<'_, AppState>, settings: Value) -> Result<(), String> {
    save(&state, settings)
}

#[tauri::command]
pub async fn ai_load_messages() -> Value {
    std::fs::read_to_string(messages_path())
        .ok()
        .and_then(|t| serde_json::from_str(&t).ok())
        .unwrap_or_else(|| Value::Array(Vec::new()))
}

#[tauri::command]
pub async fn ai_save_messages(messages: Vec<Map<String, Value>>) -> Result<(), String> {
    let text = serde_json::to_string_pretty(&messages).map_err(err)?;
    write_atomic(&messages_path(), text.as_bytes()).map_err(err)
}
