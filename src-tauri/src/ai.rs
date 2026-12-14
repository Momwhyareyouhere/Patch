use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::Duration;

use serde_json::{json, Value};
use tauri::{State, WebviewWindow};

use crate::dialogs::confirm;
use crate::state::AppState;
use crate::util::{err, no_window, shell_command, truncate_chars};

/// The model may chain tool calls (read, then edit, then run...) up to this many rounds.
const MAX_TOOL_ROUNDS: usize = 8;

fn tools() -> Value {
    let tool = |name: &str, description: &str, props: Value, required: &[&str]| {
        json!({ "type": "function", "function": {
            "name": name, "description": description,
            "parameters": { "type": "object", "properties": props, "required": required }
        }})
    };
    let path = json!({ "type": "string", "description": "Absolute path, or a path relative to the workspace" });
    json!([
        tool("read_file", "Read the contents of a file.", json!({ "path": path }), &["path"]),
        tool("write_file", "Write content to a file. Creates the file if it does not exist, overwrites if it does.",
            json!({ "path": path, "content": { "type": "string", "description": "Content to write to the file" } }), &["path", "content"]),
        tool("run_command", "Run a shell command in the workspace. The user will be asked to approve execution.",
            json!({ "command": { "type": "string", "description": "Shell command to execute" } }), &["command"]),
        tool("list_directory", "List files and directories in a given path.", json!({ "path": path }), &["path"]),
        tool("delete_file", "Delete a file or directory. The user will be asked to confirm.", json!({ "path": path }), &["path"]),
        tool("launch_app", "Launch a desktop application by name (e.g. firefox). The user will be asked to confirm.",
            json!({ "app": { "type": "string", "description": "Application name to launch" } }), &["app"]),
        tool("web_search", "Search the web by opening the default browser with the query.",
            json!({ "query": { "type": "string", "description": "Search terms" } }), &["query"]),
    ])
}

fn arg<'a>(args: &'a Value, name: &str) -> Result<&'a str, String> {
    args.get(name).and_then(Value::as_str).ok_or_else(|| format!("missing argument `{name}`"))
}

/// Resolves a path from the model, and whether it may be used without asking:
/// it must be inside the open folder once links are followed, and neither it
/// nor a folder it is in may be hidden (.git, .env and so on).
fn locate(root: Option<&Path>, path: &str) -> (PathBuf, bool) {
    let given = PathBuf::from(path);
    let Some(root) = root else { return (given, false) };
    let full = root.join(given);
    let Ok(real_root) = root.canonicalize() else { return (full, false) };
    let Some(real) = resolve(&full) else { return (full, false) };
    let free = match real.strip_prefix(&real_root) {
        Ok(rest) => !rest.components().any(|c| c.as_os_str().to_string_lossy().starts_with('.')),
        Err(_) => false,
    };
    (real, free)
}

/// Follows links in the part of the path that exists and appends the rest.
fn resolve(path: &Path) -> Option<PathBuf> {
    if let Ok(real) = path.canonicalize() {
        return Some(real);
    }
    // A broken link would still be followed when written to.
    if std::fs::symlink_metadata(path).is_ok() {
        return None;
    }
    // `..` after a missing folder has no file name, so it ends up as None.
    Some(resolve(path.parent()?)?.join(path.file_name()?))
}

