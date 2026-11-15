#!/usr/bin/env python3
"""Writes the engine's source files out of this guide's chapters.

    python extract.py <folder> [last chapter number]

A code block whose first line is `// file: path` (or `# file: path`) is the
next piece of that file. A chapter number stops at the end of that chapter,
which is a project that compiles.
"""
import os
import re
import sys

HEADER = re.compile(r"^(?://|#) file: (\S+)( \(replaces the earlier file\))?$")


def code_blocks(text):
    """Each fenced code block of a chapter, as a list of lines."""
    blocks, current = [], None
    for line in text.split("\n"):
        if current is None:
            if line.startswith("```"):
                current = []
        elif line.startswith("```"):
            blocks.append(current)
            current = None
        else:
            current.append(line)
    return blocks


def collect(guide, last):
    """The files as of chapter `last`: path to text."""
    files = {}
    for name in sorted(os.listdir(guide)):
        number = re.match(r"(\d\d)-.*\.md$", name)
        if not number or (last is not None and int(number.group(1)) > last):
            continue
        with open(os.path.join(guide, name), encoding="utf-8") as f:
            text = f.read()
        for block in code_blocks(text):
            header = HEADER.match(block[0]) if block else None
            if not header:
                continue
            path, replaces = header.group(1), header.group(2)
            body = "\n".join(block[1:]) + "\n"
            if replaces or path not in files:
                files[path] = body
            else:
                files[path] += "\n" + body
    return files


def main():
    if len(sys.argv) < 2:
        raise SystemExit(__doc__)
    guide = os.path.dirname(os.path.abspath(__file__))
    last = int(sys.argv[2]) if len(sys.argv) > 2 else None
    files = collect(guide, last)
    for path, text in files.items():
        target = os.path.join(sys.argv[1], path)
        os.makedirs(os.path.dirname(target) or ".", exist_ok=True)
        with open(target, "w", encoding="utf-8", newline="\n") as f:
            f.write(text)
    print(f"wrote {len(files)} files to {sys.argv[1]}")


if __name__ == "__main__":
    main()
