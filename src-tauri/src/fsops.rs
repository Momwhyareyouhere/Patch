use std::io::ErrorKind;
use std::path::{Path, PathBuf};

use base64::Engine;
use serde::Serialize;
use tauri::WebviewWindow;
use tauri_plugin_dialog::DialogExt;

use crate::util::{err, file_name, path_str};

#[derive(Serialize)]
pub struct FileNode {
    name: String,
    path: String,
    #[serde(rename = "type")]
    kind: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    children: Option<Vec<FileNode>>,
}

#[derive(Serialize)]
pub struct FileInfo {
    content: String,
    language: String,
    path: String,
    name: String,
    /// Not valid UTF-8: shown, but saving it would damage the file.
    #[serde(rename = "readOnly")]
    read_only: bool,
}

#[derive(Serialize)]
pub struct EntryRef {
    path: String,
    name: String,
}

async fn blocking<T: Send + 'static>(f: impl FnOnce() -> Result<T, String> + Send + 'static) -> Result<T, String> {
    tauri::async_runtime::spawn_blocking(f).await.map_err(err)?
}

#[tauri::command]
pub async fn dialog_open_folder(window: WebviewWindow) -> Result<Option<String>, String> {
    let (tx, rx) = tokio::sync::oneshot::channel();
    window.dialog().file().set_parent(&window).pick_folder(move |picked| {
        let _ = tx.send(picked);
    });
    let picked = rx.await.map_err(err)?;
    Ok(picked.and_then(|p| p.into_path().ok()).map(|p| path_str(&p)))
}

fn build_tree(dir: &Path, show_hidden: bool) -> std::io::Result<Vec<FileNode>> {
    let mut nodes = Vec::new();
    for entry in std::fs::read_dir(dir)? {
        let Ok(entry) = entry else { continue };
        let name = entry.file_name().to_string_lossy().into_owned();
        if (!show_hidden && name.starts_with('.')) || name == "node_modules" {
            continue;
        }
        let Ok(ft) = entry.file_type() else { continue };
        let path = entry.path();
        if ft.is_dir() {
            // An unreadable folder is left out, as before.
            let Ok(children) = build_tree(&path, show_hidden) else { continue };
            nodes.push(FileNode { name, path: path_str(&path), kind: "directory", children: Some(children) });
        } else {
            nodes.push(FileNode { name, path: path_str(&path), kind: "file", children: None });
        }
    }
    nodes.sort_by(|a, b| (a.kind != "directory").cmp(&(b.kind != "directory")).then_with(|| natural_cmp(&a.name, &b.name)));
    Ok(nodes)
}

/// Case-insensitive name order, like the old `localeCompare`.
fn natural_cmp(a: &str, b: &str) -> std::cmp::Ordering {
    a.to_lowercase().cmp(&b.to_lowercase()).then_with(|| a.cmp(b))
}

#[tauri::command]
pub async fn fs_get_file_tree(dir_path: String, show_hidden: Option<bool>) -> Result<Vec<FileNode>, String> {
    blocking(move || build_tree(Path::new(&dir_path), show_hidden.unwrap_or(false)).map_err(err)).await
}

pub fn language_for(path: &Path) -> &'static str {
    let name = file_name(path).to_lowercase();
    let ext = match path.extension() {
        Some(e) => format!(".{}", e.to_string_lossy().to_lowercase()),
        // Dotfiles such as `.env` or `.gitignore` have no extension.
        None => name.clone(),
    };
    match ext.as_str() {
        ".ts" | ".tsx" | ".mts" | ".cts" => "typescript",
        ".js" | ".jsx" | ".mjs" | ".cjs" => "javascript",
        ".json" => "json",
        ".html" | ".htm" | ".vue" | ".svelte" => "html",
        ".css" => "css",
        ".scss" => "scss",
        ".less" => "less",
        ".md" => "markdown",
        ".py" | ".pyw" | ".pyi" => "python",
        ".rs" => "rust",
        ".go" => "go",
        ".java" => "java",
        ".c" | ".h" => "c",
        ".cpp" | ".hpp" | ".cc" => "cpp",
        ".sql" => "sql",
        ".sh" | ".bash" => "shell",
        ".yaml" | ".yml" => "yaml",
        ".xml" | ".svg" => "xml",
        ".php" => "php",
        ".rb" => "ruby",
        ".swift" => "swift",
        ".kt" | ".kts" => "kotlin",
        ".dart" => "dart",
        ".lua" => "lua",
        ".pl" => "perl",
        ".r" => "r",
        ".png" | ".jpg" | ".jpeg" | ".gif" | ".ico" | ".webp" | ".bmp" => "image",
        _ => "plaintext",
    }
}

