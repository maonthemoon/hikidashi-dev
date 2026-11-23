# /// script
# requires-python = ">=3.9"
# ///
"""Hikidashiのアイコン(assets/hikidashi.ico)を作る. 標準ライブラリだけで描く.
クレイ色の角丸の四角に, アイボリーの引き出しを2段描く. `uv run tools/make-icon.py`"""
import struct, zlib, sys, os

CLAY = (0xD9, 0x77, 0x57)
IVORY = (0xFA, 0xF9, 0xF5)
DARK = (0x14, 0x14, 0x13)

def inside_round(x, y, x0, y0, x1, y1, r):
    if x < x0 or x > x1 or y < y0 or y > y1:
        return False
    cx = min(max(x, x0 + r), x1 - r)
    cy = min(max(y, y0 + r), y1 - r)
    return (x - cx) ** 2 + (y - cy) ** 2 <= r * r

def color_at(u, v):
    # u, vは0〜1. 外側は透明
    if not inside_round(u, v, 0.04, 0.04, 0.96, 0.96, 0.2):
        return None
    for top in (0.22, 0.54):
        if inside_round(u, v, 0.2, top, 0.8, top + 0.25, 0.05):
            # 取っ手
            if inside_round(u, v, 0.4, top + 0.095, 0.6, top + 0.155, 0.03):
                return DARK
            return IVORY
    return CLAY

def render(n, ss=4):
    rows = []
    for y in range(n):
        row = bytearray([0])
        for x in range(n):
            acc = [0, 0, 0, 0]
            for sy in range(ss):
                for sx in range(ss):
                    c = color_at((x + (sx + 0.5) / ss) / n, (y + (sy + 0.5) / ss) / n)
                    if c:
                        acc[0] += c[0]; acc[1] += c[1]; acc[2] += c[2]; acc[3] += 1
            a = acc[3]
            if a:
                row += bytes([acc[0] // a, acc[1] // a, acc[2] // a, 255 * a // (ss * ss)])
            else:
                row += bytes([0, 0, 0, 0])
        rows.append(bytes(row))
    raw = b"".join(rows)
    def chunk(t, d):
        return struct.pack(">I", len(d)) + t + d + struct.pack(">I", zlib.crc32(t + d) & 0xFFFFFFFF)
    return b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", struct.pack(">IIBBBBB", n, n, 8, 6, 0, 0, 0)) + chunk(b"IDAT", zlib.compress(raw, 9)) + chunk(b"IEND", b"")

def main():
    sizes = [16, 20, 24, 32, 40, 48, 64, 256]
    pngs = [render(n, 8 if n <= 48 else 3) for n in sizes]
    out = struct.pack("<HHH", 0, 1, len(sizes))
    offset = 6 + 16 * len(sizes)
    for n, p in zip(sizes, pngs):
        out += struct.pack("<BBBBHHII", n % 256, n % 256, 0, 0, 1, 32, len(p), offset)
        offset += len(p)
    out += b"".join(pngs)
    path = os.path.join(os.path.dirname(os.path.abspath(__file__)), "..", "assets", "hikidashi.ico")
    with open(path, "wb") as f:
        f.write(out)
    print(path, len(out))

main()
