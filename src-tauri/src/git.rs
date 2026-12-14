use std::process::Stdio;

use serde::Serialize;

use crate::util::no_window;

struct GitOut {
    ok: bool,
    stdout: String,
    stderr: String,
}

/// Runs git with an argument list, not through a shell, so file names and
/// commit messages containing quotes, `$` or backticks are passed literally.
async fn git(dir: &str, args: &[&str]) -> GitOut {
    let mut cmd = tokio::process::Command::new("git");
    cmd.args(args)
        .current_dir(dir)
        .stdin(Stdio::null())
        // Fail fast instead of waiting for a password prompt nobody can see.
        .env("GIT_TERMINAL_PROMPT", "0");
    no_window(&mut cmd);
    match cmd.output().await {
        Ok(out) => GitOut {
            ok: out.status.success(),
            stdout: String::from_utf8_lossy(&out.stdout).into_owned(),
            stderr: String::from_utf8_lossy(&out.stderr).trim().to_string(),
        },
        Err(e) => GitOut { ok: false, stdout: String::new(), stderr: format!("could not run git: {e}") },
    }
}

#[derive(Serialize, Debug, PartialEq)]
pub struct GitFile {
    /// Relative to the open folder.
    path: String,
    /// One-letter summary for the file tree: M, A, D, R, C, U, ? or !!.
    status: String,
    /// Staged state (porcelain column X). ' ' means nothing staged.
    index: String,
    /// Unstaged state (porcelain column Y). ' ' means no unstaged changes.
    worktree: String,
}

/// Parses `git status --porcelain -z`, stripping `prefix` (the open folder's
/// path inside the repository) so paths are relative to the open folder.
fn parse_status(output: &str, prefix: &str) -> Vec<GitFile> {
    let mut files = Vec::new();
    let mut parts = output.split('\0');
    while let Some(entry) = parts.next() {
        if entry.len() < 4 {
            continue;
        }
        let (x, y) = (&entry[0..1], &entry[1..2]);
        // Renames and copies are followed by the original path.
        if x == "R" || x == "C" {
            parts.next();
        }
        let path = entry[3..].strip_prefix(prefix).unwrap_or(&entry[3..]).to_string();
        let status = match (x, y) {
            ("?", "?") => "?",
            ("!", "!") => "!!",
            _ if x == "U" || y == "U" || (x == "A" && y == "A") || (x == "D" && y == "D") => "U",
            _ if y != " " => y,
            _ => x,
        };
        files.push(GitFile { path, status: status.to_string(), index: x.to_string(), worktree: y.to_string() });
    }
    files
}

#[tauri::command]
pub async fn git_status(dir: String) -> Vec<GitFile> {
    let prefix = git(&dir, &["rev-parse", "--show-prefix"]).await;
    if !prefix.ok {
        return Vec::new();
    }
    let out = git(&dir, &["status", "--porcelain", "-z", "--", "."]).await;
    if !out.ok {
        return Vec::new();
    }
    parse_status(&out.stdout, prefix.stdout.trim())
}

#[tauri::command]
pub async fn git_branch(dir: String) -> Option<String> {
    let out = git(&dir, &["rev-parse", "--abbrev-ref", "HEAD"]).await;
    let branch = out.stdout.trim();
    (out.ok && !branch.is_empty()).then(|| branch.to_string())
}

#[derive(Serialize)]
pub struct LogEntry {
    hash: String,
    message: String,
}

#[tauri::command]
pub async fn git_log(dir: String) -> Vec<LogEntry> {
    let out = git(&dir, &["log", "--oneline", "-10"]).await;
    if !out.ok {
        return Vec::new();
    }
    out.stdout
        .lines()
        .filter(|l| !l.is_empty())
        .map(|l| {
            let (hash, message) = l.split_once(' ').unwrap_or((l, ""));
            LogEntry { hash: hash.to_string(), message: message.to_string() }
        })
        .collect()
}

#[tauri::command]
pub async fn git_add(dir: String, file_path: String) -> bool {
    git(&dir, &["add", "--", &file_path]).await.ok
}

#[tauri::command]
pub async fn git_unstage(dir: String, file_path: String) -> bool {
    if git(&dir, &["restore", "--staged", "--", &file_path]).await.ok {
        return true;
    }
    // `git restore --staged` fails before the first commit exists.
    git(&dir, &["rm", "--cached", "-q", "--", &file_path]).await.ok
}