async fn run_tool(window: &WebviewWindow, root: Option<&Path>, name: &str, args: &Value) -> Result<String, String> {
    let path = || -> Result<(PathBuf, bool), String> { Ok(locate(root, arg(args, "path")?)) };
    match name {
        "read_file" => {
            let (p, free) = path()?;
            if !free && !confirm(window, "Allow?", format!("The AI wants to read this file:\n\n{}", p.display()), "Allow").await {
                return Err("The user did not allow this.".into());
            }
            let bytes = tokio::fs::read(&p).await.map_err(err)?;
            let text = String::from_utf8_lossy(&bytes);
            let lines: Vec<&str> = text.split('\n').collect();
            if lines.len() > 500 {
                Ok(format!("{}\n... ({} more lines)", lines[..500].join("\n"), lines.len() - 500))
            } else {
                Ok(text.into_owned())
            }
        }
        "write_file" => {
            let (p, free) = path()?;
            if !free && !confirm(window, "Allow?", format!("The AI wants to write this file:\n\n{}", p.display()), "Allow").await {
                return Err("The user did not allow this.".into());
            }
            let content = arg(args, "content")?;
            if let Some(parent) = p.parent() {
                tokio::fs::create_dir_all(parent).await.map_err(err)?;
            }
            tokio::fs::write(&p, content).await.map_err(err)?;
            Ok(format!("Written {} bytes to {}", content.len(), p.display()))
        }
        "run_command" => {
            let command = arg(args, "command")?;
            if !confirm(window, "Run Command?", format!("The AI wants to run this command:\n\n{command}"), "Run").await {
                return Err("Command execution denied by user.".into());
            }
            let mut cmd = shell_command(command);
            if let Some(root) = root {
                cmd.current_dir(root);
            }
            cmd.stdin(Stdio::null()).kill_on_drop(true);
            let out = match tokio::time::timeout(Duration::from_secs(30), cmd.output()).await {
                Err(_) => return Err("Command timed out after 30 seconds".into()),
                Ok(r) => r.map_err(err)?,
            };
            let stdout = String::from_utf8_lossy(&out.stdout);
            let text = if out.status.success() {
                if stdout.is_empty() { "(no output)".to_string() } else { stdout.into_owned() }
            } else {
                let stderr = String::from_utf8_lossy(&out.stderr);
                format!("Exit code: {}\n{}{}", out.status.code().unwrap_or(1), stdout, stderr)
            };
            Ok(truncate_chars(&text, 2000))
        }
        "list_directory" => {
            let (p, free) = path()?;
            if !free && !confirm(window, "Allow?", format!("The AI wants to list this folder:\n\n{}", p.display()), "Allow").await {
                return Err("The user did not allow this.".into());
            }
            let mut entries = tokio::fs::read_dir(&p).await.map_err(err)?;
            let mut listing = Vec::new();
            while let Some(e) = entries.next_entry().await.map_err(err)? {
                let is_dir = e.file_type().await.map(|t| t.is_dir()).unwrap_or(false);
                listing.push(format!("{} {}", if is_dir { "📁" } else { "📄" }, e.file_name().to_string_lossy()));
            }
            listing.sort();
            Ok(if listing.is_empty() { "(empty directory)".into() } else { listing.join("\n") })
        }
        "delete_file" => {
            let (p, _) = path()?;
            if !confirm(window, "Delete?", format!("The AI wants to delete this path:\n\n{}", p.display()), "Delete").await {
                return Err("Deletion cancelled by user.".into());
            }
            let target = p.clone();
            tauri::async_runtime::spawn_blocking(move || trash::delete(target)).await.map_err(err)?.map_err(err)?;
            Ok(format!("Moved to the trash: {}", p.display()))
        }
        "launch_app" => {
            // This used to run the model's text through a shell without asking.
            let app = arg(args, "app")?.trim();
            if !confirm(window, "Launch Application?", format!("The AI wants to launch:\n\n{app}"), "Launch").await {
                return Err("Launch cancelled by user.".into());
            }
            let mut cmd = if cfg!(target_os = "macos") {
                let mut c = tokio::process::Command::new("open");
                c.args(["-a", app]);
                c
            } else if cfg!(windows) {
                let mut c = tokio::process::Command::new("cmd");
                c.args(["/C", "start", "", app]);
                c
            } else {
                tokio::process::Command::new(app)
            };
            no_window(&mut cmd);
            cmd.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
            match cmd.spawn() {
                Ok(_) => Ok(format!("Launched: {app}")),
                Err(e) => open::that_detached(app).map(|_| format!("Opened: {app}")).map_err(|_| format!("Could not launch {app}: {e}")),
            }
        }
        "web_search" => {
            let query = arg(args, "query")?;
            if !confirm(window, "Search the web?", format!("The AI wants to open a web search for:\n\n{query}"), "Search").await {
                return Err("The user did not allow this.".into());
            }
            let url = reqwest::Url::parse_with_params("https://www.google.com/search", &[("q", query)]).map_err(err)?;
            open::that_detached(url.as_str()).map_err(err)?;
            Ok(format!("Opened browser search for: {query}"))
        }
        _ => Err(format!("Unknown tool: {name}")),
    }
}

