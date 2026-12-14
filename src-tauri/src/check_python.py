# Finds problems in Python code from stdin without running it.
import ast
import builtins
import importlib.util
import os
import site
import sys


def report(node, message):
    print('%d:%d: %s' % (node.lineno, node.col_offset + 1, message))


def main():
    source = sys.stdin.buffer.read()
    try:
        tree = ast.parse(source)
        compile(source, 'f', 'exec', dont_inherit=True)
    except SyntaxError as e:
        print('%d:%d: %s' % (e.lineno or 1, e.offset or 1, e.msg))
        return
    check_names(tree)
    check_modules(tree)


def check_names(tree):
    """Names that nothing in the file ever sets."""
    known = set(dir(builtins)) | {
        '__file__', '__builtins__', '__path__', '__annotations__', '__conditional_annotations__', '__class__',
        '__module__', '__qualname__', '__firstlineno__', '__classdict__', '_', 'WindowsError', 'reveal_type', 'exit', 'quit',
    }
    used = []
    for node in ast.walk(tree):
        if isinstance(node, ast.Name):
            if isinstance(node.ctx, ast.Load):
                used.append(node)
            else:
                known.add(node.id)
        elif isinstance(node, (ast.Import, ast.ImportFrom)):
            for alias in node.names:
                if alias.name == '*':
                    return
                known.add(alias.asname or alias.name.split('.')[0])
        elif isinstance(node, ast.arg):
            known.add(node.arg)
        elif isinstance(node, (ast.Global, ast.Nonlocal)):
            known.update(node.names)
        else:
            # Functions, classes, exceptions, type parameters and match patterns.
            for field in ('name', 'rest'):
                value = getattr(node, field, None)
                if isinstance(value, str):
                    known.add(value)
                elif isinstance(value, ast.Name):
                    known.add(value.id)
    guarded = any(n.id in ('NameError', 'globals') for n in used)
    for node in used:
        if node.id not in known and not guarded:
            report(node, 'Undefined name "%s"' % node.id)


def check_modules(tree):
    """Imports that can't be found next to the file or among the installed packages."""
    optional = set()
    for node in ast.walk(tree):
        if isinstance(node, ast.Try):
            optional.update(id(n) for n in ast.walk(node))
        elif isinstance(node, ast.If) and 'TYPE_CHECKING' in ast.dump(node.test):
            optional.update(id(n) for n in ast.walk(node))
    path = os.path.abspath(sys.argv[1])
    folders, packages = [], []
    folder = os.path.dirname(path)
    for _ in range(6):
        folders += [folder, os.path.join(folder, 'src'), os.path.join(folder, 'lib')]
        for env in ('.venv', 'venv', 'env', '.env'):
            base = os.path.join(folder, env)
            packages.append(os.path.join(base, 'Lib', 'site-packages'))
            lib = os.path.join(base, 'lib')
            if os.path.isdir(lib):
                packages += [os.path.join(lib, v, 'site-packages') for v in os.listdir(lib)]
        if os.path.exists(os.path.join(folder, '.git')) or folder == os.path.dirname(folder):
            break
        folder = os.path.dirname(folder)
    try:
        packages.append(site.getusersitepackages())
    except Exception:
        pass
    sys.path[:] = sys.path + [p for p in packages if os.path.isdir(p)]

    def found(name):
        if name in sys.stdlib_module_names or name in sys.builtin_module_names:
            return True
        for folder in folders:
            base = os.path.join(folder, name)
            if os.path.isdir(base) or any(os.path.exists(base + ext) for ext in ('.py', '.pyi', '.pyx', '.so', '.pyd')):
                return True
        try:
            return importlib.util.find_spec(name) is not None
        except Exception:
            return True

    for node in ast.walk(tree):
        if id(node) in optional:
            continue
        if isinstance(node, ast.Import):
            names = [(a, a.name) for a in node.names]
        elif isinstance(node, ast.ImportFrom) and not node.level and node.module:
            names = [(node, node.module)]
        else:
            continue
        for place, name in names:
            if not found(name.split('.')[0]):
                report(place, 'No module named "%s". Is it installed?' % name.split('.')[0])


main()
