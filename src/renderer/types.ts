export interface FileNode {
  name: string;
  path: string;
  type: 'file' | 'directory';
  children?: FileNode[];
}

export interface OpenTab {
  path: string;
  name: string;
  language: string;
  content: string;
  savedContent: string;
  isDirty: boolean;
  /** Can be viewed but not saved (images, files that are not UTF-8). */
  readOnly?: boolean;
}

export interface FileInfo {
  readOnly: boolean;
  content: string;
  language: string;
  path: string;
  name: string;
}

export interface SearchResult {
  path: string;
  name: string;
  line: number;
  column: number;
  lineContent: string;
  matchLength: number;
  beforeContext?: string[];
  afterContext?: string[];
}

export interface SearchOptions {
  isRegex?: boolean;
  matchCase?: boolean;
  wholeWord?: boolean;
  excludePattern?: string;
  contextLines?: number;
}

export type AIProvider = 'openai' | 'anthropic' | 'openrouter' | 'gemini' | 'deepseek' | 'ollama' | 'custom';

export interface AIProviderPreset {
  label: string;
  endpoint: string;
  models: string[];
  keyPlaceholder: string;
  anthropicFormat?: boolean;
  noKeyRequired?: boolean;
}

export const PROVIDER_PRESETS: Record<AIProvider, AIProviderPreset> = {
  openai: {
    label: 'OpenAI',
    endpoint: 'https://api.openai.com/v1/chat/completions',
    models: ['gpt-6-luna', 'gpt-6.2-sol', 'gpt-6.2-astra', 'gpt-4o'],
    keyPlaceholder: 'sk-...',
  },
  anthropic: {
    label: 'Anthropic',
    endpoint: 'https://api.anthropic.com/v1/messages',
    models: ['claude-opus-5-5', 'claude-sonnet-5-5', 'claude-haiku-5-5'],
    keyPlaceholder: 'sk-ant-...',
    anthropicFormat: true,
  },
  openrouter: {
    label: 'OpenRouter',
    endpoint: 'https://openrouter.ai/api/v1/chat/completions',
    models: ['openai/gpt-6-luna', 'anthropic/claude-opus-5.5', 'anthropic/claude-sonnet-5.5', 'google/gemini-3.8-flash', 'deepseek/deepseek-v4.1-flash'],
    keyPlaceholder: 'sk-or-...',
  },
  gemini: {
    label: 'Google Gemini',
    endpoint: 'https://generativelanguage.googleapis.com/v1beta/openai/chat/completions',
    models: ['gemini-3.8-flash', 'gemini-3.5-flash-lite', 'gemini-4-hydrogen', 'gemini-4-argon'],
    keyPlaceholder: 'AIza... from https://aistudio.google.com/app/apikey',
    noKeyRequired: false,
  },
  deepseek: {
    label: 'DeepSeek',
    endpoint: 'https://api.deepseek.com/v1/chat/completions',
    models: ['deepseek-flash', 'deepseek-v4-pro'],
    keyPlaceholder: 'sk-... from https://platform.deepseek.com/api_keys',
    noKeyRequired: false,
  },
  ollama: {
    label: 'Ollama (Local)',
    endpoint: 'http://localhost:11434/v1/chat/completions',
    models: ['llama3', 'llama3.1', 'mistral', 'codellama', 'deepseek-coder', 'mixtral', 'phi3'],
    keyPlaceholder: 'Not needed for local',
  },
  custom: {
    label: 'Custom',
    endpoint: '',
    models: ['custom'],
    keyPlaceholder: 'API key',
  },
};

export interface AISettings {
  provider: AIProvider;
  /** The key for the current address. */
  apiKey: string;
  /** Every key, by `keyName`. */
  apiKeys: Record<string, string>;
  /** The address and model last used with each provider. */
  endpoints: Partial<Record<AIProvider, string>>;
  models: Partial<Record<AIProvider, string>>;
  endpoint: string;
  model: string;
  systemPrompt: string;
  temperature: number;
  maxTokens: number;
  toolsEnabled: boolean;
}

export interface AIToolCall {
  id: string;
  name: string;
  args: Record<string, any>;
}

export type ToolResult = {
  tool_call_id: string;
  name: string;
  success: boolean;
  output: string;
};

