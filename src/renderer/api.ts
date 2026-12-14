// Implements `window.api` on top of the Rust backend (Tauri commands), so the
// components keep the same API they used with Electron's preload script.
import { invoke } from '@tauri-apps/api/core';
import type { UnlistenFn } from '@tauri-apps/api/event';
import { getCurrentWebview } from '@tauri-apps/api/webview';
import { getCurrentWebviewWindow } from '@tauri-apps/api/webviewWindow';
import type { Api, DragDropEvent } from './types';

const win = getCurrentWebviewWindow();

/** Calls a Rust command; errors become `Error` objects so `err.message` works. */
function call<T>(cmd: string, args?: Record<string, unknown>): Promise<T> {
  return invoke<T>(cmd, args).catch((e) => {
    throw e instanceof Error ? e : new Error(String(e));
  });
}

/** Listens to events sent to this window only. */
function listen<T>(event: string, handler: (payload: T) => void): () => void {
  let unlisten: UnlistenFn | null = null;
  let disposed = false;
  win.listen<T>(event, (e) => handler(e.payload)).then((fn) => {
    if (disposed) fn();
    else unlisten = fn;
  });
  return () => {
    disposed = true;
    unlisten?.();
  };
}

// --- Terminal output -------------------------------------------------------
// One listener for all terminals, registered before any shell is started, so
// the first prompt can't arrive before anyone is listening.
type TermHandlers = { output?: (data: string) => void; exit?: () => void; buffered: string[] };
const termHandlers = new Map<string, TermHandlers>();
const term = (id: string) => {
  let h = termHandlers.get(id);
  if (!h) termHandlers.set(id, (h = { buffered: [] }));
  return h;
};
const termReady = Promise.all([
  win.listen<{ id: string; data: string }>('terminal-output', ({ payload }) => {
    const h = term(payload.id);
    if (h.output) h.output(payload.data);
    else h.buffered.push(payload.data);
  }),
  win.listen<string>('terminal-exit', ({ payload }) => term(payload).exit?.()),
  // Shells left from before a page reload are no longer attached to anything.
  call('terminal_kill_window'),
]);

// --- Generic channels (menu events, file changes) --------------------------
const channels = new Map<string, Array<() => void>>();

