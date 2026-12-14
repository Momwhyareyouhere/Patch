//! Finds problems the editor can't find by itself: syntax errors in languages
//! Monaco doesn't check, and JavaScript imports that don't exist.
use std::path::{Component, Path, PathBuf};
use std::process::Stdio;
use std::time::Duration;

use regex::Regex;
use serde::Serialize;
use tokio::io::AsyncWriteExt;

use crate::util::no_window;

#[derive(Serialize, Debug, PartialEq)]
pub struct Found {
    line: u32,
    column: u32,
    message: String,
    warning: bool,
}

const PYTHON: &str = include_str!("check_python.py");

/// Replaced by the path of the checked file.
const PATH_ARG: &str = "<path>";

/// The programs that can check a language, and how they print a problem.
/// All of them only read the code and never run it.
fn checker(language: &str, content: &str) -> Option<(Vec<&'static str>, Vec<&'static str>, &'static str)> {
    Some(match language {
        "python" => (vec!["python3", "python"], vec!["-I", "-W", "ignore", "-c", PYTHON, PATH_ARG], r"(?m)^(?P<l>\d+):(?P<c>\d+): (?P<m>.+)$"),
        "shell" => {
            let first = content.lines().next().unwrap_or("");
            if first.starts_with("#!") && ["zsh", "fish", "csh", "ksh"].iter().any(|s| first.contains(s)) {
                return None;
            }
            (vec!["bash"], vec!["-n"], r"(?m)^\S*bash(?:\.exe)?: line (?P<l>\d+): (?P<m>.+)$")
        }
        "ruby" => (vec!["ruby"], vec!["--disable-gems", "-c", "-"], r"(?m)^(?:ruby: )?-:(?P<l>\d+): (?:syntax errors? found[^\n]*\n(?:[^\n^]*\n)*?[^\n^]*\^\S* )?(?P<m>.+)$"),
        "php" => (vec!["php"], vec!["-n", "-d", "display_errors=1", "-l"], r"(?m)^(?:PHP )?(?:Parse|Fatal) error:\s+(?P<m>.+) in .+ on line (?P<l>\d+)"),
        "go" => (vec!["gofmt"], vec!["-e"], r"(?m)^<standard input>:(?P<l>\d+):(?P<c>\d+): (?P<m>.+)$"),
        "rust" => (vec!["rustfmt"], vec!["--edition", "2021"], r"(?m)^error(?:\[\w+\])?: (?P<m>.+)\n\s*--> <stdin>:(?P<l>\d+):(?P<c>\d+)"),
        "lua" => (vec!["luac", "luac5.4", "luac5.3"], vec!["-p", "-"], r"(?m)^luac[\d.]*: stdin:(?P<l>\d+): (?P<m>.+)$"),
        _ => return None,
    })
}

async fn run(program: &str, args: &[String], content: &str) -> Option<String> {
    let mut cmd = tokio::process::Command::new(program);
    // Run outside the project, so nothing in it can affect the check.
    cmd.args(args)
        .current_dir(std::env::temp_dir())
        .env("LC_ALL", "C")
        .env_remove("BASH_ENV")
        .env_remove("RUBYOPT")
        .env_remove("LUA_INIT")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true);
    no_window(&mut cmd);
    let mut child = cmd.spawn().ok()?;
    let mut stdin = child.stdin.take()?;
    let content = content.to_string();
    // Written from a task, since a checker can start printing before it has read everything.
    tauri::async_runtime::spawn(async move {
        let _ = stdin.write_all(content.as_bytes()).await;
    });
    let out = tokio::time::timeout(Duration::from_secs(5), child.wait_with_output()).await.ok()?.ok()?;
    Some(format!("{}\n{}", String::from_utf8_lossy(&out.stderr), String::from_utf8_lossy(&out.stdout)))
}