export interface EditorSettings {
  fontSize: number;
  fontFamily: string;
  tabSize: number;
  wordWrap: 'off' | 'on' | 'wordWrapColumn';
  minimap: boolean;
  lineNumbers: 'on' | 'off' | 'relative';
  autoSave: boolean;
  autoSaveDelay: number;
  theme: 'vs-dark' | 'vs-light' | 'hc-black';
  uiTheme: 'dark' | 'light' | 'hc';
  accentColor: string;
  showHiddenFiles: boolean;
  recentFolders: string[];
  workspaceFolders: string[];
  zenMode: boolean;
  disabledPlugins: string[];
  /** Whether a folder's own code may run to check it. Missing means not asked yet. */
  trustedFolders: Record<string, boolean>;
  /** SHA-256 of the code the user allowed, by plugin id. */
  approvedPlugins: Record<string, string>;
  ai: AISettings;
}

export const DEFAULT_SETTINGS: EditorSettings = {
  fontSize: 14,
  fontFamily: "'Cascadia Code', 'JetBrains Mono', 'Fira Code', 'Consolas', monospace",
  tabSize: 2,
  wordWrap: 'off',
  minimap: true,
  lineNumbers: 'on',
  autoSave: false,
  autoSaveDelay: 1000,
  theme: 'vs-dark',
  uiTheme: 'dark',
  accentColor: '#007acc',
  showHiddenFiles: false,
  recentFolders: [],
  workspaceFolders: [],
  zenMode: false,
  disabledPlugins: [],
  trustedFolders: {},
  approvedPlugins: {},
  ai: {
    provider: 'openai',
    apiKey: '',
    apiKeys: {},
    endpoints: {},
    models: {},
    endpoint: 'https://api.openai.com/v1/chat/completions',
    model: 'gpt-6-luna',
    systemPrompt: 'You are a concise AI coding assistant. Do the task and reply in as few words as possible. Never include "how to run" instructions, feature lists, pleasantries, or follow-up questions like "let me know if you want changes". Just state what was done and show the relevant code if needed. Use markdown only for code blocks — no headings, no lists, no formatting fluff.',
    temperature: 0.7,
    maxTokens: 4096,
    toolsEnabled: true,
  },
};

export interface Command {
  id: string;
  label: string;
  shortcut?: string;
  action: () => void;
}

export type SidebarView = string;

export interface PluginSidebarView {
  id: string;
  label: string;
  icon: string;
  render: () => string;
}

export interface PluginInfo {
  id: string;
  name: string;
  version: string;
  description?: string;
  path: string;
  dirPath?: string;
  type: 'init' | 'plugin';
  enabled: boolean;
}

export interface MarketplacePlugin {
  id: string;
  name: string;
  version: string;
  description: string;
  author: string;
  repo: string;
  installed: boolean;
}

export interface PatchAPI {
  editor: {
    getActiveTab: () => OpenTab | null;
    getContent: () => string;
    setContent: (text: string) => void;
    getSelection: () => any;
    getMonacoEditor: () => any;
    createOutputTab: (name: string, content: string, language?: string) => void;
  };
  ui: {
    addStatus: (text: string) => void;
    registerSidebarView: (id: string, label: string, icon: string, render: () => string) => void;
  };
  commands: {
    register: (id: string, label: string, action: () => void, shortcut?: string) => void;
  };
  monaco: any;
  fs: {
    readFile: (path: string) => Promise<string>;
    writeFile: (path: string, content: string) => Promise<boolean>;
    getFileTree: (dirPath: string, showHidden?: boolean) => Promise<FileNode[]>;
  };
  git: {
    status: (dir: string) => Promise<GitFile[]>;
    branch: (dir: string) => Promise<string | null>;
  };
  exec: (command: string) => Promise<string>;
  on: (event: string, callback: (...args: any[]) => void) => void;
  off: (event: string, callback: (...args: any[]) => void) => void;
  internal: {
    editorRef: any;
    rootPath: string | null;
    fileTree: FileNode[];
    tabs: OpenTab[];
    activeTabPath: string | null;
  };
}

export interface AIChatMessage {
  role: 'user' | 'assistant' | 'system';
  content: string;
}

export interface AIChatState {
  messages: AIChatMessage[];
  loading: boolean;
  error: string | null;
}

export interface Problem {
  filePath: string;
  line: number;
  column: number;
  message: string;
  severity: 'error' | 'warning' | 'info';
}

