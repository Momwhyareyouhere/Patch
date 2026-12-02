# Patch

A lightweight, fast code editor: a Rust backend (Tauri) with a Monaco Editor + React UI.

## Features

- File tree explorer with search, outline views, and file operations (copy/cut/paste/rename/delete)
- Multi-tab editing with Monaco (VS Code's editor)
- AI chat integration (OpenAI, Anthropic, Gemini, DeepSeek, OpenRouter, Ollama, plus custom providers)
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

- **Linux**: `.AppImage`, `.deb`, `.rpm`
- **Windows**: `-setup.exe` installer, `.msi`
- **macOS**: `.dmg` for Apple Silicon (`aarch64`) and Intel (`x64`)

> **Note:** the Windows and macOS builds have not been tested yet.

Releases are built automatically by GitHub Actions when a version tag
(for example `v1.0.6`) is pushed.

## Usage

Requirements: Node.js, a Rust toolchain (`rustup`), and the
[Tauri system dependencies](https://v2.tauri.app/start/prerequisites/)
(on Linux: `webkit2gtk-4.1`, `libsoup3`, `gtk3`).

```bash
npm install      # once: install dependencies
npm run build    # build the app
npm start        # start it (rebuilds first if the code changed)
npm run app:install   # Linux: add Patch to the app menu (app:uninstall removes it)
```

The built app is `src-tauri/target/release/patch-editor`. While working on Patch
itself, `npm run dev` starts a development build that reloads when Rust
code changes.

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
