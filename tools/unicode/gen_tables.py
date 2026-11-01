#!/usr/bin/env python3
"""Writes `lib/Standard/Unicode/tables.lilac` from the Unicode data in `ucd/`.

    python tools/unicode/gen_tables.py lib/Standard/Unicode/tables.lilac

Standard library only; the output depends on nothing but the data files,
so rerunning it on the same data writes the same bytes. Change this file
and rerun it rather than editing the output.

Each table is a two-stage lookup over every code point (`0..10FFFF`):

    value(cp) = STAGE2[STAGE1[cp >> SHIFT] << SHIFT | cp & MASK]

The values are cut into blocks of `2^SHIFT`, each distinct block is kept
once (`STAGE2`), and `STAGE1` holds a block number per block: one byte
when there are at most 256 distinct blocks, else two (little-endian).
`two_stage` tries every `SHIFT` from 5 to 9 and keeps the smallest. Each
stage is one `\\xHH` string literal, a `=>` `@byte_buffer` constant read
with `@load_u8`.
"""

import os
import sys

HERE = os.path.dirname(os.path.abspath(__file__))
UCD = os.path.join(HERE, "ucd")
CODE_POINTS = 0x110000

# The grapheme property byte (docs/string-implementation.md, step 8).
# Bits 0-3: Grapheme_Cluster_Break.
BREAK_CLASSES = [
    "Other", "CR", "LF", "Control", "Extend", "ZWJ", "Regional_Indicator",
    "Prepend", "SpacingMark", "L", "V", "T", "LV", "LVT",
]
# Bit 4: Extended_Pictographic.
EXTENDED_PICTOGRAPHIC = 0x10
# Bits 5-6: Indic_Conjunct_Break.
CONJUNCT_CLASSES = {"None": 0, "Consonant": 1, "Linker": 2, "Extend": 3}
CONJUNCT_SHIFT = 5
# Bit 7: White_Space.
WHITE_SPACE = 0x80


def read_version():
    with open(os.path.join(UCD, "VERSION"), encoding="utf-8") as f:
        return f.read().strip()


def ranges(name):
    """Yields `(first, last, fields)` for each data line of a UCD file:
    the code point range and the `;`-separated fields after it."""
    with open(os.path.join(UCD, name), encoding="utf-8") as f:
        for line in f:
            line = line.split("#", 1)[0].strip()
            if not line:
                continue
            fields = [part.strip() for part in line.split(";")]
            points = fields[0].split("..")
            first = int(points[0], 16)
            last = int(points[-1], 16)
            yield first, last, fields[1:]


def grapheme_values():
    values = bytearray(CODE_POINTS)
    for first, last, fields in ranges("GraphemeBreakProperty.txt"):
        cls = BREAK_CLASSES.index(fields[0])
        for cp in range(first, last + 1):
            values[cp] = cls
    for first, last, fields in ranges("emoji-data.txt"):
        if fields[0] == "Extended_Pictographic":
            for cp in range(first, last + 1):
                values[cp] |= EXTENDED_PICTOGRAPHIC
    for first, last, fields in ranges("DerivedCoreProperties.txt"):
        if fields[0] == "InCB":
            conjunct = CONJUNCT_CLASSES[fields[1]] << CONJUNCT_SHIFT
            for cp in range(first, last + 1):
                values[cp] |= conjunct
    for first, last, fields in ranges("PropList.txt"):
        if fields[0] == "White_Space":
            for cp in range(first, last + 1):
                values[cp] |= WHITE_SPACE
    # The surrogates are no scalars: nothing looks them up.
    return bytes(values)


def two_stage(values):
    """The smallest two-stage form of `values`: `(shift, entry_bytes,
    stage1, stage2)`."""
    best = None
    for shift in range(5, 10):
        size = 1 << shift
        blocks = {}
        stage1 = []
        stage2 = bytearray()
        for start in range(0, len(values), size):
            block = values[start:start + size]
            if block not in blocks:
                blocks[block] = len(blocks)
                stage2 += block
            stage1.append(blocks[block])
        entry_bytes = 1 if len(blocks) <= 256 else 2
        encoded = bytearray()
        for number in stage1:
            encoded += number.to_bytes(entry_bytes, "little")
        total = len(encoded) + len(stage2)
        if best is None or total < best[0]:
            best = (total, shift, entry_bytes, bytes(encoded), bytes(stage2))
    return best[1:]