export interface GitFile {
  path: string;
  /** One-letter summary for the file tree: M, A, D, R, C, U, ? or !!. */
  status: string;
  /** Staged state (git porcelain column X); ' ' when nothing is staged. */
  index: string;
  /** Unstaged state (git porcelain column Y); ' ' when there are no unstaged changes. */
  worktree: string;
}

export type DragDropEvent =
  | { type: 'over' }
  | { type: 'leave' }
  | { type: 'drop'; paths: string[]; position: { x: number; y: number } };

export interface Api {
  app: {
    setTitle: (title: string) => Promise<void>;
    /** Theme for native parts: dropdown lists, dialogs and the menu bar. */
    setTheme: (dark: boolean) => Promise<void>;
    confirm: (title: string, message: string, ok: string) => Promise<boolean>;
    alert: (title: string, message: string) => Promise<void>;
    setUnsaved: (names: string[]) => Promise<void>;
  };
  dialog: { openFolder: () => Promise<string | null> };
  fs: {
    getFileTree: (dirPath: string, showHidden?: boolean) => Promise<FileNode[]>;
    readFile: (filePath: string) => Promise<FileInfo>;
    /** With `expected`, fails with CHANGED_ON_DISK if the file no longer holds that text. */
    writeFile: (filePath: string, content: string, expected?: string) => Promise<boolean>;
    createFile: (dirPath: string, name: string) => Promise<{ path: string; name: string }>;
    createDirectory: (parentPath: string, name: string) => Promise<{ path: string; name: string }>;
    /** Moves to the trash unless `permanent`. */
    deleteEntry: (entryPath: string, permanent?: boolean) => Promise<boolean>;
    renameEntry: (oldPath: string, newName: string) => Promise<{ path: string; name: string }>;
    moveEntry: (srcPath: string, destDir: string) => Promise<{ path: string; name: string }>;
    searchFiles: (rootPath: string, query: string, pattern: string, options?: SearchOptions) => Promise<SearchResult[]>;
    getFileContent: (filePath: string) => Promise<string>;
    /** Returns the path written, which gets a " copy" suffix if dest already exists. */
    copyFile: (src: string, dest: string) => Promise<string>;
    isDirectory: (path: string) => Promise<boolean>;
    watchFolder: (dirPath: string) => Promise<boolean>;
  };
  git: {
    status: (dir: string) => Promise<GitFile[]>;
    branch: (dir: string) => Promise<string | null>;
    log: (dir: string) => Promise<{ hash: string; message: string }[]>;
    add: (dir: string, filePath: string) => Promise<boolean>;
    unstage: (dir: string, filePath: string) => Promise<boolean>;
    commit: (dir: string, message: string) => Promise<string>;
    diff: (dir: string, filePath: string, staged: boolean) => Promise<string>;
    push: (dir: string, login?: GitLogin) => Promise<GitResult>;
    pull: (dir: string, login?: GitLogin) => Promise<GitResult>;
  };
  check: {
    syntax: (filePath: string, language: string, content: string) => Promise<FoundProblem[]>;
    /** Returns the imports that don't exist. */
    imports: (filePath: string, imports: string[]) => Promise<string[]>;
    /** Checks the whole folder. Without trust, only what can't run its code. */
    project: (root: string, trusted: boolean) => Promise<ProjectCheck>;
  };
  settings: {
    load: () => Promise<EditorSettings>;
    save: (settings: EditorSettings) => Promise<void>;
  };
  terminal: {
    create: (id: string) => Promise<boolean>;
    write: (id: string, data: string) => Promise<boolean>;
    resize: (id: string, cols: number, rows: number) => Promise<boolean>;
    kill: (id: string) => Promise<boolean>;
    onOutput: (id: string, callback: (data: string) => void) => () => void;
    onExit: (id: string, callback: () => void) => () => void;
  };
  ai: {
    chat: (messages: AIChatMessage[], settings: AISettings, rootPath?: string | null) => Promise<string>;
    /** The models the provider offers right now. */
    models: (aiSettings: AISettings) => Promise<string[]>;
    loadMessages: () => Promise<any[]>;
    saveMessages: (messages: any[]) => Promise<void>;
  };
  plugins: {
    scan: () => Promise<PluginInfo[]>;
    read: (pluginPath: string) => Promise<string | null>;
    exec: (command: string) => Promise<string>;
    readme: (dirPath: string) => Promise<string | null>;
    uninstall: (dirPath: string) => Promise<boolean>;
    marketplaceList: () => Promise<MarketplacePlugin[]>;
    marketplaceReadme: (repo: string, pluginId: string) => Promise<string | null>;
    marketplaceInstall: (id: string, repo?: string) => Promise<{ success: boolean; error?: string }>;
    marketplaceGetRepos: () => Promise<string[]>;
    marketplaceAddRepo: (repo: string) => Promise<{ success: boolean; error?: string }>;
    marketplaceRemoveRepo: (repo: string) => Promise<{ success: boolean; error?: string }>;
  };
  /** Files dragged onto the window from the OS. Returns an unsubscribe function. */
  onDragDrop: (callback: (event: DragDropEvent) => void) => () => void;
  on: (channel: string, callback: (...args: any[]) => void) => void;
  removeAllListeners: (channel: string) => void;
}