#[tauri::command]
pub async fn check_syntax(file_path: String, language: String, content: String) -> Vec<Found> {
    if content.len() > 1_000_000 {
        return Vec::new();
    }
    if language == "c" || language == "cpp" {
        return check_c(Path::new(&file_path), &content).await;
    }
    if let Some((programs, args, pattern)) = checker(&language, &content) {
        let Ok(re) = Regex::new(pattern) else { return Vec::new() };
        for program in programs {
            let args: Vec<String> = args.iter().map(|a| if *a == PATH_ARG { file_path.clone() } else { a.to_string() }).collect();
            let Some(output) = run(program, &args, &content).await else { continue };
            let found = matches(&re, &output);
            if language == "lua" && !found.is_empty() {
                return check_luajit(&content, found).await;
            }
            if language == "python" {
                return with_ruff(&content, found).await;
            }
            return found;
        }
    }
    tauri::async_runtime::spawn_blocking(move || check_built_in(&file_path, &language, &content)).await.unwrap_or_default()
}

impl Found {
    /// Makes the less serious findings warnings.
    fn graded(mut self) -> Self {
        let (message, warning) = grade(&self.message);
        self.message = message;
        self.warning = warning;
        self
    }
}

/// Removes Ruff's codes and tells whether a message is only a warning.
fn grade(message: &str) -> (String, bool) {
    let ruff = Regex::new(r"^(?P<code>[A-Z]+\d{3}) (?:\[\*\] )?(?P<m>.+)$").unwrap();
    if let Some(c) = ruff.captures(message) {
        return (c["m"].replace('`', "\""), matches!(&c["code"], "F401" | "F541" | "F811" | "F841" | "F842"));
    }
    // Build tools often know more folders than Patch does.
    let warning = message.starts_with("No module named") || message.ends_with(": No such file or directory") || message.ends_with("file not found");
    (message.to_string(), warning)
}

/// Adds what Ruff finds, if it is installed. It knows much more about Python.
async fn with_ruff(content: &str, mut found: Vec<Found>) -> Vec<Found> {
    let args = ["check", "--isolated", "--no-cache", "--output-format", "concise", "--select", "F", "--stdin-filename", "a.py", "-"];
    let args: Vec<String> = args.iter().map(|a| a.to_string()).collect();
    if let Some(output) = run("ruff", &args, content).await {
        let re = Regex::new(r"(?m)^a\.py:(?P<l>\d+):(?P<c>\d+): (?P<m>F\d{3} .+)$").unwrap();
        for item in matches(&re, &output) {
            // Names made with globals() can't be known.
            if item.message.starts_with("Undefined name") && content.contains("globals()") {
                continue;
            }
            if !found.iter().any(|f| (f.line, f.column) == (item.line, item.column)) {
                found.push(item);
            }
        }
    }
    found
}

