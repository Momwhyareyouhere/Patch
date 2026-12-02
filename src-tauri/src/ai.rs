use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::Duration;

use serde_json::{json, Value};
use tauri::{State, WebviewWindow};
use tauri_plugin_dialog::{DialogExt, MessageDialogButtons, MessageDialogKind};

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

/// Shows a native confirmation dialog on the window and waits for the answer.
async fn confirm(window: &WebviewWindow, title: &str, message: String, ok: &str) -> bool {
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

fn arg<'a>(args: &'a Value, name: &str) -> Result<&'a str, String> {
    args.get(name).and_then(Value::as_str).ok_or_else(|| format!("missing argument `{name}`"))
}

async fn run_tool(window: &WebviewWindow, root: Option<&Path>, name: &str, args: &Value) -> Result<String, String> {
    let path = || -> Result<PathBuf, String> {
        let p = PathBuf::from(arg(args, "path")?);
        Ok(match root {
            Some(root) if p.is_relative() => root.join(p),
            _ => p,
        })
    };
    match name {
        "read_file" => {
            let bytes = tokio::fs::read(path()?).await.map_err(err)?;
            let text = String::from_utf8_lossy(&bytes);
            let lines: Vec<&str> = text.split('\n').collect();
            if lines.len() > 500 {
                Ok(format!("{}\n... ({} more lines)", lines[..500].join("\n"), lines.len() - 500))
            } else {
                Ok(text.into_owned())
            }
        }
        "write_file" => {
            let p = path()?;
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
            let mut entries = tokio::fs::read_dir(path()?).await.map_err(err)?;
            let mut listing = Vec::new();
            while let Some(e) = entries.next_entry().await.map_err(err)? {
                let is_dir = e.file_type().await.map(|t| t.is_dir()).unwrap_or(false);
                listing.push(format!("{} {}", if is_dir { "📁" } else { "📄" }, e.file_name().to_string_lossy()));
            }
            listing.sort();
            Ok(if listing.is_empty() { "(empty directory)".into() } else { listing.join("\n") })
        }
        "delete_file" => {
            let p = path()?;
            if !confirm(window, "Delete?", format!("The AI wants to delete this path:\n\n{}", p.display()), "Delete").await {
                return Err("Deletion cancelled by user.".into());
            }
            let meta = tokio::fs::symlink_metadata(&p).await.map_err(err)?;
            if meta.is_dir() { tokio::fs::remove_dir_all(&p).await } else { tokio::fs::remove_file(&p).await }.map_err(err)?;
            Ok(format!("Deleted: {}", p.display()))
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
    let mut req = state.http.post(p.str("endpoint")).timeout(Duration::from_secs(120)).json(body);
    match p.name {
        "anthropic" => {
            req = req.header("x-api-key", p.api_key).header("anthropic-version", "2023-06-01");
        }
        "opencode" => {
            if !p.api_key.is_empty() {
                req = req.bearer_auth(p.api_key);
            }
            req = req.header("HTTP-Referer", "http://localhost:5173").header("X-Title", "Patch AI");
        }
        "ollama" if p.api_key.is_empty() => {}
        _ => req = req.bearer_auth(p.api_key),
    }
    let res = req.send().await.map_err(|e| format!("Request failed: {e}"))?;
    let status = res.status();
    if !status.is_success() {
        let text = res.text().await.unwrap_or_default();
        return Err(format!("API error {}: {}", status.as_u16(), text));
    }
    res.json().await.map_err(|e| format!("Invalid response: {e}"))
}

fn system_prompt(p: &Provider<'_>, root: Option<&Path>) -> String {
    let prompt = p.str("systemPrompt");
    match root {
        Some(root) => format!("Current workspace: {}\n\n{prompt}", root.display()),
        None => prompt.to_string(),
    }
}

async fn chat_anthropic(state: &AppState, p: &Provider<'_>, messages: &[Value], root: Option<&Path>) -> Result<String, String> {
    let system = messages
        .iter()
        .find(|m| m["role"] == "system")
        .and_then(|m| m["content"].as_str())
        .map(str::to_string)
        .unwrap_or_else(|| system_prompt(p, root));
    let chat: Vec<&Value> = messages.iter().filter(|m| m["role"] != "system").collect();
    let body = json!({
        "model": p.str("model"), "max_tokens": p.max_tokens(), "temperature": p.temperature(),
        "system": system, "messages": chat,
    });
    let data = call_api(state, p, &body).await?;
    let text: Vec<&str> = data["content"]
        .as_array()
        .map(|blocks| blocks.iter().filter_map(|b| b["text"].as_str()).collect())
        .unwrap_or_default();
    Ok(if text.is_empty() { "(no response)".into() } else { text.join("\n") })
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
    let mut settings = ai_settings.clone();

    if api_key.is_empty() && name != "ollama" && name != "opencode" {
        if name == "gemini" {
            return Ok("Gemini requires a free API key. Get one at https://aistudio.google.com/app/apikey".into());
        }
        return Ok("Please configure your API key in Settings → AI Configuration to use this provider.".into());
    }
    if name == "opencode" && api_key.is_empty() {
        settings["model"] = json!("deepseek-v4-flash-free");
    }

    let provider = Provider { settings: &settings, name: &name, api_key: &api_key };
    let root = root_path.map(PathBuf::from);
    let result = if name == "anthropic" {
        chat_anthropic(&state, &provider, &messages, root.as_deref()).await
    } else {
        chat_openai(&window, &state, &provider, messages, root.as_deref()).await
    };

    result.map_err(|msg| {
        if msg.contains("API error 401") || msg.contains("Authentication") || msg.contains("API key") {
            if name == "opencode" {
                return "OpenCode models: deepseek-v4-flash-free works without a key. For Big Pickle get a free key at https://opencode.ai".to_string();
            }
            return "Authentication failed. Check your API key in Settings → AI Configuration".to_string();
        }
        msg
    })
}