#[tauri::command]
pub async fn git_commit(dir: String, message: String) -> String {
    let out = git(&dir, &["commit", "-m", &message]).await;
    if !out.ok {
        let reason = if out.stderr.is_empty() { out.stdout.trim().to_string() } else { out.stderr };
        return format!("Commit failed: {reason}");
    }
    out.stdout.lines().next().map(str::to_string).unwrap_or_else(|| "Commit successful".into())
}

#[tauri::command]
pub async fn git_diff(dir: String, file_path: String, staged: bool) -> String {
    let args: &[&str] = if staged { &["diff", "--cached", "--", &file_path] } else { &["diff", "--", &file_path] };
    let out = git(&dir, args).await;
    if !out.ok {
        return format!("Diff failed: {}", out.stderr);
    }
    let diff = out.stdout.trim();
    if diff.is_empty() { "(no changes)".into() } else { diff.to_string() }
}

#[derive(serde::Deserialize)]
pub struct Login {
    kind: String,
    host: String,
    user: String,
    password: String,
}

#[derive(Serialize)]
pub struct LoginNeeded {
    kind: &'static str,
    host: String,
}

#[derive(Serialize)]
pub struct SyncResult {
    ok: bool,
    message: String,
    needs: Option<LoginNeeded>,
}

/// Answers a password question from git or ssh. Both run this program again
/// with the question as its argument and the answers in the environment.
/// Only questions about the host the user typed the password for are answered.
pub fn askpass(question: &str, kind: &str, host: &str, user: &str, password: &str) -> Option<String> {
    let for_host = || {
        let url = question.split('\'').nth(1)?;
        let rest = url.strip_prefix("https://").or_else(|| url.strip_prefix("http://"))?;
        let authority = rest.split('/').next()?;
        Some(authority.rsplit('@').next()? == host)
    };
    match kind {
        "https" if question.starts_with("Username for ") && for_host() == Some(true) => Some(user.into()),
        "https" if question.starts_with("Password for ") && for_host() == Some(true) => Some(password.into()),
        "ssh" if question.starts_with("Enter passphrase for ") => Some(password.into()),
        "ssh" if question.contains(&format!("@{host}'s password")) => Some(password.into()),
        _ => None,
    }
}

/// Runs as the password helper if git or ssh started this program as one.
pub fn run_as_askpass() -> bool {
    let Ok(kind) = std::env::var("PATCH_ASKPASS") else { return false };
    let var = |k: &str| std::env::var(k).unwrap_or_default();
    let question = std::env::args().nth(1).unwrap_or_default();
    match askpass(&question, &kind, &var("PATCH_ASKPASS_HOST"), &var("PATCH_ASKPASS_USER"), &var("PATCH_ASKPASS_PASSWORD")) {
        Some(answer) => println!("{answer}"),
        None => std::process::exit(1),
    }
    true
}

/// What kind of login a failed push or pull needs, if that is why it failed.
fn login_kind(stderr: &str) -> Option<&'static str> {
    let has = |list: &[&str]| list.iter().any(|t| stderr.contains(t));
    if has(&["could not read Username", "could not read Password", "Authentication failed", "terminal prompts disabled", "unable to read askpass"]) {
        Some("https")
    } else if has(&["Permission denied (", "Enter passphrase", "ssh_askpass"]) {
        Some("ssh")
    } else {
        None
    }
}

/// The host in a remote's address: `https://host/x`, `ssh://git@host/x` or `git@host:x`.
fn remote_host(url: &str) -> String {
    let rest = url.split_once("://").map(|(_, r)| r);
    let authority = match rest {
        Some(r) => r.split('/').next().unwrap_or(""),
        None => url.split(':').next().unwrap_or(""),
    };
    let host = authority.rsplit('@').next().unwrap_or("");
    let ssh = rest.is_none() || url.starts_with("ssh://");
    if ssh { host.split(':').next().unwrap_or("").to_string() } else { host.to_string() }
}

