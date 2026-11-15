"""Builds the guide: copies the chapter templates, replacing each line
`<<< path#section,section >>>` with a code block of those sections of a
tested source file. Stops on a section used twice, out of order, or never.

    python -I mkguide.py <engine> <templates> <output>
"""
import os, re, shutil, sys

engine, templates, out = sys.argv[1:4]

MARKER = re.compile(r'\s*//# (\S+)\s*$')
DIRECTIVE = re.compile(r'<<< (\S+?)(?:#(\S+))?( replace)? >>>$')
LANGUAGE = {'.lilac': 'lilac', '.slang': 'slang'}

def load(path):
    """A source file as (name, lines) pairs; '' for an unmarked whole file."""
    with open(os.path.join(engine, path), encoding='utf-8') as f:
        lines = f.read().split('\n')
    sections, name, current = [], '', []
    for line in lines:
        m = MARKER.match(line)
        if m:
            if name or any(x.strip() for x in current):
                if not name:
                    raise SystemExit(f'{path}: code before the first marker')
                sections.append((name, current))
            name, current = m.group(1), []
        else:
            current.append(line)
    sections.append((name, current))
    return sections

def trimmed(lines):
    a, b = 0, len(lines)
    while a < b and not lines[a].strip():
        a += 1
    while b > a and not lines[b - 1].strip():
        b -= 1
    return lines[a:b]

def in_guide(rel):
    """Whether a folder of the engine holds code the guide teaches."""
    return any(rel == top or rel.startswith(top + '/') for top in ['src', 'demo/src', 'shaders'])

sources = {}
for folder, _, files in os.walk(engine):
    rel = os.path.relpath(folder, engine).replace('\\', '/')
    if not in_guide(rel):
        continue
    for f in files:
        if f.endswith('.lilac') or f.endswith('.slang'):
            sources[rel + '/' + f] = None

progress = {}

def expand(path, names, replace, where):
    if path not in sources:
        if '--partial' in sys.argv:
            print(f'{where}: no source file {path} (left out)')
            return ['```text', f'missing: {path}', '```']
        raise SystemExit(f'{where}: no source file {path}')
    if sources[path] is None:
        sources[path] = load(path)
        progress[path] = 0
    sections = sources[path]
    wanted = names.split(',') if names else ['']
    body = []
    for name in wanted:
        at = progress[path]
        if at >= len(sections) and '--partial' in sys.argv:
            print(f'{where}: {path} has no section left for `{name}` (left out)')
            continue
        if at >= len(sections):
            raise SystemExit(f'{where}: {path} has no section left for `{name}`')
        if sections[at][0] != name and '--partial' in sys.argv:
            print(f'{where}: {path}: expected `{sections[at][0]}`, asked for `{name}` (left out)')
            continue
        if sections[at][0] != name:
            raise SystemExit(f'{where}: {path}: expected section `{sections[at][0]}`, asked for `{name}`')
        if body:
            body.append('')
        body.extend(trimmed(sections[at][1]))
        progress[path] = at + 1
    language = LANGUAGE[os.path.splitext(path)[1]]
    suffix = ' (replaces the earlier file)' if replace else ''
    return ['```' + language, '// file: ' + path + suffix] + body + ['```']

os.makedirs(out, exist_ok=True)
names = sorted(f for f in os.listdir(templates) if f.endswith('.md'))
words = 0
for name in names:
    with open(os.path.join(templates, name), encoding='utf-8') as f:
        lines = f.read().split('\n')
    result = []
    inside_fence = False
    for i, line in enumerate(lines):
        if line.startswith('```'):
            inside_fence = not inside_fence
        if not inside_fence:
            words += len(line.split())
        m = DIRECTIVE.match(line)
        if m:
            result.extend(expand(m.group(1), m.group(2), m.group(3), f'{name}:{i + 1}'))
        else:
            result.append(line)
    with open(os.path.join(out, name), 'w', encoding='utf-8', newline='\n') as f:
        f.write('\n'.join(result))

unused = []
for path, sections in sorted(sources.items()):
    if sections is None:
        unused.append(path + ' (whole file)')
    elif progress[path] < len(sections):
        unused.append(path + ': ' + ', '.join(s[0] for s in sections[progress[path]:]))
if '--partial' in sys.argv:
    print(f'{len(names)} chapters, {words} words of text; not yet in the guide: {len(unused)} files')
    for u in unused:
        print('  ' + u)
else:
    if unused:
        raise SystemExit('never used:\n  ' + '\n  '.join(unused))
    print(f'{len(names)} chapters, {words} words of text')

for extra in ['images', 'extract.py']:
    source = os.path.join(templates, extra)
    target = os.path.join(out, extra)
    if os.path.isdir(source):
        shutil.copytree(source, target, dirs_exist_ok=True)
    elif os.path.exists(source):
        shutil.copyfile(source, target)
