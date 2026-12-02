// `npm run build`  builds the release app (src-tauri/target/release/patch).
// `npm start`      starts it, building first if it is missing or out of date.
import { spawnSync, spawn } from 'child_process';
import { existsSync, readdirSync, statSync } from 'fs';
import { join, dirname } from 'path';
import { fileURLToPath } from 'url';

const root = join(dirname(fileURLToPath(import.meta.url)), '..');
const exe = join(root, 'src-tauri/target/release', process.platform === 'win32' ? 'patch.exe' : 'patch');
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

function start() {
  if (!existsSync(exe)) {
    console.log('Patch has not been built yet.');
    build();
  } else if (statSync(exe).mtimeMs < newestSource()) {
    console.log('The code changed since the last build.');
    build();
  }
  const app = spawn(exe, process.argv.slice(3), { cwd: root, stdio: 'inherit' });
  app.on('exit', (code) => process.exit(code ?? 0));
}

const command = process.argv[2];
if (command === 'build') build();
else if (command === 'start') start();
else {
  console.error('Usage: node scripts/app.mjs build|start');
  process.exit(1);
}
