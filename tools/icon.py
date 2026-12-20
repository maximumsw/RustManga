"""Draws the launcher icon using only the standard library.

Usage: icon.py OUT.png [SIZE [SCALE]]. SIZE defaults to 192; SCALE shrinks the
drawing inside the square, as macOS icons leave a margin around the shape."""
import struct, sys, zlib
N = int(sys.argv[2]) if len(sys.argv) > 2 else 192
K = N / 192 * (float(sys.argv[3]) if len(sys.argv) > 3 else 1.0)
def at(v): return (v - 96) * K + N / 2
def rr(x, y, x0, y0, x1, y1, r):
    dx = max(x0 + r - x, x - (x1 - r), 0); dy = max(y0 + r - y, y - (y1 - r), 0)
    return max(0.0, min(1.0, r + 0.5 - (dx * dx + dy * dy) ** 0.5))
BG, PAPER, INK, TINT = (28, 34, 52), (240, 240, 245), (70, 76, 96), (120, 168, 255)
shapes = [((8, 8, 184, 184, 40), BG), ((32, 46, 93, 146, 8), PAPER), ((99, 46, 160, 146, 8), PAPER),
          ((40, 56, 85, 92, 4), TINT), ((40, 100, 60, 136, 4), INK), ((65, 100, 85, 136, 4), INK),
          ((107, 56, 127, 92, 4), INK), ((132, 56, 152, 92, 4), INK), ((107, 100, 152, 136, 4), TINT)]
raw = bytearray()
for y in range(N):
    raw.append(0)
    for x in range(N):
        col, alpha = [0.0, 0.0, 0.0], 0.0
        for i, (box, rgb) in enumerate(shapes):
            x0, y0, x1, y1, r = box
            a = rr(x + .5, y + .5, at(x0), at(y0), at(x1), at(y1), r * K)
            if i == 0: col, alpha = list(rgb), a
            else: col = [o + (n - o) * a for o, n in zip(col, rgb)]
        raw += bytes(int(v) for v in col) + bytes([int(alpha * 255)])
def chunk(t, d): return struct.pack(">I", len(d)) + t + d + struct.pack(">I", zlib.crc32(t + d))
open(sys.argv[1], "wb").write(b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", struct.pack(">IIBBBBB", N, N, 8, 6, 0, 0, 0))
    + chunk(b"IDAT", zlib.compress(bytes(raw), 9)) + chunk(b"IEND", b""))