struct Provider<'a> {
    settings: &'a Value,
    name: &'a str,
    api_key: &'a str,
}

impl Provider<'_> {
    fn str(&self, key: &str) -> &str {
        self.settings.get(key).and_then(Value::as_str).unwrap_or("")
    }
    fn temperature(&self) -> f64 {
        self.settings.get("temperature").and_then(Value::as_f64).unwrap_or(0.7)
    }
    fn max_tokens(&self) -> u64 {
        self.settings.get("maxTokens").and_then(Value::as_u64).filter(|&n| n > 0).unwrap_or(4096)
    }
    fn tools_enabled(&self) -> bool {
        self.settings.get("toolsEnabled").and_then(Value::as_bool).unwrap_or(true)
    }
}

async fn call_api(state: &AppState, p: &Provider<'_>, body: &Value) -> Result<Value, String> {
    let endpoint = endpoint(p)?;
    let mut body = body.clone();
    // Newer models refuse some settings that older ones need. Leave out what
    // the provider complains about and try again.
    loop {
        let req = state.http_ai.post(&endpoint).timeout(Duration::from_secs(120)).json(&body);
        let res = with_key(req, p).send().await.map_err(|e| format!("Request failed: {e}"))?;
        let status = res.status();
        if status.is_success() {
            return res.json().await.map_err(|e| format!("Invalid response: {e}"));
        }
        let text = res.text().await.unwrap_or_default();
        if status.as_u16() == 400 && adjust(&mut body, &text) {
            continue;
        }
        if status.as_u16() == 404 {
            return Err(format!(
                "The model \"{}\" was not found. Choose another one in Settings > Model > Show available models.\n\n{text}",
                p.str("model")
            ));
        }
        return Err(format!("API error {}: {}", status.as_u16(), text));
    }
}

/// Changes a refused request. False if there is nothing to change.
fn adjust(body: &mut Value, error: &str) -> bool {
    let Some(body) = body.as_object_mut() else { return false };
    if error.contains("max_completion_tokens") {
        if let Some(max) = body.remove("max_tokens") {
            body.insert("max_completion_tokens".into(), max);
            return true;
        }
    }
    error.contains("temperature") && body.remove("temperature").is_some()
}

fn endpoint(p: &Provider<'_>) -> Result<String, String> {
    let mut endpoint = p.str("endpoint").trim().trim_end_matches('/').to_string();
    if endpoint.is_empty() {
        return Err("Set the API endpoint in Settings first.".into());
    }
    // Many servers only tell you their base address.
    if p.name != "anthropic" && endpoint.ends_with("/v1") {
        endpoint.push_str("/chat/completions");
    }
    Ok(endpoint)
}

fn with_key(req: reqwest::RequestBuilder, p: &Provider<'_>) -> reqwest::RequestBuilder {
    match p.name {
        "anthropic" => req.header("x-api-key", p.api_key).header("anthropic-version", "2023-06-01"),
        _ if p.api_key.is_empty() => req,
        _ => req.bearer_auth(p.api_key),
    }
}

/// The models a provider offers right now.
#[tauri::command]
pub async fn ai_models(state: State<'_, AppState>, ai_settings: Value) -> Result<Vec<String>, String> {
    let text = |k: &str| ai_settings.get(k).and_then(Value::as_str).unwrap_or("").to_string();
    let (name, api_key) = (text("provider"), text("apiKey"));
    let p = Provider { settings: &ai_settings, name: &name, api_key: &api_key };
    let endpoint = endpoint(&p)?;
    let base = endpoint.strip_suffix("/chat/completions").or(endpoint.strip_suffix("/messages")).unwrap_or(&endpoint);
    let req = state.http_ai.get(format!("{base}/models")).timeout(Duration::from_secs(20));
    let res = with_key(req, &p).send().await.map_err(|e| format!("Request failed: {e}"))?;
    let status = res.status();
    if !status.is_success() {
        return Err(match status.as_u16() {
            400 | 401 | 403 => format!("The provider refused the list ({}). Check your API key.", status.as_u16()),
            code => format!("Could not get the list of models ({code})."),
        });
    }
    let data: Value = res.json().await.map_err(|e| format!("Invalid response: {e}"))?;
    let mut models: Vec<String> = data["data"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|m| m["id"].as_str())
        .map(|id| id.strip_prefix("models/").unwrap_or(id).to_string())
        .collect();
    models.sort();
    models.dedup();
    Ok(models)
}

