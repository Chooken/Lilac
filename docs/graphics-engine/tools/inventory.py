import os, re, sys

root = sys.argv[1]
total = 0
for folder, dirs, files in os.walk(root):
    rel = os.path.relpath(folder, root).replace('\\', '/')
    if rel.startswith('build') or rel.startswith('ship') or rel.startswith('assets'):
        continue
    for f in sorted(files):
        if not (f.endswith('.lilac') or f.endswith('.slang') or f == 'lilac.toml'):
            continue
        p = os.path.join(folder, f)
        lines = open(p, encoding='utf-8').read().split('\n')
        name = (rel + '/' + f).lstrip('./')
        sections = []
        current = None
        count = 0
        for l in lines:
            m = re.match(r'\s*//# (\S+)\s*$', l)
            if m:
                if current is not None:
                    sections.append((current, count))
                current = m.group(1)
                count = 0
            else:
                count += 1
        if current is not None:
            sections.append((current, count))
        total += len(lines)
        print(f'{name} ({len(lines)})' + (': ' + ', '.join(f'{a}:{b}' for a, b in sections) if sections else ''))
print('total lines', total)
