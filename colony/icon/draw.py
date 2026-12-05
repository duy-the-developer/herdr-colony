"""Draws colony/icon/icon.png, the Herdr Colony app icon: seven hexagonal cells of a
colony on a dark tile. Run with python3 (no packages needed) after changing it."""
import math
import struct
import zlib
from pathlib import Path

SIZE = 1024
SAMPLES = 3
TILE = (100, 100, 924, 924)
RADIUS = 185
BACKGROUND = (28, 34, 46)
CELL = (240, 178, 60)
CORE = (255, 214, 120)
CELL_RADIUS = 118
GAP = 18


def in_tile(x, y):
    left, top, right, bottom = TILE
    cx = min(max(x, left + RADIUS), right - RADIUS)
    cy = min(max(y, top + RADIUS), bottom - RADIUS)
    return left <= x <= right and top <= y <= bottom and (x - cx) ** 2 + (y - cy) ** 2 <= RADIUS**2


def in_hexagon(x, y, cx, cy, r):
    dx, dy = abs(x - cx), abs(y - cy)
    return dy <= r * math.sqrt(3) / 2 and dx * math.sqrt(3) / 2 + dy / 2 <= r * math.sqrt(3) / 2


step = (2 * CELL_RADIUS * math.sqrt(3) / 2) + GAP
centers = [(512.0, 512.0)] + [
    (512 + step * math.cos(math.radians(30 + 60 * i)), 512 + step * math.sin(math.radians(30 + 60 * i))) for i in range(6)
]


def color(x, y):
    if not in_tile(x, y):
        return None
    for index, (cx, cy) in enumerate(centers):
        if in_hexagon(x, y, cx, cy, CELL_RADIUS):
            return CORE if index == 0 else CELL
    return BACKGROUND


rows = []
for py in range(SIZE):
    row = bytearray([0])
    for px in range(SIZE):
        r = g = b = a = 0
        for sy in range(SAMPLES):
            for sx in range(SAMPLES):
                c = color(px + (sx + 0.5) / SAMPLES, py + (sy + 0.5) / SAMPLES)
                if c:
                    r, g, b, a = r + c[0], g + c[1], b + c[2], a + 1
        if a:
            row += bytes((r // a, g // a, b // a, 255 * a // SAMPLES**2))
        else:
            row += bytes(4)
    rows.append(bytes(row))


def chunk(kind, data):
    body = kind + data
    return struct.pack(">I", len(data)) + body + struct.pack(">I", zlib.crc32(body))


png = b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", struct.pack(">IIBBBBB", SIZE, SIZE, 8, 6, 0, 0, 0))
png += chunk(b"IDAT", zlib.compress(b"".join(rows), 9)) + chunk(b"IEND", b"")
Path(__file__).with_name("icon.png").write_bytes(png)
