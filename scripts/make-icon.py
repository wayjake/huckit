#!/usr/bin/env python3
"""Draw the nu-shell app icon as a 1024px PNG, using only the standard library.

A dark rounded square with an orange prompt chevron and a light cursor bar.
Usage: make-icon.py OUT.png
"""
import math
import struct
import sys
import zlib

SIZE = 1024
# macOS icon grid: the body is 824px with 100px of margin for the shadow area.
BODY_MIN, BODY_MAX, RADIUS = 100, 924, 185

TOP = (0x24, 0x28, 0x31)
BOTTOM = (0x12, 0x14, 0x18)
ORANGE = (0xD9, 0x77, 0x57)
CURSOR = (0xD8, 0xDB, 0xE2)


def rounded_rect_sdf(x, y, x0, y0, x1, y1, r):
    cx, cy = (x0 + x1) / 2, (y0 + y1) / 2
    hx, hy = (x1 - x0) / 2 - r, (y1 - y0) / 2 - r
    dx, dy = abs(x - cx) - hx, abs(y - cy) - hy
    outside = math.hypot(max(dx, 0), max(dy, 0))
    return outside + min(max(dx, dy), 0) - r


def segment_sdf(x, y, ax, ay, bx, by, width):
    px, py, vx, vy = x - ax, y - ay, bx - ax, by - ay
    t = max(0.0, min(1.0, (px * vx + py * vy) / (vx * vx + vy * vy)))
    return math.hypot(px - vx * t, py - vy * t) - width / 2


def coverage(d):
    """Antialiased coverage from a signed distance (negative is inside)."""
    return max(0.0, min(1.0, 0.5 - d))


def blend(dst, src, a):
    return tuple(d + (s - d) * a for d, s in zip(dst, src))


def pixel(x, y):
    body = coverage(rounded_rect_sdf(x, y, BODY_MIN, BODY_MIN, BODY_MAX, BODY_MAX, RADIUS))
    if body == 0:
        return (0, 0, 0, 0)
    t = (y - BODY_MIN) / (BODY_MAX - BODY_MIN)
    color = tuple(a + (b - a) * t for a, b in zip(TOP, BOTTOM))

    # Chevron: two thick strokes meeting at a point.
    stroke = 74
    chevron = min(
        segment_sdf(x, y, 300, 330, 470, 512, stroke),
        segment_sdf(x, y, 470, 512, 300, 694, stroke),
    )
    color = blend(color, ORANGE, coverage(chevron))

    # Cursor bar.
    bar = rounded_rect_sdf(x, y, 540, 640, 724, 708, 18)
    color = blend(color, CURSOR, coverage(bar))
    return (*[round(c) for c in color], round(255 * body))


def write_png(path, rows):
    raw = b"".join(b"\x00" + bytes(row) for row in rows)

    def chunk(kind, data):
        body = kind + data
        return struct.pack(">I", len(data)) + body + struct.pack(">I", zlib.crc32(body))

    with open(path, "wb") as f:
        f.write(b"\x89PNG\r\n\x1a\n")
        f.write(chunk(b"IHDR", struct.pack(">IIBBBBB", SIZE, SIZE, 8, 6, 0, 0, 0)))
        f.write(chunk(b"IDAT", zlib.compress(raw, 9)))
        f.write(chunk(b"IEND", b""))


def main():
    rows = []
    for y in range(SIZE):
        row = []
        for x in range(SIZE):
            row.extend(pixel(x + 0.5, y + 0.5))
        rows.append(row)
    write_png(sys.argv[1], rows)


if __name__ == "__main__":
    main()
