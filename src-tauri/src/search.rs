use std::path::Path;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use globset::{GlobBuilder, GlobSet, GlobSetBuilder};
use ignore::{WalkBuilder, WalkState};
use regex::{Regex, RegexBuilder};
use serde::{Deserialize, Serialize};

use crate::util::{err, path_str};

const MAX_RESULTS: usize = 1000;
const MAX_FILE_SIZE: u64 = 20 * 1024 * 1024;

#[derive(Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct SearchOptions {
    is_regex: Option<bool>,
    match_case: Option<bool>,
    whole_word: Option<bool>,
    exclude_pattern: Option<String>,
    context_lines: Option<usize>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SearchResult {
    path: String,
    name: String,
    line: usize,
    /// 1-based, in UTF-16 units like Monaco columns.
    column: usize,
    line_content: String,
    match_length: usize,
    #[serde(skip_serializing_if = "Option::is_none")]
    before_context: Option<Vec<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    after_context: Option<Vec<String>>,
}

/// A comma-separated list of patterns. Entries with glob characters are
/// globs; plain words match as case-insensitive substrings of the path.
struct PathFilter {
    globs: GlobSet,
    words: Vec<String>,
}

impl PathFilter {
    fn parse(spec: &str) -> Result<Option<Self>, String> {
        let mut builder = GlobSetBuilder::new();
        let mut words = Vec::new();
        let mut any = false;
        for part in spec.split(',').map(str::trim).filter(|p| !p.is_empty()) {
            any = true;
            if part.contains(['*', '?', '[', '{']) {
                builder.add(GlobBuilder::new(part).case_insensitive(true).literal_separator(false).build().map_err(err)?);
            } else {
                words.push(part.to_lowercase());
            }
        }
        if !any {
            return Ok(None);
        }
        Ok(Some(Self { globs: builder.build().map_err(err)?, words }))
    }

    fn matches(&self, rel: &str, name: &str) -> bool {
        if self.globs.is_match(name) || self.globs.is_match(rel) {
            return true;
        }
        let rel = rel.to_lowercase();
        self.words.iter().any(|w| rel.contains(w.as_str()))
    }
}

fn relative(root: &Path, path: &Path) -> String {
    path_str(path.strip_prefix(root).unwrap_or(path)).replace('\\', "/")
}

fn utf16_len(s: &str) -> usize {
    s.encode_utf16().count()
}

fn search_file(path: &Path, regex: &Regex, ctx: usize, count: &AtomicUsize, out: &Mutex<Vec<SearchResult>>) -> bool {
    match std::fs::metadata(path) {
        Ok(m) if m.len() <= MAX_FILE_SIZE => {}
        _ => return true,
    }
    let Ok(bytes) = std::fs::read(path) else { return true };
    // Skip binary files, as ripgrep does.
    if bytes[..bytes.len().min(8192)].contains(&0) {
        return true;
    }
    let text = String::from_utf8_lossy(&bytes);
    if !regex.is_match(&text) {
        return true;
    }
    let lines: Vec<&str> = text.split('\n').collect();
    let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let path_s = path_str(path);
    let mut found = Vec::new();
    for (i, &line) in lines.iter().enumerate() {
        let line = line.strip_suffix('\r').unwrap_or(line);
        for m in regex.find_iter(line) {
            if count.fetch_add(1, Ordering::Relaxed) >= MAX_RESULTS {
                out.lock().unwrap().extend(found);
                return false;
            }
            let (before, after) = if ctx > 0 {
                let b = lines[i.saturating_sub(ctx)..i].iter().map(|s| s.trim_end_matches('\r').to_string()).collect();
                let a = lines[(i + 1).min(lines.len())..(i + 1 + ctx).min(lines.len())]
                    .iter()
                    .map(|s| s.trim_end_matches('\r').to_string())
                    .collect();
                (Some(b), Some(a))
            } else {
                (None, None)
            };
            found.push(SearchResult {
                path: path_s.clone(),
                name: name.clone(),
                line: i + 1,
                column: utf16_len(&line[..m.start()]) + 1,
                line_content: line.trim().to_string(),
                match_length: utf16_len(m.as_str()),
                before_context: before,
                after_context: after,
            });
        }
    }
    out.lock().unwrap().extend(found);
    true
}

