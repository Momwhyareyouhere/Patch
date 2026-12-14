use std::path::PathBuf;

use serde_json::{json, Map, Value};
use tauri::State;

use crate::state::AppState;
use crate::util::{err, home, write_atomic};

const KEYRING_SERVICE: &str = "patch-editor";
/// Before 1.0.7 there was one key, stored under this name.
const OLD_KEYRING_USER: &str = "ai-api-key";
const OLD_KEY_IN_KEYRING: &str = "_apiKeyInKeyring";
/// Names of the keys in the keyring: a provider, or a provider and a site.
const KEYS_IN_KEYRING: &str = "_apiKeysInKeyring";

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
        "disabledPlugins": [], "trustedFolders": {}, "approvedPlugins": {},
        "ai": {
            "provider": "openai", "apiKey": "", "apiKeys": {},
            "endpoint": "https://api.openai.com/v1/chat/completions", "model": "gpt-6-luna",
            "systemPrompt": "You are a concise AI coding assistant. Do the task and reply in as few words as possible. Never include \"how to run\" instructions, feature lists, pleasantries, or follow-up questions like \"let me know if you want changes\". Just state what was done and show the relevant code if needed. Use markdown only for code blocks — no headings, no lists, no formatting fluff.",
            "temperature": 0.7, "maxTokens": 4096, "toolsEnabled": true
        }
    })
}

fn keyring_entry(user: &str) -> Option<keyring::Entry> {
    keyring::Entry::new(KEYRING_SERVICE, user).ok()
}

fn key_entry(name: &str) -> Option<keyring::Entry> {
    keyring_entry(&format!("{OLD_KEYRING_USER}:{name}"))
}

fn load(state: &AppState) -> Value {
    let Ok(text) = std::fs::read_to_string(settings_path()) else { return default_settings() };
    let Ok(mut settings) = serde_json::from_str::<Value>(&text) else { return default_settings() };
    if let Some(ai) = settings.get_mut("ai").and_then(Value::as_object_mut) {
        // Keys encrypted by the old Electron build can't be read here.
        if ai.remove("_apiKeyEnc").is_some() {
            ai.insert("apiKey".into(), json!(""));
        }
        load_keys(state, ai);
        // OpenCode was removed. Drop its key too, so it is never sent to another provider.
        if ai.get("provider").and_then(Value::as_str) == Some("opencode") {
            for (k, v) in [
                ("provider", "openai"),
                ("endpoint", "https://api.openai.com/v1/chat/completions"),
                ("model", "gpt-6-luna"),
                ("apiKey", ""),
            ] {
                ai.insert(k.into(), json!(v));
            }
        }
    }
    settings
}

/// Fills in `apiKeys` and, from older settings, `apiKey`.
fn load_keys(state: &AppState, ai: &mut Map<String, Value>) {
    let mut keys = ai.get("apiKeys").and_then(Value::as_object).cloned().unwrap_or_default();
    let mut saved = state.saved_api_keys.lock().unwrap();
    saved.clear();

    if let Some(Value::Array(names)) = ai.remove(KEYS_IN_KEYRING) {
        for name in names.iter().filter_map(Value::as_str) {
            let key = key_entry(name).and_then(|e| e.get_password().ok());
            if let Some(key) = &key {
                keys.insert(name.into(), json!(key));
            }
            // None: the keyring could not be read (it may be locked). Keep its key.
            saved.insert(name.into(), key);
        }
    }
    // The old single key belongs to the provider that was in use.
    let old_key = if ai.get(OLD_KEY_IN_KEYRING).and_then(Value::as_bool) == Some(true) {
        let key = keyring_entry(OLD_KEYRING_USER).and_then(|e| e.get_password().ok());
        if key.is_some() {
            // Left in place if the keyring is locked, to try again next time.
            ai.remove(OLD_KEY_IN_KEYRING);
        }
        key
    } else {
        ai.get("apiKey").and_then(Value::as_str).map(str::to_string)
    };
    // The window stores this one under the address it was used with.
    ai.insert("apiKey".into(), json!(old_key.unwrap_or_default()));
    ai.insert("apiKeys".into(), Value::Object(keys));
}

/// Stores each API key in the OS keyring (Secret Service, Keychain
/// or Credential Manager). If no keyring is available, the keys stay in the
/// settings file, as the Electron version did.
fn save(state: &AppState, mut settings: Value) -> Result<(), String> {
    if let Some(ai) = settings.get_mut("ai").and_then(Value::as_object_mut) {
        ai.remove("apiKey");
        let keys = ai.remove("apiKeys").and_then(|v| v.as_object().cloned()).unwrap_or_default();
        let mut saved = state.saved_api_keys.lock().unwrap();
        let mut in_file = Map::new();
        for (name, value) in &keys {
            let key = value.as_str().unwrap_or("");
            match saved.get(name) {
                Some(Some(old)) if old == key => continue,
                Some(None) if key.is_empty() => continue,
                _ => {}
            }
            if key.is_empty() {
                if saved.remove(name).is_some() {
                    if let Some(entry) = key_entry(name) {
                        let _ = entry.delete_credential();
                    }
                }
            } else if key_entry(name).is_some_and(|e| e.set_password(key).is_ok()) {
                saved.insert(name.clone(), Some(key.into()));
            } else {
                saved.remove(name);
                in_file.insert(name.clone(), json!(key));
            }
        }
        let mut names: Vec<&String> = saved.keys().collect();
        names.sort();
        ai.insert(KEYS_IN_KEYRING.into(), json!(names));
        ai.insert("apiKeys".into(), Value::Object(in_file));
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