fn system_prompt(p: &Provider<'_>, root: Option<&Path>) -> String {
    let prompt = p.str("systemPrompt");
    match root {
        Some(root) => format!("Current workspace: {}\n\n{prompt}", root.display()),
        None => prompt.to_string(),
    }
}

async fn chat_anthropic(window: &WebviewWindow, state: &AppState, p: &Provider<'_>, messages: &[Value], root: Option<&Path>) -> Result<String, String> {
    let system = messages
        .iter()
        .find(|m| m["role"] == "system")
        .and_then(|m| m["content"].as_str())
        .map(str::to_string)
        .unwrap_or_else(|| system_prompt(p, root));
    let mut msgs: Vec<Value> = messages.iter().filter(|m| m["role"] != "system").cloned().collect();
    let tools: Vec<Value> = tools()
        .as_array()
        .into_iter()
        .flatten()
        .map(|t| {
            let f = &t["function"];
            json!({ "name": f["name"], "description": f["description"], "input_schema": f["parameters"] })
        })
        .collect();
    for round in 0..MAX_TOOL_ROUNDS {
        // No temperature: current Claude models refuse requests that set it.
        let mut body = json!({ "model": p.str("model"), "max_tokens": p.max_tokens(), "messages": msgs });
        if !system.is_empty() {
            body["system"] = json!(system);
        }
        if p.tools_enabled() {
            body["tools"] = json!(tools);
            if round + 1 == MAX_TOOL_ROUNDS {
                // The last round has to be an answer.
                body["tool_choice"] = json!({ "type": "none" });
            }
        }
        let data = call_api(state, p, &body).await?;
        let blocks = data["content"].as_array().cloned().unwrap_or_default();
        let text = blocks.iter().filter_map(|b| b["text"].as_str()).collect::<Vec<_>>().join("\n");
        match data["stop_reason"].as_str() {
            Some("tool_use") => {}
            Some("refusal") => return Ok("Claude declined to answer this.".into()),
            Some("max_tokens") => return Ok(format!("{text}\n\n(The answer was cut off. Raise Max Tokens in Settings.)").trim().to_string()),
            _ => return Ok(if text.is_empty() { "(no response)".into() } else { text }),
        }
        // All results go back in one message, and the reply goes back unchanged.
        let mut results = Vec::new();
        for call in blocks.iter().filter(|b| b["type"] == "tool_use") {
            let result = run_tool(window, root, call["name"].as_str().unwrap_or(""), &call["input"]).await;
            let failed = result.is_err();
            let output = result.unwrap_or_else(|e| format!("Error: {e}"));
            results.push(json!({ "type": "tool_result", "tool_use_id": call["id"], "content": output, "is_error": failed }));
        }
        msgs.push(json!({ "role": "assistant", "content": blocks }));
        msgs.push(json!({ "role": "user", "content": results }));
    }
    Ok("(stopped after too many tool calls)".into())
}