fn search(root: &str, query: &str, pattern: &str, opts: SearchOptions) -> Result<Vec<SearchResult>, String> {
    if query.is_empty() {
        return Ok(Vec::new());
    }
    let mut source = if opts.is_regex.unwrap_or(false) { query.to_string() } else { regex::escape(query) };
    if opts.whole_word.unwrap_or(false) {
        source = format!(r"\b(?:{source})\b");
    }
    let regex = RegexBuilder::new(&source)
        .case_insensitive(!opts.match_case.unwrap_or(false))
        .build()
        .map_err(err)?;
    let include = PathFilter::parse(pattern)?;
    let exclude = Arc::new(PathFilter::parse(opts.exclude_pattern.as_deref().unwrap_or(""))?);
    let ctx = opts.context_lines.unwrap_or(0).min(20);

    let root_path = Path::new(root).to_path_buf();
    let filter_root = root_path.clone();
    let walker = WalkBuilder::new(&root_path)
        .hidden(true)
        .git_ignore(true)
        .git_exclude(true)
        .ignore(true)
        .filter_entry(move |e| {
            if e.file_name() == "node_modules" {
                return false;
            }
            match exclude.as_ref() {
                Some(ex) => !ex.matches(&relative(&filter_root, e.path()), &e.file_name().to_string_lossy()),
                None => true,
            }
        })
        .build_parallel();

    let count = AtomicUsize::new(0);
    let results = Mutex::new(Vec::new());
    walker.run(|| {
        let (regex, include, count, results, root_path) = (&regex, &include, &count, &results, &root_path);
        Box::new(move |entry| {
            let Ok(entry) = entry else { return WalkState::Continue };
            if !entry.file_type().is_some_and(|t| t.is_file()) {
                return WalkState::Continue;
            }
            let path = entry.path();
            if let Some(inc) = include {
                if !inc.matches(&relative(root_path, path), &entry.file_name().to_string_lossy()) {
                    return WalkState::Continue;
                }
            }
            if search_file(path, regex, ctx, count, results) { WalkState::Continue } else { WalkState::Quit }
        })
    });

    let mut results = results.into_inner().unwrap();
    results.sort_by(|a, b| a.path.cmp(&b.path).then(a.line.cmp(&b.line)).then(a.column.cmp(&b.column)));
    results.truncate(MAX_RESULTS);
    Ok(results)
}

#[tauri::command]
pub async fn fs_search_files(
    root_path: String,
    query: String,
    pattern: Option<String>,
    options: Option<SearchOptions>,
) -> Result<Vec<SearchResult>, String> {
    tauri::async_runtime::spawn_blocking(move || {
        search(&root_path, &query, pattern.as_deref().unwrap_or(""), options.unwrap_or_default())
    })
    .await
    .map_err(err)?
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(dir: &Path, query: &str, opts: SearchOptions) -> Vec<SearchResult> {
        search(&path_str(dir), query, "", opts).unwrap()
    }

    #[test]
    fn empty_match_regex_terminates_and_columns_are_utf16() {
        let dir = std::env::temp_dir().join(format!("patch-search-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("a.txt"), "héllo world\nsecond line\n").unwrap();
        // A pattern that can match the empty string used to hang the app.
        let r = run(&dir, "x*", SearchOptions { is_regex: Some(true), ..Default::default() });
        assert!(!r.is_empty());
        let r = run(&dir, "WORLD", SearchOptions::default());
        assert_eq!(r.len(), 1);
        assert_eq!((r[0].line, r[0].column, r[0].match_length), (1, 7, 5));
        let r = run(&dir, "WORLD", SearchOptions { match_case: Some(true), ..Default::default() });
        assert!(r.is_empty());
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
