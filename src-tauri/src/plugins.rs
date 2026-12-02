use std::path::PathBuf;
use std::process::Stdio;
use std::time::Duration;

use serde::Serialize;
use serde_json::{json, Value};
use tauri::{State, WebviewWindow};

use crate::state::AppState;
use crate::util::{err, home, path_str, shell_command, write_atomic};

const MARKETPLACE_REPO: &str = "momwhyareyouhere/patch-plugins/main";

fn patch_dir() -> PathBuf {
    home().join(".patch")
}

fn plugins_dir() -> PathBuf {
    patch_dir().join("plugins")
}

fn repos_path() -> PathBuf {
    patch_dir().join("marketplace-repos.json")
}

/// Plugin ids become folder names, so they must not contain path separators or `..`.
fn valid_id(id: &str) -> bool {
    !id.is_empty() && id != "." && id != ".." && id.chars().all(|c| c.is_ascii_alphanumeric() || "-_.".contains(c))
}

/// `owner/repo/branch` (the branch may contain slashes).
fn valid_repo(repo: &str) -> bool {
    let parts: Vec<&str> = repo.split('/').collect();
    parts.len() >= 3
        && parts.iter().all(|p| valid_id(p))
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PluginInfo {
    id: String,
    name: String,
    version: String,
    description: String,
    path: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    dir_path: Option<String>,
    #[serde(rename = "type")]
    kind: &'static str,
    enabled: bool,
}

#[tauri::command]
pub async fn plugins_scan() -> Vec<PluginInfo> {
    let mut plugins = Vec::new();
    let init = patch_dir().join("init.js");
    if init.is_file() {
        plugins.push(PluginInfo {
            id: "__init__".into(),
            name: "init.js".into(),
            version: "1.0.0".into(),
            description: "User init script".into(),
            path: path_str(&init),
            dir_path: None,
            kind: "init",
            enabled: true,
        });
    }
    let Ok(entries) = std::fs::read_dir(plugins_dir()) else { return plugins };
    let mut found = Vec::new();
    for entry in entries.flatten() {
        let dir = entry.path();
        let id = entry.file_name().to_string_lossy().into_owned();
        let index = dir.join("index.js");
        let Ok(text) = std::fs::read_to_string(dir.join("manifest.json")) else { continue };
        let Ok(manifest) = serde_json::from_str::<Value>(&text) else { continue };
        if !index.is_file() {
            continue;
        }
        let field = |k: &str, default: &str| manifest.get(k).and_then(Value::as_str).unwrap_or(default).to_string();
        found.push(PluginInfo {
            name: field("name", &id),
            version: field("version", "1.0.0"),
            description: field("description", ""),
            path: path_str(&index),
            dir_path: Some(path_str(&dir)),
            kind: "plugin",
            enabled: true,
            id,
        });
    }
    found.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()));
    plugins.extend(found);
    plugins
}

#[tauri::command]
pub async fn plugins_read(plugin_path: String) -> Option<String> {
    tokio::fs::read_to_string(plugin_path).await.ok()
}

/// Runs a shell command for a plugin. Plugins are trusted code, like before.
#[tauri::command]
pub async fn plugins_exec(window: WebviewWindow, state: State<'_, AppState>, command: String) -> Result<String, String> {
    let mut cmd = shell_command(&command);
    cmd.current_dir(state.root_for(window.label())).stdin(Stdio::null()).kill_on_drop(true);
    let out = match tokio::time::timeout(Duration::from_secs(15), cmd.output()).await {
        Err(_) => return Ok("Command timed out after 15 seconds".into()),
        Ok(Err(e)) => return Ok(e.to_string()),
        Ok(Ok(out)) => out,
    };
    let stdout = String::from_utf8_lossy(&out.stdout).into_owned();
    let stderr = String::from_utf8_lossy(&out.stderr).into_owned();
    Ok(if out.status.success() {
        if stdout.is_empty() { "(no output)".into() } else { stdout }
    } else if !stderr.is_empty() {
        stderr
    } else {
        "Command failed".into()
    })
}

#[tauri::command]
pub async fn plugins_readme(dir_path: String) -> Option<String> {
    tokio::fs::read_to_string(PathBuf::from(dir_path).join("README.md")).await.ok()
}

/// Deletes a plugin folder, but only one directly inside ~/.patch/plugins.
#[tauri::command]
pub async fn plugins_uninstall(dir_path: String) -> bool {
    let (Ok(dir), Ok(root)) = (std::fs::canonicalize(&dir_path), std::fs::canonicalize(plugins_dir())) else {
        return false;
    };
    if dir.parent() != Some(root.as_path()) {
        return false;
    }
    tokio::fs::remove_dir_all(dir).await.is_ok()
}

fn load_repos() -> Vec<String> {
    std::fs::read_to_string(repos_path()).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default()
}

fn save_repos(repos: &[String]) -> Result<(), String> {
    let text = serde_json::to_string_pretty(repos).map_err(err)?;
    write_atomic(&repos_path(), text.as_bytes()).map_err(err)
}

