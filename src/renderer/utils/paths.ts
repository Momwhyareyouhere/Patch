// Windows paths use `\`, everything else `/`. These work with both.

/** The last part of a path. */
export const baseName = (path: string) => path.split(/[\\/]/).filter(Boolean).pop() || path;

const separator = (path: string) => (/^[A-Za-z]:|^\\\\/.test(path) ? '\\' : '/');

/** The folder a path is in. */
export function dirName(path: string): string {
  const sep = separator(path);
  const cut = sep === '\\' ? Math.max(path.lastIndexOf('/'), path.lastIndexOf('\\')) : path.lastIndexOf('/');
  if (cut < 0) return '';
  const dir = path.slice(0, cut);
  // Keep the separator of a root folder: `/` or `C:\`.
  return dir === '' || /^[A-Za-z]:$/.test(dir) ? dir + sep : dir;
}

export const joinPath = (dir: string, name: string) => (/[\\/]$/.test(dir) ? dir + name : dir + separator(dir) + name);

/** `path` relative to `root`, always with `/` (as Git prints it). */
export function relativePath(path: string, root: string): string {
  const rest = path.startsWith(root) ? path.slice(root.length) : path;
  return (separator(root) === '\\' ? rest.replace(/\\/g, '/') : rest).replace(/^\/+/, '');
}