async fn sync(dir: &str, action: &str, login: Option<Login>) -> SyncResult {
    let name = if action == "push" { "Push" } else { "Pull" };
    let fail = |message: String, needs| SyncResult { ok: false, message, needs };
    let exe = match std::env::current_exe() {
        Ok(exe) => exe,
        Err(e) => return fail(format!("{name} failed: {e}"), None),
    };
    let mut cmd = tokio::process::Command::new("git");
    cmd.current_dir(dir)
        .stdin(Stdio::null())
        .kill_on_drop(true)
        // The messages and questions are matched below, so keep them in English.
        .env("LC_ALL", "C")
        .env("GIT_MERGE_AUTOEDIT", "no")
        .env("GIT_TERMINAL_PROMPT", "0")
        .env("GIT_ASKPASS", &exe)
        .env("SSH_ASKPASS", &exe)
        .env("SSH_ASKPASS_REQUIRE", "force")
        // Answers nothing unless there is a login, so nothing asks in a terminal.
        .env("PATCH_ASKPASS", "none");
    if let Some(login) = &login {
        cmd.env("PATCH_ASKPASS", &login.kind)
            .env("PATCH_ASKPASS_HOST", &login.host)
            .env("PATCH_ASKPASS_USER", &login.user)
            .env("PATCH_ASKPASS_PASSWORD", &login.password);
        if login.kind == "https" {
            // Skip saved logins: they were just refused.
            cmd.args(["-c", "credential.helper="]);
        }
    }
    cmd.arg(action);
    no_window(&mut cmd);
    let out = match cmd.output().await {
        Ok(out) => out,
        Err(e) => return fail(format!("{name} failed: could not run git: {e}"), None),
    };
    if out.status.success() {
        let stdout = String::from_utf8_lossy(&out.stdout);
        let last = stdout.trim().lines().last().filter(|_| action == "pull").map(str::to_string);
        return SyncResult { ok: true, message: last.unwrap_or_else(|| format!("{name} successful")), needs: None };
    }
    let stderr = String::from_utf8_lossy(&out.stderr).trim().to_string();
    let Some(kind) = login_kind(&stderr) else { return fail(format!("{name} failed: {stderr}"), None) };
    let branch = git(dir, &["rev-parse", "--abbrev-ref", "HEAD"]).await.stdout.trim().to_string();
    let remote = git(dir, &["config", &format!("branch.{branch}.remote")]).await.stdout.trim().to_string();
    let remote = if remote.is_empty() { "origin" } else { &remote };
    let mut args = vec!["remote", "get-url"];
    if action == "push" {
        args.push("--push");
    }
    args.push(remote);
    let host = remote_host(git(dir, &args).await.stdout.trim());
    let message = if login.is_some() { "That login was not accepted".to_string() } else { format!("{name} needs a login") };
    fail(format!("{message}: {}", stderr.lines().last().unwrap_or("")), Some(LoginNeeded { kind, host }))
}

#[tauri::command]
pub async fn git_push(dir: String, login: Option<Login>) -> SyncResult {
    sync(&dir, "push", login).await
}

#[tauri::command]
pub async fn git_pull(dir: String, login: Option<Login>) -> SyncResult {
    sync(&dir, "pull", login).await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn splits_staged_and_unstaged_columns() {
        let out = "M  staged.rs\0 M unstaged.rs\0MM both.rs\0?? new.rs\0R  sub/new name.rs\0sub/old.rs\0";
        let files = parse_status(out, "sub/");
        let get = |p: &str| files.iter().find(|f| f.path == p).unwrap();
        assert_eq!((get("staged.rs").index.as_str(), get("staged.rs").worktree.as_str()), ("M", " "));
        assert_eq!((get("unstaged.rs").index.as_str(), get("unstaged.rs").worktree.as_str()), (" ", "M"));
        assert_eq!(get("both.rs").status, "M");
        assert_eq!(get("new.rs").status, "?");
        assert_eq!(get("new name.rs").status, "R");
        assert_eq!(files.len(), 5);
    }

    #[test]
    fn passwords_only_go_to_their_host() {
        let ask = |q: &str, kind: &str| askpass(q, kind, "github.com", "me", "pw");
        assert_eq!(ask("Username for 'https://github.com': ", "https").as_deref(), Some("me"));
        assert_eq!(ask("Password for 'https://me@github.com': ", "https").as_deref(), Some("pw"));
        assert_eq!(ask("Password for 'https://me@evil.com': ", "https"), None);
        assert_eq!(ask("Password for 'https://github.com@evil.com': ", "https"), None);
        assert_eq!(ask("Password for 'https://evil.com/github.com': ", "https"), None);
        assert_eq!(ask("Enter passphrase for key '/home/me/.ssh/id': ", "ssh").as_deref(), Some("pw"));
        assert_eq!(ask("Are you sure you want to continue connecting (yes/no)? ", "ssh"), None);
        assert_eq!(remote_host("https://me@github.com:8443/a/b.git"), "github.com:8443");
        assert_eq!(remote_host("git@github.com:a/b.git"), "github.com");
        assert_eq!(remote_host("ssh://git@host:22/a"), "host");
    }
}
