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

// The editor sees one file at a time, so it can't know about packages, other
// files or their types. Ignore the errors that come only from that; missing
// imports are checked in utils/problems.ts.
const ts = (monaco as any).typescript;
for (const defaults of [ts.typescriptDefaults, ts.javascriptDefaults]) {
  defaults.setCompilerOptions({
    target: ts.ScriptTarget.ESNext, module: ts.ModuleKind.ESNext, moduleResolution: ts.ModuleResolutionKind.NodeJs,
    jsx: ts.JsxEmit.Preserve, allowJs: true, allowNonTsExtensions: true, esModuleInterop: true, experimentalDecorators: true,
  });
  defaults.setDiagnosticsOptions({
    diagnosticCodesToIgnore: [2306, 2307, 2503, 2580, 2582, 2584, 2591, 2593, 2664, 2686, 2688, 2732, 2792, 2867, 2868, 2875, 7016, 7026],
    ...(defaults === ts.javascriptDefaults ? { noSemanticValidation: true } : {}),
  });
}
ts.typescriptDefaults.addExtraLib(
  'declare var __dirname: string; declare var __filename: string; declare var global: any;\n'
  + 'interface Window { [key: string]: any }\ninterface ImportMeta { [key: string]: any }\n',
  'file:///patch-globals.d.ts',
);
