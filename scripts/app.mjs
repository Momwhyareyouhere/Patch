// `npm run build`  builds the release app (src-tauri/target/release/patch-editor).
// `npm run app:install` adds Patch to the app menu (Linux); `app:uninstall` removes it.
// `npm start`      starts it, building first if it is missing or out of date.
import { spawnSync, spawn } from 'child_process';
import { copyFileSync, existsSync, mkdirSync, readdirSync, renameSync, rmSync, statSync, writeFileSync } from 'fs';
import { homedir } from 'os';
import { join, dirname } from 'path';
import { fileURLToPath } from 'url';

const root = join(dirname(fileURLToPath(import.meta.url)), '..');
const exe = join(root, 'src-tauri/target/release', process.platform === 'win32' ? 'patch-editor.exe' : 'patch-editor');
const tauri = join(root, 'node_modules/.bin', process.platform === 'win32' ? 'tauri.cmd' : 'tauri');

// Two parallel compile jobs keep the Rust build from running out of memory on
// small machines. Set CARGO_BUILD_JOBS yourself to use more.
const env = { ...process.env, CARGO_BUILD_JOBS: process.env.CARGO_BUILD_JOBS || '2' };

function build() {
  console.log('Building Patch (the first build takes a few minutes)...');
  const r = spawnSync(tauri, ['build', '--no-bundle'], { cwd: root, stdio: 'inherit', env, shell: process.platform === 'win32' });
  if (r.status !== 0) {
    console.error('\nBuild failed.');
    process.exit(r.status ?? 1);
  }
  console.log(`\nBuilt: ${exe}\nRun it with: npm start`);
}

/** Newest modification time of anything the app is built from. */
function newestSource() {
  let newest = 0;
  const walk = (p) => {
    if (!existsSync(p)) return;
    const s = statSync(p);
    if (s.isDirectory()) readdirSync(p).forEach((n) => walk(join(p, n)));
    else newest = Math.max(newest, s.mtimeMs);
  };
  ['src', 'src-tauri/src', 'src-tauri/Cargo.toml', 'src-tauri/tauri.conf.json', 'src-tauri/capabilities', 'build.mjs', 'package.json']
    .forEach((p) => walk(join(root, p)));
  return newest;
}

function ensureBuilt() {
  if (!existsSync(exe)) {
    console.log('Patch has not been built yet.');
    build();
  } else if (statSync(exe).mtimeMs < newestSource()) {
    console.log('The code changed since the last build.');
    build();
  }
}

function start() {
  ensureBuilt();
  const app = spawn(exe, process.argv.slice(3), { cwd: root, stdio: 'inherit' });
  app.on('exit', (code) => process.exit(code ?? 0));
}

const data = process.env.XDG_DATA_HOME || join(homedir(), '.local/share');
const appDir = join(data, 'patch-editor');
const iconFile = join(data, 'icons/hicolor/256x256/apps/patch-editor.png');
const menuFile = join(data, 'applications/patch-editor.desktop');

function linuxOnly() {
  if (process.platform === 'linux') return;
  console.error('On Windows and macOS, use the installer: npm run dist:win or npm run dist:mac');
  process.exit(1);
}

function install() {
  linuxOnly();
  ensureBuilt();
  for (const d of [appDir, dirname(iconFile), dirname(menuFile)]) mkdirSync(d, { recursive: true });
  const target = join(appDir, 'patch-editor');
  // Copy then rename, so installing works while Patch is open.
  copyFileSync(exe, target + '.new');
  renameSync(target + '.new', target);
  copyFileSync(join(root, 'src-tauri/icons/128x128@2x.png'), iconFile);
  writeFileSync(menuFile, `[Desktop Entry]
Type=Application
Name=Patch
GenericName=Code Editor
Comment=A lightweight code editor
Exec="${target}"
Icon=patch-editor
Terminal=false
Categories=Development;IDE;TextEditor;
Keywords=code;editor;programming;text;
StartupWMClass=patch-editor
`);
  spawnSync('update-desktop-database', [dirname(menuFile)]);
  console.log('Patch is now in your app menu. Run this again after changing the code.');
}

function uninstall() {
  linuxOnly();
  for (const f of [join(appDir, 'patch-editor'), iconFile, menuFile]) rmSync(f, { force: true });
  console.log('Patch was removed from your app menu. Your settings were kept.');
}

const command = process.argv[2];
if (command === 'build') build();
else if (command === 'start') start();
else if (command === 'install') install();
else if (command === 'uninstall') uninstall();
else {
  console.error('Usage: node scripts/app.mjs build|start|install|uninstall');
  process.exit(1);
}
