"""Draws icon.ico: a triage tag on the blue of the interface. Run: python icon.py"""
import struct
import zlib
from pathlib import Path

BLUE, WHITE = (0x14, 0x30, 0x5C), (0xFF, 0xFF, 0xFF)
BANDS = [(0x17, 0x18, 0x1A), (0xC8, 0x1E, 0x26), (0xF5, 0xB7, 0x00), (0x1A, 0x7A, 0x42)]
SAMPLES = 8


def colour(x, y):
    """Colour at a point of the 16-unit grid, which keeps the bands sharp at 16 px."""
    dx, dy = max(3 - x, x - 13, 0), max(3 - y, y - 13, 0)
    if dx * dx + dy * dy > 9:
        return None
    if not (3 <= x < 13 and 1 <= y < 15) or x - 3 + y - 1 < 2 or 13 - x + y - 1 < 2:
        return BLUE
    if y >= 7:
        return BANDS[int(y - 7) // 2]
    return BLUE if (x - 8) ** 2 + (y - 3.5) ** 2 < 1 else WHITE


def png(size):
    step = 16 / size / SAMPLES
    rows = bytearray()
    for py in range(size):
        rows.append(0)
        for px in range(size):
            hits = [colour((px * SAMPLES + i + 0.5) * step, (py * SAMPLES + j + 0.5) * step) for i in range(SAMPLES) for j in range(SAMPLES)]
            seen = [c for c in hits if c]
            rows += bytes(sum(c[k] for c in seen) // len(seen) if seen else 0 for k in range(3))
            rows.append(255 * len(seen) // len(hits))
    chunk = lambda kind, data: struct.pack(">I", len(data)) + kind + data + struct.pack(">I", zlib.crc32(kind + data))
    return b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", struct.pack(">IIBBBBB", size, size, 8, 6, 0, 0, 0)) + chunk(b"IDAT", zlib.compress(bytes(rows), 9)) + chunk(b"IEND", b"")


images = [(s, png(s)) for s in (32, 16, 20, 24, 48, 64, 256)]  # Tauri uses the first one for the window
offset = 6 + 16 * len(images)
header, body = struct.pack("<HHH", 0, 1, len(images)), b""
for size, data in images:
    header += struct.pack("<BBBBHHII", size % 256, size % 256, 0, 0, 1, 32, len(data), offset + len(body))
    body += data
Path(__file__).with_name("icon.ico").write_bytes(header + body)