/// The language of a script without an extension, from its `#!` line.
fn language_of_script(content: &str) -> &'static str {
    let Some(line) = content.lines().next().filter(|l| l.starts_with("#!")) else { return "plaintext" };
    let program = line.rsplit(['/', ' ']).find(|w| !w.is_empty() && !w.starts_with('-')).unwrap_or("");
    match program.trim_end_matches(|c: char| c.is_ascii_digit() || c == '.') {
        "python" => "python",
        "sh" | "bash" | "dash" | "zsh" => "shell",
        "node" => "javascript",
        "ruby" => "ruby",
        "perl" => "perl",
        "lua" | "luajit" => "lua",
        "php" => "php",
        _ => "plaintext",
    }
}

fn image_mime(path: &Path) -> Option<&'static str> {
    let ext = path.extension()?.to_string_lossy().to_lowercase();
    Some(match ext.as_str() {
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "gif" => "image/gif",
        "ico" => "image/x-icon",
        "webp" => "image/webp",
        "bmp" => "image/bmp",
        _ => return None,
    })
}

#[tauri::command]
pub async fn fs_read_file(file_path: String) -> Result<FileInfo, String> {
    blocking(move || {
        let path = PathBuf::from(&file_path);
        let name = file_name(&path);
        if let Some(mime) = image_mime(&path) {
            let bytes = std::fs::read(&path).map_err(err)?;
            let data = base64::engine::general_purpose::STANDARD.encode(bytes);
            return Ok(FileInfo { content: format!("data:{mime};base64,{data}"), language: "image".into(), path: file_path, name, read_only: true });
        }
        let bytes = std::fs::read(&path).map_err(err)?;
        let (content, read_only) = match String::from_utf8(bytes) {
            Ok(text) => (text, false),
            Err(e) => (String::from_utf8_lossy(e.as_bytes()).into_owned(), true),
        };
        let language = match language_for(&path) {
            "plaintext" => language_of_script(&content),
            known => known,
        };
        Ok(FileInfo { content, language: language.into(), path: file_path, name, read_only })
    })
    .await
}

#[tauri::command]
pub async fn fs_write_file(file_path: String, content: String, expected: Option<String>) -> Result<bool, String> {
    if let Some(expected) = expected {
        // `expected` is what the editor last saw on disk. Refuse to overwrite anything else.
        let unchanged = match tokio::fs::read(&file_path).await {
            Ok(now) => now == expected.as_bytes() || now == content.as_bytes(),
            Err(e) if e.kind() == ErrorKind::NotFound => false,
            Err(e) => return Err(err(e)),
        };
        if !unchanged {
            return Err("CHANGED_ON_DISK".into());
        }
    }
    tokio::fs::write(&file_path, content).await.map_err(err)?;
    Ok(true)
}

#[tauri::command]
pub async fn fs_create_file(dir_path: String, name: String) -> Result<EntryRef, String> {
    if name.trim().is_empty() {
        return Err("File name is empty".into());
    }
    let path = Path::new(&dir_path).join(&name);
    if let Some(parent) = path.parent() {
        tokio::fs::create_dir_all(parent).await.map_err(err)?;
    }
    // create_new: never truncate a file that already exists.
    tokio::fs::OpenOptions::new().write(true).create_new(true).open(&path).await.map_err(|e| {
        if e.kind() == ErrorKind::AlreadyExists { format!("{name} already exists") } else { err(e) }
    })?;
    Ok(EntryRef { path: path_str(&path), name })
}

#[tauri::command]
pub async fn fs_create_directory(parent_path: String, name: String) -> Result<EntryRef, String> {
    if name.trim().is_empty() {
        return Err("Folder name is empty".into());
    }
    let path = Path::new(&parent_path).join(&name);
    tokio::fs::create_dir_all(&path).await.map_err(err)?;
    Ok(EntryRef { path: path_str(&path), name })
}

#[tauri::command]
pub async fn fs_rename_entry(old_path: String, new_name: String) -> Result<EntryRef, String> {
    let old = PathBuf::from(&old_path);
    let new = old.parent().unwrap_or(Path::new(".")).join(&new_name);
    if new != old && tokio::fs::symlink_metadata(&new).await.is_ok() {
        // rename() would silently replace the existing file.
        return Err(format!("{new_name} already exists"));
    }
    tokio::fs::rename(&old, &new).await.map_err(err)?;
    Ok(EntryRef { path: path_str(&new), name: new_name })
}