/// LuaJIT knows more than standard Lua, so an error only counts if it agrees.
/// `load` reads the code without running it.
async fn check_luajit(content: &str, found: Vec<Found>) -> Vec<Found> {
    let code = "local ok = load(io.read('*a')); print(ok and 'fine' or 'wrong')";
    match run("luajit", &["-e".into(), code.into()], content).await {
        Some(out) if out.contains("fine") => Vec::new(),
        Some(_) => found,
        // Without LuaJIT there is no telling for code that is written for it.
        None if Regex::new(r#"\b(jit\.|require\s*\(?\s*["'](ffi|jit|bit)\b)"#).unwrap().is_match(content) => Vec::new(),
        None => found,
    }
}

fn matches(re: &Regex, output: &str) -> Vec<Found> {
    let number = |c: &regex::Captures, n: &str| c.name(n).and_then(|m| m.as_str().parse().ok()).unwrap_or(1);
    let mut found: Vec<Found> = Vec::new();
    for c in re.captures_iter(output).take(100) {
        let item = Found { line: number(&c, "l"), column: number(&c, "c"), message: c["m"].trim().to_string(), warning: false }.graded();
        if !found.contains(&item) {
            found.push(item);
        }
    }
    found
}

/// Checks C and C++ with the compiler, without building anything.
async fn check_c(file: &Path, content: &str) -> Vec<Found> {
    let ext = file.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
    // A `.h` file can be C++ too.
    let cpp = !matches!(ext.as_str(), "c" | "h") || (ext == "h" && Regex::new(r"(?m)^\s*(class|namespace|template)\b").unwrap().is_match(content));
    let mut args = vec!["-fsyntax-only".to_string(), "-w".into(), "-x".into(), if cpp { "c++" } else { "c" }.into()];
    if cpp {
        args.push("-std=c++20".into());
    }
    // Look for headers next to the file and in the folders above it, up to the project.
    if let Some(dir) = file.parent() {
        args.push(format!("-iquote{}", dir.display()));
        for folder in dir.ancestors().take(6) {
            for sub in ["include", "src"] {
                if folder.join(sub).is_dir() {
                    args.push(format!("-I{}", folder.join(sub).display()));
                }
            }
            args.push(format!("-iquote{}", folder.display()));
            if folder.join(".git").exists() {
                break;
            }
        }
    }
    args.push("-".into());
    let re = Regex::new(r"(?m)^<stdin>:(?P<l>\d+):(?P<c>\d+): (?:fatal )?error: (?P<m>.+)$").unwrap();
    for program in if cpp { ["g++", "clang++"] } else { ["gcc", "clang"] } {
        if let Some(output) = run(program, &args, content).await {
            return matches(&re, &output);
        }
    }
    Vec::new()
}

/// Checks that need no other program.
fn check_built_in(file_path: &str, language: &str, content: &str) -> Vec<Found> {
    let ext = Path::new(file_path).extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
    match language {
        "yaml" => return check_yaml(content),
        "sql" => return check_sql(content),
        "plaintext" if ext == "toml" => return check_toml(content),
        // Templates are not plain HTML or YAML.
        "html" if !matches!(ext.as_str(), "html" | "htm") || ["{{", "{%", "<%", "<?"].iter().any(|t| content.contains(t)) => {
            return Vec::new();
        }
        _ => {}
    }
    let grammar: tree_sitter::Language = match language {
        "python" => tree_sitter_python::LANGUAGE.into(),
        "shell" => tree_sitter_bash::LANGUAGE.into(),
        "java" => tree_sitter_java::LANGUAGE.into(),
        "go" => tree_sitter_go::LANGUAGE.into(),
        "rust" => tree_sitter_rust::LANGUAGE.into(),
        "ruby" => tree_sitter_ruby::LANGUAGE.into(),
        "php" => tree_sitter_php::LANGUAGE_PHP.into(),
        "lua" => tree_sitter_lua::LANGUAGE.into(),
        "html" => tree_sitter_html::LANGUAGE.into(),
        "kotlin" => tree_sitter_kotlin_ng::LANGUAGE.into(),
        "swift" => tree_sitter_swift::LANGUAGE.into(),
        "dart" => tree_sitter_dart::LANGUAGE.into(),
        _ => return Vec::new(),
    };
    // Only the text of old doctypes confuses the HTML grammar. Blank it out, keeping positions.
    let doctype = Regex::new(r"(?is)^\s*<!doctype[^>]*>").unwrap();
    let content = match doctype.find(content).filter(|_| language == "html") {
        Some(m) => {
            let blank: String = m.as_str().bytes().map(|b| if b == b'\n' { '\n' } else { ' ' }).collect();
            format!("{blank}{}", &content[m.end()..])
        }
        None => content.to_string(),
    };
    let mut parser = tree_sitter::Parser::new();
    if parser.set_language(&grammar).is_err() {
        return Vec::new();
    }
    let Some(tree) = parser.parse(&content, None) else { return Vec::new() };
    let mut found = Vec::new();
    let mut queue = vec![tree.root_node()];
    while let Some(node) = queue.pop() {
        if found.len() >= 20 {
            break;
        }
        if node.is_missing() || node.is_error() {
            let at = node.start_position();
            let message = if node.is_missing() { format!("Expected {}", node.kind()) } else { "Syntax error".to_string() };
            found.push(Found { line: at.row as u32 + 1, column: at.column as u32 + 1, message, warning: false });
        } else if node.has_error() {
            let mut cursor = node.walk();
            let mut children: Vec<_> = node.children(&mut cursor).collect();
            children.reverse();
            queue.extend(children);
        }
    }
    found
}

fn check_yaml(content: &str) -> Vec<Found> {
    use serde::Deserialize;
    if content.contains("{{-") || content.contains("{%") {
        return Vec::new();
    }
    // A file can hold several documents.
    for document in serde_yaml_ng::Deserializer::from_str(content) {
        if let Err(e) = serde::de::IgnoredAny::deserialize(document) {
            let (line, column) = e.location().map_or((1, 1), |l| (l.line() as u32, l.column() as u32));
            return vec![Found { line, column, message: e.to_string(), warning: false }];
        }
    }
    Vec::new()
}

/// SQL differs per database, so an error only counts if every kind has one.
fn check_sql(content: &str) -> Vec<Found> {
    use sqlparser::dialect::*;
    // Commands of database programs, procedures and templates are not plain SQL.
    let other = r"(?im)^\s*(\\|\.\w|delimiter\b|go\s*$|create\s+(or\s+replace\s+)?(definer\S*\s+)?(function|procedure|trigger|package|event)\b|do\b|copy\b|pragma\b)|\{\{|\{%";
    if Regex::new(other).unwrap().is_match(content) {
        return Vec::new();
    }
    let dialects: [&dyn Dialect; 6] = [
        &PostgreSqlDialect {}, &GenericDialect {}, &MySqlDialect {}, &SQLiteDialect {}, &MsSqlDialect {}, &DuckDbDialect {},
    ];
    let mut first = None;
    for dialect in dialects {
        match sqlparser::parser::Parser::parse_sql(dialect, content) {
            Ok(_) => return Vec::new(),
            Err(e) => first = first.or(Some(e.to_string())),
        }
    }
    let text = first.unwrap_or_default();
    let place = Regex::new(r"(?s)^sql parser error: (?P<m>.+?) at Line: (?P<l>\d+), Column: (?P<c>\d+)").unwrap();
    let mut found = matches(&place, &text);
    if found.is_empty() {
        let last = content.trim_end().lines().count().max(1) as u32;
        found.push(Found { line: last, column: 1, message: text.trim_start_matches("sql parser error: ").to_string(), warning: false });
    }
    found
}

fn check_toml(content: &str) -> Vec<Found> {
    let Err(e) = content.parse::<toml::Table>() else { return Vec::new() };
    let at = e.span().map(|s| s.start.min(content.len())).unwrap_or(0);
    let before = content.get(..at).unwrap_or("");
    vec![Found {
        line: before.matches('\n').count() as u32 + 1,
        column: before.rsplit('\n').next().unwrap_or("").chars().count() as u32 + 1,
        message: e.message().replace('\n', ", "),
        warning: false,
    }]
}

#[derive(Serialize, Debug)]
pub struct ProjectProblem {
    file_path: String,
    line: u32,
    column: u32,
    message: String,
    severity: &'static str,
}

#[derive(Serialize)]
pub struct ProjectResult {
    problems: Vec<ProjectProblem>,
    /// Languages that were not checked because the folder is not trusted.
    needs_trust: Vec<String>,
    /// Checks that could not run, and why.
    failed: Vec<String>,
}

/// Checks a whole project. The checkers of some languages can run code from the
/// project (build scripts, for example), so they need the user's trust first.
#[tauri::command]
pub async fn check_project(root: String, trusted: bool) -> ProjectResult {
    let root = PathBuf::from(root);
    let mut result = ProjectResult { problems: Vec::new(), needs_trust: Vec::new(), failed: Vec::new() };
    let has = |f: &str| root.join(f).exists();
    let local = |tool: &str| {
        let name = if cfg!(windows) { format!("{tool}.cmd") } else { tool.to_string() };
        let path = root.join("node_modules").join(".bin").join(name);
        path.exists().then(|| path.to_string_lossy().into_owned())
    };
    let mut jobs: Vec<(&str, PathBuf, Vec<String>, Vec<&str>, &str)> = Vec::new();
    if has("tsconfig.json") {
        if let Some(tsc) = local("tsc") {
            jobs.push(("TypeScript", root.clone(), vec![tsc, "tsc".into()], vec!["--noEmit", "--pretty", "false"],
                r"(?m)^(?P<f>[^\s(][^(\n]*)\((?P<l>\d+),(?P<c>\d+)\): (?P<s>error|warning) (?P<m>.+)$"));
        }
    }
    for dir in [root.clone(), root.join("src-tauri")] {
        if dir.join("Cargo.toml").exists() {
            jobs.push(("Rust", dir, vec!["cargo".into()], vec!["check", "--quiet", "--message-format=short"],
                r"(?m)^(?P<f>[^\s:](?:[A-Za-z]?:)?[^:\n]*):(?P<l>\d+):(?P<c>\d+): (?P<s>error|warning)(?:\[\w+\])?: (?P<m>.+)$"));
        }
    }
    if has("go.mod") {
        jobs.push(("Go", root.clone(), vec!["go".into()], vec!["vet", "./..."],
            r"(?m)^(?:vet: )?(?P<f>[^\s#:][^:\n]*\.go):(?P<l>\d+):(?P<c>\d+): (?P<m>.+)$"));
    }
    {
        jobs.push(("Python", root.clone(), vec!["ruff".into()], vec!["check", "--output-format", "concise", "--isolated", "--no-cache", "--select", "E9,F", "."],
            r"(?m)^(?P<f>[^\s:](?:[A-Za-z]?:)?[^:\n]*):(?P<l>\d+):(?P<c>\d+): (?P<m>.+)$"));
    }
    for (name, dir, programs, args, pattern) in jobs {
        // Ruff only reads the code.
        if name != "Python" && !trusted {
            result.needs_trust.push(name.into());
            continue;
        }
        let limit = if name == "Python" { 20 } else { 300 };
        for program in programs {
            let mut cmd = tokio::process::Command::new(&program);
            cmd.args(&args).current_dir(&dir).stdin(Stdio::null()).kill_on_drop(true).env("NO_COLOR", "1").env("CARGO_TERM_COLOR", "never").env("CARGO_BUILD_JOBS", "2");
            no_window(&mut cmd);
            let out = match tokio::time::timeout(Duration::from_secs(limit), cmd.output()).await {
                Err(_) => {
                    if name != "Python" {
                        result.failed.push(format!("{name} took too long to check"));
                    }
                    break;
                }
                Ok(Err(_)) => continue,
                Ok(Ok(out)) => out,
            };
            let text = format!("{}\n{}", String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&out.stderr));
            let before = result.problems.len();
            if let Ok(re) = Regex::new(pattern) {
                for c in re.captures_iter(&text).take(500) {
                    let (message, warning) = grade(c["m"].trim());
                    result.problems.push(ProjectProblem {
                        file_path: clean(&dir.join(&c["f"])).to_string_lossy().into_owned(),
                        line: c["l"].parse().unwrap_or(1),
                        column: c["c"].parse().unwrap_or(1),
                        message,
                        severity: if warning || c.name("s").is_some_and(|s| s.as_str() == "warning") { "warning" } else { "error" },
                    });
                }
            }
            if !out.status.success() && result.problems.len() == before {
                // It failed for a reason other than problems in the code.
                let reason = text.lines().map(str::trim).find(|l| !l.is_empty()).unwrap_or("unknown error").to_string();
                result.failed.push(format!("{name}: {}", crate::util::truncate_chars(&reason, 200)));
            }
            break;
        }
    }
    result
}

