"""Checks the guide mechanically.

1. Its code blocks, put back together, are the engine's files.
2. The projects as of the end of every chapter pass `lilac check`: the
   engine's own (`lilac.toml`, with the library in `src/Waffle`), and from
   the chapter that starts it, the demo (`demo/lilac.toml`).
3. The finished engine's tests pass, the demo builds, and its pictures are
   the references, byte for byte.

    python -I checkguide.py [--chapters] [--final LIBRARIES] [--from N] [--to N] [--partial]

The engine is `engine/` beside this script, a copy of Waffle with the
guide's section markers, and its pictures are PNGs in `engine/reference/`.
The guide's manifests are Waffle's, which find Lilac beside Waffle
(`../Lilac`); the check runs in `target/engine-check`, so those paths are
pointed at this repository there. `--final` needs a folder holding
`slang.lib` and `SDL3-static.lib` (SDL built with `SDL_LIBC=OFF`) and the
DLLs Debug loads (`slang*.dll`), which are not kept here. `LILAC`
(default: the repository's `target/debug/lilac.exe`) and `LILAC_SYSROOT`
come from the environment.
"""
import importlib.util, os, re, shutil, struct, subprocess, sys, zlib

TOOLS = os.path.dirname(os.path.abspath(__file__)).replace('\\', '/')
ENGINE = TOOLS + '/engine'
GUIDE = os.path.dirname(TOOLS)
REPOSITORY = os.path.dirname(os.path.dirname(GUIDE))
CHECK = REPOSITORY + '/target/engine-check'
LILAC = os.environ.get('LILAC', REPOSITORY + '/target/debug/lilac.exe')
CODE = ['src', 'demo/src', 'shaders']
env = dict(os.environ)

sys.path.insert(0, TOOLS)
from bmp2png import read_bmp

def read_png(path):
    """The pixel rows of a PNG that bmp2png wrote (8-bit RGB, filter 0)."""
    data = open(path, 'rb').read()
    at, idat = 8, b''
    while at < len(data):
        size = struct.unpack_from('>I', data, at)[0]
        kind = data[at + 4:at + 8]
        body = data[at + 8:at + 8 + size]
        if kind == b'IHDR':
            width, height = struct.unpack_from('>II', body)
        elif kind == b'IDAT':
            idat += body
        at += 12 + size
    raw = zlib.decompress(idat)
    stride = width * 3 + 1
    return width, height, [raw[y * stride + 1:(y + 1) * stride] for y in range(height)]

spec = importlib.util.spec_from_file_location('extract', GUIDE + '/extract.py')
extract = importlib.util.module_from_spec(spec)
spec.loader.exec_module(extract)

def is_code(rel):
    return any(rel == top or rel.startswith(top + '/') for top in CODE)

def lines_of(text):
    return [l.rstrip() for l in text.split('\n') if l.strip() and not re.match(r'\s*//# \S+\s*$', l)]

def manifest(path, text):
    """A guide manifest with its `../Lilac/` paths pointed at this repository."""
    folder = os.path.dirname(os.path.join(CHECK, path))
    here = os.path.relpath(REPOSITORY, folder).replace('\\', '/')
    return re.sub(r'"(\.\./)+Lilac/', '"' + here + '/', text)

def write(files):
    for sub in CODE + ['demo/lilac.toml']:
        target = os.path.join(CHECK, sub)
        if os.path.isdir(target):
            shutil.rmtree(target)
        elif os.path.exists(target):
            os.remove(target)
    for path, text in files.items():
        if path.endswith('lilac.toml'):
            text = manifest(path, text)
        target = os.path.join(CHECK, path)
        os.makedirs(os.path.dirname(target) or '.', exist_ok=True)
        with open(target, 'w', encoding='utf-8', newline='\n') as f:
            f.write(text)

def run(args, folder='', timeout=900, extra=None):
    e = dict(env)
    if extra:
        e.update(extra)
    return subprocess.run(args, cwd=os.path.join(CHECK, folder), env=e, capture_output=True, text=True, timeout=timeout, errors='replace')