fn copy_recursive(src: &Path, dest: &Path) -> std::io::Result<()> {
    if std::fs::symlink_metadata(src)?.is_dir() {
        std::fs::create_dir_all(dest)?;
        for entry in std::fs::read_dir(src)? {
            let entry = entry?;
            copy_recursive(&entry.path(), &dest.join(entry.file_name()))?;
        }
    } else {
        std::fs::copy(src, dest)?;
    }
    Ok(())
}

#[tauri::command]
pub async fn fs_move_entry(src_path: String, dest_dir: String) -> Result<EntryRef, String> {
    blocking(move || {
        let src = PathBuf::from(&src_path);
        let name = file_name(&src);
        let dest = Path::new(&dest_dir).join(&name);
        if dest == src {
            return Ok(EntryRef { path: src_path, name });
        }
        if dest.starts_with(&src) {
            return Err("Cannot move a folder into itself".into());
        }
        if std::fs::symlink_metadata(&dest).is_ok() {
            return Err(format!("{name} already exists in the destination"));
        }
        if std::fs::rename(&src, &dest).is_err() {
            // rename() fails across drives: copy, then delete the original.
            copy_recursive(&src, &dest).map_err(err)?;
            if src.is_dir() { std::fs::remove_dir_all(&src) } else { std::fs::remove_file(&src) }.map_err(err)?;
        }
        Ok(EntryRef { path: path_str(&dest), name })
    })
    .await
}

#[tauri::command]
pub async fn fs_get_file_content(file_path: String) -> Result<String, String> {
    let bytes = tokio::fs::read(&file_path).await.map_err(err)?;
    String::from_utf8(bytes).map_err(|_| "This is not a UTF-8 text file".into())
}

/// "name.ext" → "name copy.ext", "name copy 2.ext", ... until the name is free.
fn free_copy_name(dest: &Path) -> PathBuf {
    if std::fs::symlink_metadata(dest).is_err() {
        return dest.to_path_buf();
    }
    let parent = dest.parent().unwrap_or(Path::new("."));
    let stem = dest.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
    let ext = dest.extension().map(|e| format!(".{}", e.to_string_lossy())).unwrap_or_default();
    (1..)
        .map(|i| parent.join(if i == 1 { format!("{stem} copy{ext}") } else { format!("{stem} copy {i}{ext}") }))
        .find(|p| std::fs::symlink_metadata(p).is_err())
        .unwrap()
}

/// Copies a file or folder. Returns the path actually written, which differs
/// from `dest` when `dest` already exists (pasting a file into its own folder
/// used to overwrite it).
#[tauri::command]
pub async fn fs_copy_file(src: String, dest: String) -> Result<String, String> {
    blocking(move || {
        let src = PathBuf::from(src);
        let dest = free_copy_name(Path::new(&dest));
        if dest.starts_with(&src) {
            return Err("Cannot copy a folder into itself".into());
        }
        if let Some(parent) = dest.parent() {
            std::fs::create_dir_all(parent).map_err(err)?;
        }
        copy_recursive(&src, &dest).map_err(err)?;
        Ok(path_str(&dest))
    })
    .await
}

#[tauri::command]
pub async fn fs_is_directory(path: String) -> bool {
    tokio::fs::metadata(&path).await.map(|m| m.is_dir()).unwrap_or(false)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn saving_never_overwrites_other_changes() {
        tauri::async_runtime::block_on(async {
            let dir = std::env::temp_dir().join(format!("patch-test-{}", std::process::id()));
            std::fs::create_dir_all(&dir).unwrap();
            let file = dir.join("a.txt");
            let path = path_str(&file);
            let save = |text: &str, expected: Option<&str>| fs_write_file(path.clone(), text.into(), expected.map(Into::into));

            std::fs::write(&file, "one").unwrap();
            assert!(save("two", Some("one")).await.is_ok());
            assert_eq!(save("three", Some("one")).await.unwrap_err(), "CHANGED_ON_DISK");
            assert_eq!(std::fs::read_to_string(&file).unwrap(), "two");
            assert!(save("three", None).await.is_ok());
            std::fs::remove_file(&file).unwrap();
            assert_eq!(save("four", Some("three")).await.unwrap_err(), "CHANGED_ON_DISK");

            std::fs::write(&file, [b'x', 0xe9]).unwrap();
            assert!(fs_read_file(path.clone()).await.unwrap().read_only);
            assert!(fs_get_file_content(path.clone()).await.is_err());
            std::fs::write(&file, "é").unwrap();
            assert!(!fs_read_file(path.clone()).await.unwrap().read_only);
            std::fs::remove_dir_all(&dir).unwrap();
        });
    }
}
