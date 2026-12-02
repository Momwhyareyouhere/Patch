// Bundles the web UI into dist/renderer, which Tauri serves.
import * as esbuild from 'esbuild';
import { copyFileSync, mkdirSync, rmSync } from 'fs';
import { join, dirname } from 'path';
import { fileURLToPath } from 'url';

const root = dirname(fileURLToPath(import.meta.url));
const out = join(root, 'dist/renderer');
const dev = process.argv.includes('--dev');

const common = {
  bundle: true,
  minify: !dev,
  sourcemap: dev,
  target: 'es2022',
  logLevel: 'warning',
  define: { 'process.env.NODE_ENV': JSON.stringify(dev ? 'development' : 'production') },
};

async function build() {
  rmSync(out, { recursive: true, force: true });

  console.log('Building renderer...');
  await esbuild.build({
    ...common,
    entryPoints: [join(root, 'src/renderer/index.tsx')],
    outfile: join(out, 'index.js'),
    format: 'esm',
    platform: 'browser',
    // Monaco imports its own CSS and the codicon font.
    loader: { '.css': 'css', '.ttf': 'file' },
  });

  console.log('Building Monaco workers...');
  const monaco = join(root, 'node_modules/monaco-editor/esm/vs');
  await esbuild.build({
    ...common,
    entryPoints: {
      'editor.worker': join(monaco, 'editor/editor.worker.js'),
      'json.worker': join(monaco, 'language/json/json.worker.js'),
      'css.worker': join(monaco, 'language/css/css.worker.js'),
      'html.worker': join(monaco, 'language/html/html.worker.js'),
      'ts.worker': join(monaco, 'language/typescript/ts.worker.js'),
    },
    outdir: join(out, 'workers'),
    format: 'iife',
    platform: 'browser',
  });

  mkdirSync(join(out, 'styles'), { recursive: true });
  copyFileSync(join(root, 'src/renderer/index.html'), join(out, 'index.html'));
  copyFileSync(join(root, 'src/renderer/boot.js'), join(out, 'boot.js'));
  copyFileSync(join(root, 'src/renderer/styles/app.css'), join(out, 'styles/app.css'));
  copyFileSync(join(root, 'node_modules/@xterm/xterm/css/xterm.css'), join(out, 'styles/xterm.css'));

  console.log('Build complete.');
}

build().catch((e) => {
  console.error('Build failed:', e);
  process.exit(1);
});