/// The imports of a JavaScript or TypeScript file that don't exist.
#[tauri::command]
pub async fn check_imports(file_path: String, imports: Vec<String>) -> Vec<String> {
    let Some(dir) = Path::new(&file_path).parent().map(Path::to_path_buf) else { return Vec::new() };
    tauri::async_runtime::spawn_blocking(move || {
        imports.into_iter().take(500).filter(|i| !exists(&dir, i)).collect()
    })
    .await
    .unwrap_or_default()
}

fn clean(path: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for c in path.components() {
        match c {
            Component::ParentDir => {
                out.pop();
            }
            Component::CurDir => {}
            c => out.push(c),
        }
    }
    out
}

/// Whether `path` exists, with or without its extension.
fn file_exists(path: &Path) -> bool {
    if path.exists() {
        return true;
    }
    let (Some(parent), Some(name)) = (path.parent(), path.file_name()) else { return false };
    let name = name.to_string_lossy();
    let mut starts = vec![format!("{name}.")];
    // TypeScript imports `a.ts` as `a.js`.
    for ext in [".js", ".jsx", ".mjs", ".cjs"] {
        if let Some(stem) = name.strip_suffix(ext) {
            starts.push(format!("{stem}."));
        }
    }
    let Ok(entries) = std::fs::read_dir(parent) else { return false };
    entries.flatten().any(|e| {
        let n = e.file_name();
        starts.iter().any(|s| n.to_string_lossy().starts_with(s.as_str()))
    })
}

