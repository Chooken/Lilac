"""Adds section markers to files already marked.

    python -I addmark.py path 'line start' name ['line start' name ...]

Each marker goes above the first line starting with the text (or above the
comment over that line). The text may not be inside a line's indentation:
give it with its indentation.
"""
import re, sys

path = sys.argv[1]
pairs = sys.argv[2:]
with open(path, encoding='utf-8') as f:
    lines = f.read().split('\n')
for k in range(0, len(pairs), 2):
    anchor, name = pairs[k], pairs[k + 1]
    hits = [i for i, l in enumerate(lines) if l.startswith(anchor)]
    if not hits:
        raise SystemExit(f'{path}: no line starts with {anchor!r}')
    i = hits[0]
    j = i
    while j > 0:
        above = lines[j - 1].strip()
        if above.startswith('//') and not above.startswith('//#') and not re.match(r'//+ ?[-=]{3,}', above):
            j -= 1
        else:
            break
    indent = re.match(r'\s*', lines[j]).group(0)
    lines.insert(j, indent + '//# ' + name)
with open(path, 'w', encoding='utf-8', newline='\n') as f:
    f.write('\n'.join(lines))
