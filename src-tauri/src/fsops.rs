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
        ".py" => "python",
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
            return Ok(FileInfo { content: format!("data:{mime};base64,{data}"), language: "image".into(), path: file_path, name });
        }
        let bytes = std::fs::read(&path).map_err(err)?;
        let content = String::from_utf8(bytes).unwrap_or_else(|e| String::from_utf8_lossy(e.as_bytes()).into_owned());
        Ok(FileInfo { content, language: language_for(&path).into(), path: file_path, name })
    })
    .await
}

#[tauri::command]
pub async fn fs_write_file(file_path: String, content: String) -> Result<bool, String> {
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
pub async fn fs_delete_entry(entry_path: String) -> Result<bool, String> {
    let meta = match tokio::fs::symlink_metadata(&entry_path).await {
        Ok(m) => m,
        Err(e) if e.kind() == ErrorKind::NotFound => return Ok(true),
        Err(e) => return Err(err(e)),
    };
    if meta.is_dir() {
        tokio::fs::remove_dir_all(&entry_path).await.map_err(err)?;
    } else {
        tokio::fs::remove_file(&entry_path).await.map_err(err)?;
    }
    Ok(true)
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
    Ok(String::from_utf8(bytes).unwrap_or_else(|e| String::from_utf8_lossy(e.as_bytes()).into_owned()))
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
