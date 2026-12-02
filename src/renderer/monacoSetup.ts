// Load Monaco from the app bundle instead of a CDN: the editor starts without
// a network round-trip and works offline.
import * as monaco from 'monaco-editor';
import { loader } from '@monaco-editor/react';

const workerFor: Record<string, string> = {
  json: 'json.worker.js',
  css: 'css.worker.js', scss: 'css.worker.js', less: 'css.worker.js',
  html: 'html.worker.js', handlebars: 'html.worker.js', razor: 'html.worker.js',
  typescript: 'ts.worker.js', javascript: 'ts.worker.js',
};

(self as any).MonacoEnvironment = {
  getWorker(_workerId: string, label: string) {
    return new Worker(`workers/${workerFor[label] || 'editor.worker.js'}`);
  },
};

loader.config({ monaco });
// Plugins reach Monaco through `patch.monaco`, which reads window.monaco.
(window as any).monaco = monaco;