const api: Api = {
  dialog: {
    openFolder: () => call('dialog_open_folder'),
  },
  fs: {
    getFileTree: (dirPath, showHidden) => call('fs_get_file_tree', { dirPath, showHidden: !!showHidden }),
    readFile: (filePath) => call('fs_read_file', { filePath }),
    writeFile: (filePath, content, expected) => call('fs_write_file', { filePath, content, expected: expected ?? null }),
    createFile: (dirPath, name) => call('fs_create_file', { dirPath, name }),
    createDirectory: (parentPath, name) => call('fs_create_directory', { parentPath, name }),
    deleteEntry: (entryPath, permanent) => call('fs_delete_entry', { entryPath, permanent: !!permanent }),
    renameEntry: (oldPath, newName) => call('fs_rename_entry', { oldPath, newName }),
    moveEntry: (srcPath, destDir) => call('fs_move_entry', { srcPath, destDir }),
    searchFiles: (rootPath, query, pattern, options) => call('fs_search_files', { rootPath, query, pattern, options }),
    watchFolder: (dirPath) => call('fs_watch_folder', { dirPath }),
    getFileContent: (filePath) => call('fs_get_file_content', { filePath }),
    copyFile: (src, dest) => call('fs_copy_file', { src, dest }),
    isDirectory: (path) => call('fs_is_directory', { path }),
  },
  git: {
    status: (dir) => call('git_status', { dir }),
    branch: (dir) => call('git_branch', { dir }),
    log: (dir) => call('git_log', { dir }),
    add: (dir, filePath) => call('git_add', { dir, filePath }),
    unstage: (dir, filePath) => call('git_unstage', { dir, filePath }),
    commit: (dir, message) => call('git_commit', { dir, message }),
    diff: (dir, filePath, staged) => call('git_diff', { dir, filePath, staged }),
    push: (dir, login) => call('git_push', { dir, login: login ?? null }),
    pull: (dir, login) => call('git_pull', { dir, login: login ?? null }),
  },
  app: {
    setTitle: (title) => call('app_set_title', { title }),
    setTheme: (dark) => call('app_set_theme', { dark }),
    confirm: (title, message, ok) => call('app_confirm', { title, message, ok }),
    alert: (title, message) => call('app_alert', { title, message }),
    setUnsaved: (names) => call('app_set_unsaved', { names }),
  },
  check: {
    syntax: (filePath, language, content) => call('check_syntax', { filePath, language, content }),
    project: (root, trusted) => call('check_project', { root, trusted }),
    imports: (filePath, imports) => call('check_imports', { filePath, imports }),
  },
  settings: {
    load: () => call('settings_load'),
    save: (settings) => call('settings_save', { settings }),
  },
  terminal: {
    create: async (id) => {
      await termReady;
      return call('terminal_create', { id });
    },
    write: (id, data) => call('terminal_write', { id, data }),
    resize: (id, cols, rows) => call('terminal_resize', { id, cols, rows }),
    kill: (id) => {
      termHandlers.delete(id);
      return call('terminal_kill', { id });
    },
    onOutput: (id, callback) => {
      const h = term(id);
      h.output = callback;
      h.buffered.splice(0).forEach(callback);
      return () => { if (h.output === callback) h.output = undefined; };
    },
    onExit: (id, callback) => {
      const h = term(id);
      h.exit = callback;
      return () => { if (h.exit === callback) h.exit = undefined; };
    },
  },
  ai: {
    chat: (messages, aiSettings, rootPath) => call('ai_chat', { messages, aiSettings, rootPath: rootPath ?? null }),
    models: (aiSettings) => call('ai_models', { aiSettings }),
    loadMessages: () => call('ai_load_messages'),
    saveMessages: (messages) => call('ai_save_messages', { messages }),
  },
  plugins: {
    scan: () => call('plugins_scan'),
    read: (pluginPath) => call('plugins_read', { pluginPath }),
    exec: (command) => call('plugins_exec', { command }),
    readme: (dirPath) => call('plugins_readme', { dirPath }),
    uninstall: (dirPath) => call('plugins_uninstall', { dirPath }),
    marketplaceList: () => call('plugins_marketplace_list'),
    marketplaceReadme: (repo, pluginId) => call('plugins_marketplace_readme', { repo, pluginId }),
    marketplaceInstall: (id, repo) => call('plugins_marketplace_install', { id, repo: repo ?? null }),
    marketplaceGetRepos: () => call('plugins_marketplace_get_repos'),
    marketplaceAddRepo: (repo) => call('plugins_marketplace_add_repo', { repo }),
    marketplaceRemoveRepo: (repo) => call('plugins_marketplace_remove_repo', { repo }),
  },
  onDragDrop: (callback) => {
    let unlisten: UnlistenFn | null = null;
    let disposed = false;
    getCurrentWebview().onDragDropEvent(({ payload }) => {
      const scale = window.devicePixelRatio || 1;
      const pos = 'position' in payload ? { x: payload.position.x / scale, y: payload.position.y / scale } : null;
      const event: DragDropEvent =
        payload.type === 'drop' ? { type: 'drop', paths: payload.paths, position: pos! }
        : payload.type === 'leave' ? { type: 'leave' }
        : { type: 'over' };
      callback(event);
    }).then((fn) => {
      if (disposed) fn();
      else unlisten = fn;
    });
    return () => {
      disposed = true;
      unlisten?.();
    };
  },
  on: (channel, callback) => {
    const off = listen(channel, (payload) => callback(payload));
    channels.set(channel, [...(channels.get(channel) || []), off]);
  },
  removeAllListeners: (channel) => {
    (channels.get(channel) || []).forEach((off) => off());
    channels.delete(channel);
  },
};

window.api = api;