declare global {
  interface Window { api: Api; }
}

/**
 * Where a key is stored. A key belongs to the site it was entered for, so it
 * is never sent to another address.
 */
export function keyName(provider: AIProvider, endpoint: string): string {
  const site = (url: string) => {
    try { return new URL(url).origin; } catch { return url.trim(); }
  };
  const preset = PROVIDER_PRESETS[provider].endpoint;
  return preset && site(endpoint) === site(preset) ? provider : `${provider}@${site(endpoint)}`;
}

/** Changes the address, and with it the key. */
export function withEndpoint(ai: AISettings, endpoint: string): AISettings {
  return {
    ...ai, endpoint,
    endpoints: { ...ai.endpoints, [ai.provider]: endpoint },
    apiKey: ai.apiKeys[keyName(ai.provider, endpoint)] || '',
  };
}

export function withKey(ai: AISettings, apiKey: string): AISettings {
  return { ...ai, apiKey, apiKeys: { ...ai.apiKeys, [keyName(ai.provider, ai.endpoint)]: apiKey } };
}

/** Switches provider together with its address, model and key. */
export function withProvider(ai: AISettings, provider: AIProvider): AISettings {
  const preset = PROVIDER_PRESETS[provider];
  const next = {
    ...ai, provider,
    endpoints: { ...ai.endpoints, [ai.provider]: ai.endpoint },
    models: { ...ai.models, [ai.provider]: ai.model },
  };
  next.model = next.models[provider] || preset.models[0] || ai.model;
  return withEndpoint(next, next.endpoints[provider] || preset.endpoint);
}

/** Models that were shut down, so saved settings may still name them. */
const RETIRED = /^(gemini-(1|2\.0)|deepseek-(chat|reasoner|v4-flash-free)$|claude-3-|google\/gemini-pro-1|anthropic\/claude-3\.5|meta-llama\/llama-3\.1-70b$)/;

/** Replaces shut-down models, but only at the provider's own address. */
function withoutRetired(ai: AISettings): AISettings {
  const models = Object.fromEntries(Object.entries(ai.models).filter(([, m]) => !RETIRED.test(m || '')));
  const own = keyName(ai.provider, ai.endpoint) === ai.provider;
  const model = own && RETIRED.test(ai.model) ? PROVIDER_PRESETS[ai.provider].models[0] : ai.model;
  return { ...ai, models, model };
}

/** Picks the key for the current address. Older settings had one key, used for that address. */
export function withLoadedKeys(loaded: AISettings): AISettings {
  const ai = withoutRetired(loaded);
  const name = keyName(ai.provider, ai.endpoint);
  return withEndpoint(ai.apiKey && !ai.apiKeys[name] ? withKey(ai, ai.apiKey) : ai, ai.endpoint);
}

/** Your own server may not need a key. */
export const needsKey = (provider: AIProvider) => provider !== 'ollama' && provider !== 'custom';

export interface GitLogin {
  kind: 'https' | 'ssh';
  host: string;
  user: string;
  password: string;
}

export interface GitResult {
  ok: boolean;
  message: string;
  /** Set when Git needs a password. */
  needs: { kind: 'https' | 'ssh'; host: string } | null;
}

export interface FoundProblem {
  line: number;
  column: number;
  message: string;
  warning: boolean;
}

export interface ProjectCheck {
  problems: { file_path: string; line: number; column: number; message: string; severity: 'error' | 'warning' }[];
  needs_trust: string[];
  failed: string[];
}