async fn fetch_registry(state: &AppState, repo: &str) -> Vec<Value> {
    if !valid_repo(repo) {
        return Vec::new();
    }
    let url = format!("https://raw.githubusercontent.com/{repo}/registry.json");
    let Ok(res) = state.http.get(url).timeout(Duration::from_secs(20)).send().await else { return Vec::new() };
    if !res.status().is_success() {
        return Vec::new();
    }
    match res.json::<Value>().await {
        Ok(Value::Array(items)) => items
            .into_iter()
            .filter(|p| p.get("id").and_then(Value::as_str).is_some_and(valid_id))
            .map(|mut p| {
                p["repo"] = json!(repo);
                p
            })
            .collect(),
        _ => Vec::new(),
    }
}

async fn all_registries(state: &AppState) -> Vec<Value> {
    let mut all = {
        let mut cache = state.registry_cache.lock().await;
        if cache.is_none() {
            *cache = Some(fetch_registry(state, MARKETPLACE_REPO).await);
        }
        cache.clone().unwrap_or_default()
    };
    for repo in load_repos() {
        all.extend(fetch_registry(state, &repo).await);
    }
    all
}

#[tauri::command]
pub async fn plugins_marketplace_list(state: State<'_, AppState>) -> Result<Vec<Value>, String> {
    let all = all_registries(&state).await;
    let installed: std::collections::HashSet<String> = std::fs::read_dir(plugins_dir())
        .map(|it| it.flatten().map(|e| e.file_name().to_string_lossy().into_owned()).collect())
        .unwrap_or_default();
    let mut seen = std::collections::HashSet::new();
    Ok(all
        .into_iter()
        .filter(|p| seen.insert(p["id"].as_str().unwrap_or("").to_string()))
        .map(|mut p| {
            let id = p["id"].as_str().unwrap_or("").to_string();
            p["installed"] = json!(installed.contains(&id));
            p
        })
        .collect())
}

#[tauri::command]
pub async fn plugins_marketplace_readme(state: State<'_, AppState>, repo: String, plugin_id: String) -> Result<Option<String>, String> {
    if !valid_repo(&repo) || !valid_id(&plugin_id) {
        return Ok(None);
    }
    let url = format!("https://raw.githubusercontent.com/{repo}/plugins/{plugin_id}/README.md");
    let Ok(res) = state.http.get(url).send().await else { return Ok(None) };
    if !res.status().is_success() {
        return Ok(None);
    }
    Ok(res.text().await.ok())
}

#[derive(Serialize)]
pub struct InstallResult {
    success: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    error: Option<String>,
}

#[tauri::command]
pub async fn plugins_marketplace_install(state: State<'_, AppState>, id: String, repo: Option<String>) -> Result<InstallResult, String> {
    let fail = |e: String| Ok(InstallResult { success: false, error: Some(e) });
    if !valid_id(&id) {
        return fail("Invalid plugin id".into());
    }
    let all = all_registries(&state).await;
    let Some(plugin) = all.iter().find(|p| p["id"] == id.as_str() && repo.as_ref().is_none_or(|r| p["repo"] == r.as_str())) else {
        return fail("Plugin not found".into());
    };
    let plugin_repo = plugin["repo"].as_str().unwrap_or(MARKETPLACE_REPO).to_string();
    let base = format!("https://raw.githubusercontent.com/{plugin_repo}/plugins/{id}");

    // Download everything first so a failed update leaves the installed copy alone.
    let mut files = Vec::new();
    for file in ["manifest.json", "index.js", "README.md"] {
        let res = state.http.get(format!("{base}/{file}")).timeout(Duration::from_secs(30)).send().await;
        match res {
            Ok(r) if r.status().is_success() => match r.text().await {
                Ok(text) => files.push((file, text)),
                Err(e) if file == "index.js" => return fail(format!("Failed to download {file}: {e}")),
                Err(_) => {}
            },
            _ if file == "index.js" => return fail(format!("Failed to download {file}")),
            _ => {}
        }
    }
    let target = plugins_dir().join(&id);
    for (file, text) in files {
        if let Err(e) = write_atomic(&target.join(file), text.as_bytes()) {
            return fail(e.to_string());
        }
    }
    Ok(InstallResult { success: true, error: None })
}

#[tauri::command]
pub async fn plugins_marketplace_get_repos() -> Vec<String> {
    load_repos()
}

#[tauri::command]
pub async fn plugins_marketplace_add_repo(state: State<'_, AppState>, repo: String) -> Result<InstallResult, String> {
    let repo = repo.trim().trim_matches('/').to_string();
    if !valid_repo(&repo) {
        return Ok(InstallResult { success: false, error: Some("Use the form owner/repo/branch".into()) });
    }
    let mut repos = load_repos();
    if repos.contains(&repo) {
        return Ok(InstallResult { success: false, error: Some("Already added".into()) });
    }
    repos.push(repo);
    save_repos(&repos)?;
    *state.registry_cache.lock().await = None;
    Ok(InstallResult { success: true, error: None })
}

#[tauri::command]
pub async fn plugins_marketplace_remove_repo(state: State<'_, AppState>, repo: String) -> Result<InstallResult, String> {
    let repos: Vec<String> = load_repos().into_iter().filter(|r| *r != repo).collect();
    save_repos(&repos)?;
    *state.registry_cache.lock().await = None;
    Ok(InstallResult { success: true, error: None })
}
