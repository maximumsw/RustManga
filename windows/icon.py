"""Makes the program's icon for Windows out of tools/icon.py's drawing:

    python3 windows/icon.py windows/rustmanga.ico
    zig rc windows/rustmanga.rc windows/rustmanga.res

The .res file is linked by build.rs, so that building needs no tools."""
import os, struct, subprocess, sys, tempfile, zlib

SIZES = [16, 20, 24, 32, 48, 64, 256]
drawing = os.path.join(os.path.dirname(os.path.abspath(__file__)), "..", "tools", "icon.py")

def png(size):
    with tempfile.TemporaryDirectory() as d:
        out = os.path.join(d, "icon.png")
        subprocess.run([sys.executable, drawing, out, str(size)], check=True)
        return open(out, "rb").read()

def bitmap(data, n):
    """Small sizes are plain bitmaps, as not everything reads PNG there."""
    at = data.index(b"IDAT")
    raw = zlib.decompress(data[at + 4:at + 4 + struct.unpack(">I", data[at - 4:at])[0]])
    rows = [raw[y * (n * 4 + 1) + 1:(y + 1) * (n * 4 + 1)] for y in range(n)]
    pixels = b"".join(bytes((r[i + 2], r[i + 1], r[i], r[i + 3])) for r in reversed(rows) for i in range(0, n * 4, 4))
    mask = bytes((n + 31) // 32 * 4 * n)
    return struct.pack("<IiiHHIIiiII", 40, n, n * 2, 1, 32, 0, 0, 0, 0, 0, 0) + pixels + mask

images = [png(n) if n == 256 else bitmap(png(n), n) for n in SIZES]
at = 6 + 16 * len(SIZES)
head = struct.pack("<HHH", 0, 1, len(SIZES))
for n, data in zip(SIZES, images):
    head += struct.pack("<BBBBHHII", n % 256, n % 256, 0, 0, 1, 32, len(data), at)
    at += len(data)
open(sys.argv[1], "wb").write(head + b"".join(images))
