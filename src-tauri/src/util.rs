use std::fmt::Display;
use std::path::{Path, PathBuf};

pub fn err<E: Display>(e: E) -> String {
    e.to_string()
}

pub fn home() -> PathBuf {
    dirs::home_dir().unwrap_or_else(|| PathBuf::from("."))
}

pub fn path_str(p: &Path) -> String {
    p.to_string_lossy().into_owned()
}

pub fn file_name(p: &Path) -> String {
    p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default()
}

/// A command that runs `command` through the platform shell.
pub fn shell_command(command: &str) -> tokio::process::Command {
    #[cfg(windows)]
    let mut cmd = {
        let mut c = tokio::process::Command::new("cmd");
        c.args(["/C", command]);
        c
    };
    #[cfg(not(windows))]
    let mut cmd = {
        let mut c = tokio::process::Command::new("sh");
        c.args(["-c", command]);
        c
    };
    no_window(&mut cmd);
    cmd
}

/// Stops Windows from flashing a console window for background processes.
pub fn no_window(_cmd: &mut tokio::process::Command) {
    #[cfg(windows)]
    {
        _cmd.creation_flags(0x0800_0000);
    }
}

/// Truncates to at most `max` characters, noting how much was cut.
pub fn truncate_chars(s: &str, max: usize) -> String {
    let total = s.chars().count();
    if total <= max {
        return s.to_string();
    }
    let cut: String = s.chars().take(max).collect();
    format!("{cut}\n... (truncated {} chars)", total - max)
}

/// Writes through a temporary file so a crash never leaves a half-written file.
pub fn write_atomic(path: &Path, contents: &[u8]) -> std::io::Result<()> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let tmp = path.with_extension("tmp-patch");
    std::fs::write(&tmp, contents)?;
    std::fs::rename(&tmp, path)
}
