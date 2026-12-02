# Patch

A lightweight, fast code editor: a Rust backend (Tauri) with a Monaco Editor + React UI.

## Features

- File tree explorer with search, outline views, and file operations (copy/cut/paste/rename/delete)
- Multi-tab editing with Monaco (VS Code's editor)
- AI chat integration (OpenAI, Anthropic, Gemini, DeepSeek, OpenRouter, OpenCode, Ollama, plus custom providers)
- AI tool calling — read/write files, run commands, web search, and more
- Built-in terminal (xterm.js + a native Rust PTY) with multi-tab support
- Git integration (status, branch, log, stage, unstage, commit, push, pull, inline diff)
- Fast search & replace across files (ripgrep's engine; respects `.gitignore`) with regex, match case, whole word, include/exclude globs, and context lines
- Image preview
- Plugin system with extensible API
- Plugin detail tabs with rendered README, enable/disable toggle, and uninstall
- Command palette (`Ctrl+Shift+P`), go to line (`Ctrl+G`), Zen mode
- Problems panel for errors and warnings
- File watcher with auto-refresh on external changes
- Drag-and-drop file/folder import
- Breadcrumbs navigation
- Welcome screen with recent folders
- Rich status bar (language, position, word count, encoding, Git branch, clock)
- Auto-save with configurable delay
- Text transformations (uppercase, lowercase, title case, UUID generation, format document)
- Minimap and relative line numbers toggle
- Hidden files toggle
- Font customization (family, size, ligatures)
- Multi-window support
- Settings persistence, with the API key stored in the OS keyring
- Keyboard shortcuts: `Ctrl+P` command palette, `Ctrl+G` go to line, `Ctrl+Shift+P` command palette, `Ctrl+K I` toggle AI, `Ctrl+K H` keyboard shortcuts

## Download

Pre-built binaries are available on the [Releases](https://github.com/Momwhyareyouhere/Patch/releases) page.

- **Linux**: `.AppImage`, `.deb`

> Windows and macOS builds not currently provided — run `npm run dist:win` on Windows or `npm run dist:mac` on macOS to build them.

## Usage

Requirements: Node.js, a Rust toolchain (`rustup`), and the
[Tauri system dependencies](https://v2.tauri.app/start/prerequisites/)
(on Linux: `webkit2gtk-4.1`, `libsoup3`, `gtk3`).

```bash
# Install dependencies
npm install

# Build and run (development)
npm start

# Package into a release binary
npm run dist
```

### Platform-specific builds

```bash
npm run dist:linux   # AppImage + .deb
npm run dist:win     # Windows installer
npm run dist:mac     # macOS DMG (requires macOS)
```

## Tech Stack

- **Backend**: Rust + Tauri 2 (`src-tauri/`)
- **Editor**: Monaco Editor (bundled locally, via `@monaco-editor/react`)
- **UI**: React 19
- **Terminal**: xterm.js + `portable-pty`
- **Search**: `ignore` + `regex` crates (the engine behind ripgrep)
- **Build**: esbuild, Tauri CLI

## License

MIT
