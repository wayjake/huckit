#!/usr/bin/env python3
"""Draw the Huckit app icon as a 1024px PNG, using only the standard library.

The lime H from the Huckit logo (assets/logo.png) on a near-black rounded
square, with the logo's small sparkle. The H's crossbar rises to the right and
slots into the right leg, which a thin dark cut shows.
Usage: make-icon.py OUT.png
"""
import math
import struct
import sys
import zlib

SIZE = 1024
# macOS icon grid: the body is 824px with 100px of margin for the shadow area.
BODY_MIN, BODY_MAX, RADIUS = 100, 924, 185

TOP = (0x22, 0x23, 0x1F)
BOTTOM = (0x0D, 0x0D, 0x0B)
LIME = (0xCE, 0xF9, 0x32)
CUT = (0x0D, 0x0D, 0x0B)

# The H, traced from the logo in its own units (the logo's pixels, offset so
# the mark's box is x 25-405, y 32-310), then scaled into the icon.
SCALE = 1.37
MARK_CENTER = (215, 171)
LEFT_LEG = [(78, 32), (170, 32), (122, 310), (25, 310)]
RIGHT_LEG = [(312, 32), (405, 32), (357, 310), (262, 310)]
# The crossbar runs from inside the left leg to where it ends inside the
# right leg; BAR_END is that end edge, top then bottom.
BAR_END = ((322, 100), (305, 183))
BAR = [(140, 152), BAR_END[0], BAR_END[1], (120, 235)]
CUT_WIDTH = 12
SPARKLE = (448, 6, 34)  # centre x, centre y and radius, in logo units


def to_icon(pt):
    x, y = pt
    return (512 + (x - MARK_CENTER[0]) * SCALE, 512 + (y - MARK_CENTER[1]) * SCALE)


def rounded_rect_sdf(x, y, x0, y0, x1, y1, r):
    cx, cy = (x0 + x1) / 2, (y0 + y1) / 2
    hx, hy = (x1 - x0) / 2 - r, (y1 - y0) / 2 - r
    dx, dy = abs(x - cx) - hx, abs(y - cy) - hy
    outside = math.hypot(max(dx, 0), max(dy, 0))
    return outside + min(max(dx, dy), 0) - r


def polygon_sdf(x, y, pts):
    """Exact signed distance to a polygon (negative inside)."""
    d = min((x - px) ** 2 + (y - py) ** 2 for px, py in pts)
    inside = False
    for i in range(len(pts)):
        (ax, ay), (bx, by) = pts[i - 1], pts[i]
        ex, ey, wx, wy = bx - ax, by - ay, x - ax, y - ay
        t = max(0.0, min(1.0, (wx * ex + wy * ey) / (ex * ex + ey * ey)))
        d = min(d, (wx - ex * t) ** 2 + (wy - ey * t) ** 2)
        if (ay > y) != (by > y) and x < ax + (y - ay) * ex / ey:
            inside = not inside
    return -math.sqrt(d) if inside else math.sqrt(d)


def segment_sdf(x, y, ax, ay, bx, by, width):
    px, py, vx, vy = x - ax, y - ay, bx - ax, by - ay
    t = max(0.0, min(1.0, (px * vx + py * vy) / (vx * vx + vy * vy)))
    return math.hypot(px - vx * t, py - vy * t) - width / 2


def in_sparkle(x, y, cx, cy, r):
    """A four-pointed star with concave sides (an astroid)."""
    dx, dy = abs(x - cx) / r, abs(y - cy) / r
    return dx ** (2 / 3) + dy ** (2 / 3) <= 1


def coverage(d):
    """Antialiased coverage from a signed distance (negative is inside)."""
    return max(0.0, min(1.0, 0.5 - d))


def blend(dst, src, a):
    return tuple(d + (s - d) * a for d, s in zip(dst, src))


LEGS = [[to_icon(p) for p in LEFT_LEG], [to_icon(p) for p in RIGHT_LEG]]
BAR_ICON = [to_icon(p) for p in BAR]
CUT_A, CUT_B = to_icon(BAR_END[0]), to_icon(BAR_END[1])
SPARKLE_ICON = (*to_icon(SPARKLE[:2]), SPARKLE[2] * SCALE)


def pixel(x, y):
    body = coverage(rounded_rect_sdf(x, y, BODY_MIN, BODY_MIN, BODY_MAX, BODY_MAX, RADIUS))
    if body == 0:
        return (0, 0, 0, 0)
    t = (y - BODY_MIN) / (BODY_MAX - BODY_MIN)
    color = tuple(a + (b - a) * t for a, b in zip(TOP, BOTTOM))

    color = blend(color, LIME, coverage(min(polygon_sdf(x, y, leg) for leg in LEGS)))
    # The dark cut where the bar meets the right leg, then the bar over it.
    color = blend(color, CUT, coverage(segment_sdf(x, y, *CUT_A, *CUT_B, CUT_WIDTH * SCALE)))
    color = blend(color, LIME, coverage(polygon_sdf(x, y, BAR_ICON)))

    cx, cy, r = SPARKLE_ICON
    if abs(x - cx) <= r + 1 and abs(y - cy) <= r + 1:
        # The star's edge isn't a distance field, so supersample it.
        n = 4
        hits = sum(
            in_sparkle(x - 0.5 + (i + 0.5) / n, y - 0.5 + (j + 0.5) / n, cx, cy, r)
            for i in range(n)
            for j in range(n)
        )
        color = blend(color, LIME, hits / (n * n))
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