def literal(data):
    return '"' + "".join(f"\\x{byte:02X}" for byte in data) + '"'


def lookup(name, doc, prefix, values):
    """The stage constants and the lookup function of one table."""
    shift, entry_bytes, stage1, stage2 = two_stage(values)
    for cp in range(CODE_POINTS):
        block = int.from_bytes(stage1[(cp >> shift) * entry_bytes:][:entry_bytes], "little")
        assert stage2[(block << shift) | (cp & ((1 << shift) - 1))] == values[cp]
    mask = (1 << shift) - 1
    if entry_bytes == 1:
        block = (
            f"    block: @bit_native = @extend_zero(@load_u8(@byte_buffer_ptr({prefix}_STAGE1), entry))\n"
        )
    else:
        block = (
            f"    stage1: ref @bit8 = @byte_buffer_ptr({prefix}_STAGE1)\n"
            "    at: @bit_native = @i_mul_native(entry, 0x2)\n"
            "    low: @bit_native = @extend_zero(@load_u8(stage1, at))\n"
            "    high: @bit_native = @extend_zero(@load_u8(stage1, @i_add_native(at, 0x1)))\n"
            "    block: @bit_native = @bit_or_native(low, @bit_shift_left_native(high, 0x8))\n"
        )
    return f"""
/// {doc}
/// {len(stage1) + len(stage2)} bytes: {len(stage1) // entry_bytes} blocks of {1 << shift} code points,
/// {len(stage2) >> shift} of them distinct.
{name}: function (value: @bit32) property: @bit8 {{
    entry: @bit_native = @extend_zero(@bit_shift_right_u_32(value, 0x{shift:X}))
{block}    within: @bit_native = @extend_zero(@bit_and_32(value, 0x{mask:X}))
    offset: @bit_native = @bit_or_native(@bit_shift_left_native(block, 0x{shift:X}), within)
    property = @load_u8(@byte_buffer_ptr({prefix}_STAGE2), offset)
}}

/// The blocks of `{name}`, each a block number.
{prefix}_STAGE1: @byte_buffer => {literal(stage1)}

/// The distinct blocks of `{name}`, each {1 << shift} property bytes.
{prefix}_STAGE2: @byte_buffer => {literal(stage2)}
"""


def main():
    if len(sys.argv) != 2:
        sys.exit("usage: gen_tables.py <output .lilac file>")
    version = read_version()
    grapheme = lookup(
        "grapheme_property",
        "The grapheme property byte of code point `value` (at most\n"
        "/// U+10FFFF): bits 0-3 its Grapheme_Cluster_Break (0 Other, 1 CR,\n"
        "/// 2 LF, 3 Control, 4 Extend, 5 ZWJ, 6 Regional_Indicator, 7 Prepend,\n"
        "/// 8 SpacingMark, 9 L, 10 V, 11 T, 12 LV, 13 LVT), bit 4\n"
        "/// Extended_Pictographic, bits 5-6 its Indic_Conjunct_Break (0 None,\n"
        "/// 1 Consonant, 2 Linker, 3 Extend), bit 7 White_Space.",
        "GRAPHEME",
        grapheme_values(),
    )
    text = (
        "// Generated by tools/unicode/gen_tables.py from the Unicode "
        f"{version} data in\n"
        "// tools/unicode/ucd: edit that and rerun it.\n"
        "//\n"
        "// Each table is a two-stage lookup: the code point's block picks a\n"
        "// distinct block of values, and its low bits the value in it.\n"
        "\n"
        "private {\n"
        + "\n".join(
            ("    " + line if line else line) for line in grapheme.strip("\n").split("\n")
        )
        + "\n}\n"
    )
    with open(sys.argv[1], "w", encoding="utf-8", newline="\n") as f:
        f.write(text)


if __name__ == "__main__":
    main()