async fn chat_openai(window: &WebviewWindow, state: &AppState, p: &Provider<'_>, messages: Vec<Value>, root: Option<&Path>) -> Result<String, String> {
    let mut msgs = messages;
    let system = system_prompt(p, root);
    if !system.is_empty() && !msgs.iter().any(|m| m["role"] == "system") {
        msgs.insert(0, json!({ "role": "system", "content": system }));
    }
    for round in 0..MAX_TOOL_ROUNDS {
        let mut body = json!({
            "model": p.str("model"), "messages": msgs,
            "temperature": p.temperature(), "max_tokens": p.max_tokens(),
        });
        // Leave tools out of the last round so the model has to answer.
        if p.tools_enabled() && round + 1 < MAX_TOOL_ROUNDS {
            body["tools"] = tools();
        }
        let data = call_api(state, p, &body).await?;
        let message = &data["choices"][0]["message"];
        if message.is_null() {
            return Ok("(no response)".into());
        }
        let content = message["content"].as_str().unwrap_or("").to_string();
        let calls = message["tool_calls"].as_array().filter(|c| !c.is_empty());
        let Some(calls) = calls else {
            return Ok(if content.is_empty() { "(no response)".into() } else { content });
        };
        msgs.push(json!({ "role": "assistant", "content": message["content"], "tool_calls": calls }));
        for call in calls {
            let name = call["function"]["name"].as_str().unwrap_or("");
            let raw = call["function"]["arguments"].as_str().unwrap_or("{}");
            let output = match serde_json::from_str::<Value>(if raw.trim().is_empty() { "{}" } else { raw }) {
                Ok(args) => run_tool(window, root, name, &args).await.unwrap_or_else(|e| format!("Error: {e}")),
                Err(e) => format!("Error: invalid tool arguments: {e}"),
            };
            msgs.push(json!({ "role": "tool", "tool_call_id": call["id"], "content": output }));
        }
    }
    Ok("(stopped after too many tool calls)".into())
}

#[tauri::command]
pub async fn ai_chat(
    window: WebviewWindow,
    state: State<'_, AppState>,
    messages: Vec<Value>,
    ai_settings: Value,
    root_path: Option<String>,
) -> Result<String, String> {
    let name = ai_settings.get("provider").and_then(Value::as_str).unwrap_or("").to_string();
    let api_key = ai_settings.get("apiKey").and_then(Value::as_str).unwrap_or("").to_string();

    if api_key.is_empty() && name != "ollama" && name != "custom" {
        if name == "gemini" {
            return Ok("Gemini requires a free API key. Get one at https://aistudio.google.com/app/apikey".into());
        }
        return Ok("Please configure your API key in Settings → AI Configuration to use this provider.".into());
    }

    let provider = Provider { settings: &ai_settings, name: &name, api_key: &api_key };
    let root = root_path.map(PathBuf::from);
    let result = if name == "anthropic" {
        chat_anthropic(&window, &state, &provider, &messages, root.as_deref()).await
    } else {
        chat_openai(&window, &state, &provider, messages, root.as_deref()).await
    };

    result.map_err(|msg| {
        if msg.contains("API error 401") || msg.contains("Authentication") || msg.contains("API key") {
            return "Authentication failed. Check your API key in Settings → AI Configuration".to_string();
        }
        msg
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn refused_settings_are_left_out() {
        let mut body = json!({ "temperature": 0.7, "max_tokens": 5 });
        assert!(adjust(&mut body, "Use 'max_completion_tokens' instead."));
        assert!(adjust(&mut body, "'temperature' does not support 0.7"));
        assert_eq!(body, json!({ "max_completion_tokens": 5 }));
        assert!(!adjust(&mut body, "temperature max_completion_tokens"));
    }

    #[cfg(unix)]
    #[test]
    fn only_plain_files_in_the_folder_are_free() {
        let base = std::env::temp_dir().join(format!("patch-ai-test-{}", std::process::id()));
        let root = base.join("project");
        std::fs::create_dir_all(root.join("src")).unwrap();
        std::fs::write(base.join("secret"), "x").unwrap();
        std::fs::write(root.join("src/a.rs"), "x").unwrap();
        std::os::unix::fs::symlink(&base, root.join("out")).unwrap();
        std::os::unix::fs::symlink(base.join("missing"), root.join("broken")).unwrap();
        let free = |p: &str| locate(Some(&root), p).1;
        assert!(free("src/a.rs"));
        assert!(free("new/deep/file.rs"));
        assert!(free("src/../src/a.rs"));
        assert!(free(root.join("src/a.rs").to_str().unwrap()));
        for p in ["../secret", "/etc/passwd", "out/secret", "out/new", "broken", ".env", ".git/hooks/x", "new/../../secret", "src/../../secret"] {
            assert!(!free(p), "{p}");
        }
        assert!(!locate(None, "a").1);
        std::fs::remove_dir_all(&base).unwrap();
    }
}
