"""Converts SDL's BMPs to PNGs, optionally scaled up by whole pixels."""
import struct
import sys
import zlib


def read_bmp(path):
    with open(path, "rb") as f:
        data = f.read()
    offset = struct.unpack_from("<I", data, 10)[0]
    width, height = struct.unpack_from("<ii", data, 18)
    bits = struct.unpack_from("<H", data, 28)[0]
    compression = struct.unpack_from("<I", data, 30)[0]
    bytes_per = bits // 8
    stride = ((width * bytes_per + 3) // 4) * 4
    masks = None
    if compression == 3 or compression == 6:
        masks = struct.unpack_from("<IIII", data, 54)
    top_down = height < 0
    height = abs(height)
    rows = []
    for y in range(height):
        row_y = y if top_down else height - 1 - y
        start = offset + row_y * stride
        row = bytearray()
        for x in range(width):
            px = start + x * bytes_per
            if bytes_per == 4 and masks:
                value = struct.unpack_from("<I", data, px)[0]
                out = []
                for m in masks[:3]:
                    shift = (m & -m).bit_length() - 1
                    out.append((value & m) >> shift)
                row += bytes(out)
            elif bytes_per == 4:
                row += bytes((data[px + 2], data[px + 1], data[px]))
            else:
                row += bytes((data[px + 2], data[px + 1], data[px]))
        rows.append(bytes(row))
    return width, height, rows


def chunk(kind, body):
    return struct.pack(">I", len(body)) + kind + body + struct.pack(">I", zlib.crc32(kind + body))


def write_png(path, width, height, rows, scale):
    raw = bytearray()
    for row in rows:
        wide = bytearray()
        for x in range(width):
            wide += row[x * 3 : x * 3 + 3] * scale
        line = b"\x00" + bytes(wide)
        raw += line * scale
    header = struct.pack(">IIBBBBB", width * scale, height * scale, 8, 2, 0, 0, 0)
    with open(path, "wb") as f:
        f.write(b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", header) + chunk(b"IDAT", zlib.compress(bytes(raw), 6)) + chunk(b"IEND", b""))


def main():
    scale = int(sys.argv[1])
    for path in sys.argv[2:]:
        width, height, rows = read_bmp(path)
        out = path[:-4] + ".png"
        write_png(out, width, height, rows, scale)
        print(out, width, height)


if __name__ == "__main__":
    main()