def compare():
    files = extract.collect(GUIDE, None)
    bad = 0
    seen = set()
    for folder, _, names in os.walk(ENGINE):
        rel = os.path.relpath(folder, ENGINE).replace('\\', '/')
        if not is_code(rel):
            continue
        for name in names:
            if not (name.endswith('.lilac') or name.endswith('.slang')):
                continue
            path = rel + '/' + name
            seen.add(path)
            with open(os.path.join(ENGINE, path), encoding='utf-8') as f:
                original = lines_of(f.read())
            if path not in files:
                print('MISSING from the guide:', path)
                bad += 1
                continue
            mine = lines_of(files[path])
            if mine != original:
                bad += 1
                for i, (a, b) in enumerate(zip(mine, original)):
                    if a != b:
                        print(f'DIFFERS {path}: line {i}: guide {a!r} / engine {b!r}')
                        break
                else:
                    print(f'DIFFERS {path}: {len(mine)} lines in the guide, {len(original)} in the engine')
    for path in files:
        if path not in seen and not path.endswith('lilac.toml'):
            print('EXTRA in the guide:', path)
            bad += 1
    for path in ['lilac.toml', 'demo/lilac.toml']:
        if path not in files:
            print('MISSING from the guide:', path)
            bad += 1
    print(f'{len(seen)} files compared, {bad} problems')
    return bad == 0

def chapters(first, last):
    numbers = sorted(int(n[:2]) for n in os.listdir(GUIDE) if re.match(r'\d\d-.*\.md$', n))
    for n in numbers:
        if n < first or n > last:
            continue
        files = extract.collect(GUIDE, n)
        write(files)
        projects = [''] + (['demo'] if 'demo/lilac.toml' in files else [])
        for project in projects:
            r = run([LILAC, 'check', '-q'], project)
            name = project or 'engine'
            status = 'ok' if r.returncode == 0 else 'FAILED'
            print(f'chapter {n:02}: {name}: {len(files)} files: {status}', flush=True)
            if r.returncode != 0:
                print((r.stdout + r.stderr)[:3000])
                return False
    return True

def final(libraries):
    files = extract.collect(GUIDE, None)
    write(files)
    if os.path.exists(CHECK + '/assets'):
        shutil.rmtree(CHECK + '/assets')
    os.makedirs(CHECK + '/libs', exist_ok=True)
    for name in ['slang.lib', 'SDL3-static.lib']:
        shutil.copyfile(libraries + '/' + name, CHECK + '/libs/' + name)
    for folder in ['build/debug', 'demo/build/debug']:
        os.makedirs(CHECK + '/' + folder, exist_ok=True)
        for name in os.listdir(libraries):
            if name.endswith('.dll'):
                shutil.copyfile(libraries + '/' + name, CHECK + '/' + folder + '/' + name)
    r = run([LILAC, 'test', '-q'], timeout=1800)
    tail = (r.stdout + r.stderr).strip().split('\n')[-3:]
    print('lilac test:', r.returncode, ' / '.join(tail), flush=True)
    if r.returncode != 0:
        print((r.stdout + r.stderr)[:4000])
        return False
    r = run([LILAC, 'build', '-q'], 'demo', timeout=1800)
    print('lilac build (demo):', r.returncode, flush=True)
    if r.returncode != 0:
        print((r.stdout + r.stderr)[:4000])
        return False
    for name in os.listdir(CHECK):
        if name.endswith('.bmp'):
            os.remove(CHECK + '/' + name)
    # The demo runs from the engine's folder, where `shaders/` is.
    r = run([CHECK + '/demo/build/debug/waffle-demo.exe'], timeout=900)
    print('headless run:', r.returncode, flush=True)
    if r.returncode != 0:
        print((r.stdout + r.stderr)[:3000])
        return False
    same = differ = 0
    for name in sorted(os.listdir(CHECK)):
        if not name.endswith('.bmp'):
            continue
        a = read_bmp(CHECK + '/' + name)
        p = ENGINE + '/reference/' + name[:-4] + '.png'
        b = read_png(p) if os.path.exists(p) else None
        if a == b:
            same += 1
        else:
            differ += 1
            print('picture differs:', name)
    print(f'{same} pictures identical, {differ} differ')
    return differ == 0 and same > 0

mode = sys.argv[1:]
first = 0
if '--from' in mode:
    first = int(mode[mode.index('--from') + 1])
last = int(mode[mode.index('--to') + 1]) if '--to' in mode else 99
# `--partial` skips comparing the files, while chapters are being written.
ok = '--partial' in mode or compare()
if ok and '--chapters' in mode:
    ok = chapters(first, last)
if ok and '--final' in mode:
    ok = final(mode[mode.index('--final') + 1].replace('\\', '/'))
print('GUIDE CHECK', 'PASSED' if ok else 'FAILED')
sys.exit(0 if ok else 1)