const NODE: &[&str] = &[
    "assert", "async_hooks", "buffer", "child_process", "cluster", "console", "constants", "crypto", "dgram",
    "diagnostics_channel", "dns", "domain", "events", "fs", "http", "http2", "https", "inspector", "module", "net", "os",
    "path", "perf_hooks", "process", "punycode", "querystring", "readline", "repl", "stream", "string_decoder", "sys",
    "timers", "tls", "trace_events", "tty", "url", "util", "v8", "vm", "wasi", "worker_threads", "zlib",
];

/// True unless the import is certainly missing.
fn exists(dir: &Path, import: &str) -> bool {
    let import = import.split('?').next().unwrap_or("");
    if import == "." || import == ".." || import.starts_with("./") || import.starts_with("../") {
        return file_exists(&clean(&dir.join(import)));
    }
    let mut parts = import.split('/');
    let first = parts.next().unwrap_or("");
    // Absolute paths, URLs (and node:fs) and the usual shortcuts of build tools.
    if first.is_empty() || import.contains(':') || first == "@" || first.starts_with(['#', '~', '$', '!']) || NODE.contains(&first) {
        return true;
    }
    let package = match (first.starts_with('@'), parts.next()) {
        (true, Some(second)) => format!("{first}/{second}"),
        (true, None) => return true,
        _ => first.to_string(),
    };
    let types = package.trim_start_matches('@').replace('/', "__");
    let mut installed = false;
    let mut described = false;
    for folder in dir.ancestors() {
        let modules = folder.join("node_modules");
        if modules.is_dir() {
            installed = true;
            if modules.join(&package).exists() || modules.join("@types").join(&types).exists() {
                return true;
            }
        }
        if folder.join(".pnp.cjs").exists() {
            return true;
        }
        let text = |name: &str| std::fs::read_to_string(folder.join(name)).unwrap_or_default();
        if let Ok(own) = serde_json::from_str::<serde_json::Value>(&text("package.json")) {
            described = true;
            let listed = ["dependencies", "devDependencies", "peerDependencies", "optionalDependencies"]
                .iter()
                .any(|d| !own[*d][&package].is_null() || !own[*d][format!("@types/{types}")].is_null());
            if own["name"] == package.as_str() || (listed && !installed) || !own["workspaces"].is_null() && !installed {
                return true;
            }
        }
        let Ok(entries) = std::fs::read_dir(folder) else { continue };
        for entry in entries.flatten() {
            let name = entry.file_name().to_string_lossy().into_owned();
            let config = ((name.starts_with("tsconfig") || name.starts_with("jsconfig") || name.starts_with("deno.")) && name.contains(".json"))
                || name.contains(".config.")
                || name.starts_with(".babelrc");
            if !config {
                continue;
            }
            // Shortcuts for folders are set up in these files.
            let text = text(&name);
            if [format!("\"{first}"), format!("'{first}"), format!("{first}:")].iter().any(|t| text.contains(t.as_str()))
                || (text.contains("baseUrl") && (file_exists(&folder.join(first)) || file_exists(&folder.join("src").join(first))))
            {
                return true;
            }
        }
    }
    // Without installed packages or a list of them, there is no telling.
    !installed && !described
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_missing_imports() {
        let base = std::env::temp_dir().join(format!("patch-check-test-{}", std::process::id()));
        let dir = base.join("src");
        std::fs::create_dir_all(dir.join("sub")).unwrap();
        std::fs::write(dir.join("a.ts"), "").unwrap();
        assert!(exists(&dir, "react"), "nothing installed");
        std::fs::write(base.join("package.json"), r#"{"dependencies":{"react":"1"}}"#).unwrap();
        assert!(exists(&dir, "react") && !exists(&dir, "reakt"), "only listed");
        std::fs::create_dir_all(base.join("node_modules/react")).unwrap();
        std::fs::create_dir_all(base.join("node_modules/@types/node")).unwrap();
        std::fs::write(base.join("tsconfig.json"), r#"{"paths":{"app/*":["src/*"]}}"#).unwrap();
        for ok in ["./a", "./a.js", "./a?raw", "./sub", "../src/a", "react", "react/jsx-runtime", "fs", "fs/promises", "node:test", "@/x", "app/a"] {
            assert!(exists(&dir, ok), "{ok}");
        }
        for missing in ["./b", "./a.css", "../a", "reakt", "@x/y"] {
            assert!(!exists(&dir, missing), "{missing}");
        }
        std::fs::remove_dir_all(&base).unwrap();
    }

    #[test]
    #[ignore = "needs python, bash, gofmt, rustfmt, luac, luajit, ruby, php and gcc"]
    fn finds_syntax_errors() {
        let run = |l: &str, c: &str| tauri::async_runtime::block_on(check_syntax(format!("/x/a.{l}"), l.into(), c.into()));
        let cases = [
            ("python", "x = 1\n", "x = 1\nif x\n  y\n"),
            ("python", "import os, json\nprint(os, json)\nfor i in [1]: print(i)\n", "x = 1\nprint(hello.py)\n"),
            ("python", "try:\n  import gone1\nexcept ImportError:\n  gone1 = None\nprint(__file__, gone1)\n", "x = 1\nimport gone_module\n"),
            ("shell", "echo hi\n", "echo hi\nif true; then\n"),
            ("go", "package a\n", "package a\nfunc {\n"),
            ("rust", "mod other;\nfn a() {}\n", "fn a() {\n  let = 1;\n}\n"),
            ("lua", "x = 1\n", "x = 1\nif x\n"),
            ("lua", "local ffi = require('ffi')\nlocal x = 10ULL\n", "x = 1\nlocal = 10ULL\n"),
            ("ruby", "x = 1\n", "x = 1\ndef (\n"),
            ("php", "<?php\n$x = 1;\n", "<?php\n$x = ;\n"),
            ("c", "#include <stdio.h>\nint main(void) { return 0; }\n", "int a;\nint main(void) { return b; }\n"),
            ("cpp", "#include <vector>\nint main() { std::vector<int> v; }\n", "int a;\n#include \"gone.h\"\n"),
        ];
        for (lang, good, bad) in cases {
            assert_eq!(run(lang, good), [], "{lang}");
            let found = run(lang, bad);
            assert!(!found.is_empty() && found[0].line >= 2, "{lang}: {found:?}");
        }
    }

    #[test]
    fn checks_without_other_programs() {
        let cases = [
            ("python", "a.py", "x = 1\n", "x = 1\ndef (:\n"),
            ("shell", "a.sh", "echo hi\n", "echo hi\nif true; then\n"),
            ("java", "A.java", "class A { int x = 1; }\n", "class A {\n  int = ;\n}\n"),
            ("go", "a.go", "package a\n", "package a\nfunc {\n"),
            ("rust", "a.rs", "fn a() {}\n", "fn a() {\n  let = 1;\n}\n"),
            ("ruby", "a.rb", "x = 1\n", "x = 1\ndef (\n"),
            ("php", "a.php", "<?php\n$x = 1;\n", "<?php\n$x = ;\n"),
            ("lua", "a.lua", "x = 1\n", "x = 1\nif x\n"),
            ("html", "a.html", "<p>hi<br><img src=a></p>\n", "<p>\n<div class=></p\n"),
            ("kotlin", "a.kt", "fun main() { val x = 1 }\n", "fun main() {\n val = \n}\n"),
            ("swift", "a.swift", "let x: Int = 1\n", "let x = 1\nfunc (\n"),
            ("dart", "a.dart", "void main() { var x = 1; }\n", "void main() {\n var = ;\n}\n"),
            ("sql", "a.sql", "select a from b where c = 1;\n", "select a from b;\nselect a, from b whre c = = 1;\n"),
            ("yaml", "a.yml", "a: 1\nb: [1, 2]\n", "a: 1\nb: [1, 2\nc: 3\n"),
            ("plaintext", "a.toml", "a = 1\n", "a = 1\nb = \n"),
        ];
        for (lang, file, good, bad) in cases {
            assert_eq!(check_built_in(file, lang, good), [], "{lang}");
            let found = check_built_in(file, lang, bad);
            assert!(!found.is_empty(), "{lang}");
        }
        assert_eq!(check_built_in("a.html", "html", "<p>{{ a < b }}\n"), []);
    }
}
