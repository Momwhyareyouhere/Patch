<img src="assets/icon.svg" width="96" alt="">

# Patch

A code editor for Linux, Windows and Mac, with a Rust backend.

[Download](https://github.com/Momwhyareyouhere/Patch/releases/latest) | [Docs](https://momwhyareyouhere.github.io/Patch/) | [Report a bug](https://github.com/Momwhyareyouhere/Patch/issues)

![Patch with its own source code open](docs/patch.png)

Patch used to be an Electron app. Since 1.0.5 it's Rust and [Tauri](https://v2.tauri.app/), and the AppImage went from 271 MB to 87 MB. The .deb is under 9.

## What's in it

- **Editor:** Monaco, the same one that's inside VS Code. It's bundled, so it works offline.
- **Search and replace:** across the whole folder, with regex and file filters. Skips what's in your `.gitignore`.
- **Git:** see changes, stage, commit, push and pull.
- **Terminal:** your normal shell, in as many tabs as you want.
- **AI chat:** OpenAI, Anthropic, Gemini, DeepSeek, OpenRouter, Ollama or your own server. With tools on, it can read and write files without asking; it asks before running commands or deleting things.
- **Plugins:** install them from inside Patch or [write your own](https://momwhyareyouhere.github.io/Patch/#plugin-dev) in JavaScript.
- **Themes:** dark, light and high contrast, with any accent color.

## Install

Get the file for your system from the [latest release](https://github.com/Momwhyareyouhere/Patch/releases/latest):

| System | File |
| --- | --- |
| Debian, Ubuntu | `.deb` |
| Fedora | `.rpm` |
| Other Linux | `.AppImage` |
| Windows | `-setup.exe` or `.msi` |
| Mac | `aarch64.dmg` for Apple chips, `x64.dmg` for Intel |

> [!NOTE]
> The Windows and macOS builds haven't been tested yet, and they aren't signed, so expect a warning when you open them.

The docs have [install steps for each system](https://momwhyareyouhere.github.io/Patch/#getting-started).

## Shortcuts to start with

| Keys | What happens |
| --- | --- |
| `Ctrl+O` | Open a folder |
| `Ctrl+Shift+P` | Command palette |
| `Ctrl+Shift+F` | Search in files |
| `` Ctrl+` `` | Terminal |
| `Ctrl+K` then `I` | AI chat |
| `Ctrl+,` | Settings |

[All shortcuts](https://momwhyareyouhere.github.io/Patch/#shortcuts). There's also a list of [things that don't work yet](https://momwhyareyouhere.github.io/Patch/#limits).

## Build it yourself

You need Node.js, Rust and the [system packages Tauri asks for](https://v2.tauri.app/start/prerequisites/).

```bash
git clone https://github.com/Momwhyareyouhere/Patch.git
cd Patch
npm install
npm run build
npm start
```

| Command | What it does |
| --- | --- |
| `npm start` | Starts Patch, and rebuilds first if the code changed |
| `npm run dev` | Development build |
| `npm run app:install` | Linux: adds your build to the app menu (`app:uninstall` removes it) |
| `npm run dist:linux` | Makes an AppImage and a .deb |
| `npm run dist:win` | Makes a Windows installer (run it on Windows) |
| `npm run dist:mac` | Makes a .dmg (run it on a Mac) |

The Rust code is in `src-tauri/src` and the interface (React and TypeScript) is in `src/renderer`. Pushing a version tag like `v1.0.7` builds and publishes a release for every system.

## License

[MIT](https://github.com/Momwhyareyouhere/Patch/blob/main/LICENSE)
