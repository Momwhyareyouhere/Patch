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

#[tauri::command]
pub async fn git_push(dir: String) -> String {
    let out = git(&dir, &["push"]).await;
    if out.ok { "Push successful".into() } else { format!("Push failed: {}", out.stderr) }
}

#[tauri::command]
pub async fn git_pull(dir: String) -> String {
    let out = git(&dir, &["pull"]).await;
    if !out.ok {
        return format!("Pull failed: {}", out.stderr);
    }
    out.stdout.trim().lines().last().map(str::to_string).unwrap_or_else(|| "Pull successful".into())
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
}
