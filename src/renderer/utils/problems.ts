import type { Problem } from '../types';
import { baseName } from './paths';

const SYNTAX = ['python', 'shell', 'ruby', 'php', 'go', 'rust', 'lua', 'c', 'cpp', 'java', 'html', 'yaml', 'kotlin', 'swift', 'dart', 'sql'];
const isFile = (path: string) => path.startsWith('/') || /^([A-Za-z]:[\\/]|\\\\)/.test(path);

/** The editor's address for a file. Its extension tells Monaco apart `.ts` and `.tsx`. */
export function modelPath(path: string): string | undefined {
  if (!isFile(path)) return undefined;
  const parts = path.replace(/\\/g, '/').replace(/^\/+/, '').split('/');
  return 'file:///' + parts.map(encodeURIComponent).join('/');
}

interface Import { name: string; line: number; column: number; soft: boolean }

/** Finds imports from the colored tokens, so comments and text don't count. */
function findImports(monaco: any, language: string, content: string): Import[] {
  const lines = content.split(/\r\n|\r|\n/);
  const tokens: { text: string; type: string; line: number; column: number }[] = [];
  monaco.editor.tokenize(content, language).forEach((row: any[], i: number) => row.forEach((t, j) => {
    const text = lines[i].slice(t.offset, row[j + 1]?.offset);
    if (text.trim() && !t.type.startsWith('comment')) tokens.push({ text: text.trim(), type: t.type, line: i + 1, column: t.offset + 1 });
  }));
  return tokens.flatMap((t, i) => {
    const quoted = /^(['"])([^'"\\]+)\1$/.exec(t.text);
    if (!t.type.startsWith('string') || !quoted) return [];
    const before = tokens[i - 1]?.text;
    const called = before === '(' && ['import', 'require'].includes(tokens[i - 2]?.text);
    if (before !== 'from' && before !== 'import' && !called) return [];
    return [{ name: quoted[2], line: t.line, column: t.column, soft: called }];
  });
}

async function findProblems(monaco: any, path: string, language: string, content: string): Promise<any[]> {
  const { Error, Warning } = monaco.MarkerSeverity;
  if (language === 'xml') {
    // The browser's own XML reader. It says where the error is in its message.
    const error = new DOMParser().parseFromString(content, 'application/xml').querySelector('parsererror');
    const at = /line (\d+) at column (\d+):\s*([^\n]+)/.exec(error?.textContent || '');
    return at ? [{ line: +at[1], column: +at[2], message: at[3].trim(), severity: Error, length: 1 }] : [];
  }
  if (SYNTAX.includes(language) || /\.toml$/i.test(path)) {
    // The built-in checks for these don't know every new feature of the language.
    const unsure = ['kotlin', 'swift', 'dart', 'sql'].includes(language);
    return (await window.api.check.syntax(path, language, content)).map((p) => ({
      ...p, length: 1,
      message: unsure ? `Possible mistake: ${p.message}` : p.message,
      severity: unsure || p.warning ? Warning : Error,
    }));
  }
  if (language !== 'typescript' && language !== 'javascript') return [];
  const imports = findImports(monaco, language, content);
  if (imports.length === 0) return [];
  const missing = new Set(await window.api.check.imports(path, [...new Set(imports.map((i) => i.name))]));
  return imports.filter((i) => missing.has(i.name)).map((i) => ({
    line: i.line, column: i.column, length: i.name.length + 2,
    message: `Cannot find "${i.name}"`, severity: i.soft ? Warning : Error,
  }));
}

/** Reports a file's problems while it is open in the editor, and underlines the extra ones. */
export function watchProblems(editor: any, monaco: any, path: string, language: string, onProblems: (path: string, found: Problem[]) => void) {
  const model = editor.getModel();
  if (!model || !isFile(path)) return;
  // These files may have comments and trailing commas.
  const loose = language === 'json' && /^(tsconfig|jsconfig)|\.jsonc$|^\.eslintrc/.test(baseName(path)) || /[\\/]\.vscode[\\/]/.test(path);
  let disposed = false;
  let run = 0;
  let timer: ReturnType<typeof setTimeout>;

  const report = () => onProblems(path, monaco.editor.getModelMarkers({ resource: model.uri })
    .filter((m: any) => m.severity >= monaco.MarkerSeverity.Warning)
    .filter((m: any) => !(loose && (m.code === '519' || m.code === '521')))
    .map((m: any) => ({
      filePath: path, line: m.startLineNumber, column: m.startColumn, message: m.message,
      severity: m.severity === monaco.MarkerSeverity.Error ? 'error' : 'warning',
    })));

  const wordEnd = (lineNumber: number, column: number) => {
    if (lineNumber > model.getLineCount()) return 0;
    return model.getWordAtPosition({ lineNumber, column })?.endColumn ?? 0;
  };

  const check = async () => {
    const mine = ++run;
    const found = await findProblems(monaco, path, language, model.getValue()).catch(() => []);
    if (disposed || mine !== run) return;
    monaco.editor.setModelMarkers(model, 'patch', found.map((p) => ({
      severity: p.severity, message: p.message,
      startLineNumber: p.line, startColumn: p.column, endLineNumber: p.line,
      // Underline the whole word.
      endColumn: Math.max(p.column + p.length, wordEnd(p.line, p.column)),
    })));
  };

  const markers = monaco.editor.onDidChangeMarkers((uris: readonly any[]) => {
    if (uris.some((u) => u.toString() === model.uri.toString())) report();
  });
  const changes = model.onDidChangeContent(() => {
    clearTimeout(timer);
    timer = setTimeout(check, 600);
  });
  editor.onDidDispose(() => {
    disposed = true;
    clearTimeout(timer);
    markers.dispose();
    changes.dispose();
  });
  report();
  check();
}
