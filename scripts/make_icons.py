#!/usr/bin/env python3
"""Generate the app icons from one black-and-white drawing.

Writes PNG, ICO and ICNS files into apps/desktop/src-tauri/icons.
Uses only the Python standard library.
"""

import math
import os
import struct
import zlib

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
OUT = os.path.join(ROOT, "apps", "desktop", "src-tauri", "icons")
os.makedirs(OUT, exist_ok=True)

BG = (10, 10, 10)
INK = (242, 242, 242)


def clamp01(v):
    return 0.0 if v < 0 else 1.0 if v > 1 else v


def sd_round_box(px, py, cx, cy, hx, hy, r):
    qx = abs(px - cx) - (hx - r)
    qy = abs(py - cy) - (hy - r)
    ax = max(qx, 0.0)
    ay = max(qy, 0.0)
    return math.hypot(ax, ay) + min(max(qx, qy), 0.0) - r


def sd_segment(px, py, x1, y1, x2, y2):
    dx, dy = x2 - x1, y2 - y1
    t = ((px - x1) * dx + (py - y1) * dy) / (dx * dx + dy * dy)
    t = 0.0 if t < 0 else 1.0 if t > 1 else t
    return math.hypot(px - (x1 + dx * t), py - (y1 + dy * t))


def render(size):
    """The trackpad zone map: outer pad, timeline strip and two right-hand lanes."""
    simple = size <= 48
    k = 1024.0 / size
    glyph_half = 27.0 if simple else 19.0
    line_half = 25.0 if simple else 18.0
    out = bytearray()
    for y in range(size):
        py = (y + 0.5) * k
        for x in range(size):
            px = (x + 0.5) * k
            d_bg = sd_round_box(px, py, 512.0, 512.0, 448.0, 448.0, 208.0)
            a_bg = clamp01(0.5 - d_bg / k)
            if a_bg <= 0.0:
                out += b"\x00\x00\x00\x00"
                continue
            d_glyph = abs(sd_round_box(px, py, 512.0, 512.0, 300.0, 300.0, 84.0)) - glyph_half
            # Timeline strip at the bottom of the pad.
            d_glyph = min(d_glyph, sd_segment(px, py, 212.0, 624.0, 812.0, 624.0) - line_half)
            # Brightness lane and volume lane on the right side.
            d_glyph = min(d_glyph, sd_segment(px, py, 566.0, 212.0, 566.0, 624.0) - line_half)
            if not simple:
                d_glyph = min(d_glyph, sd_segment(px, py, 718.0, 212.0, 718.0, 624.0) - line_half)
            a_ink = clamp01(0.5 - d_glyph / k)
            r = BG[0] + (INK[0] - BG[0]) * a_ink
            g = BG[1] + (INK[1] - BG[1]) * a_ink
            b = BG[2] + (INK[2] - BG[2]) * a_ink
            out += bytes((int(r + 0.5), int(g + 0.5), int(b + 0.5), int(a_bg * 255.0 + 0.5)))
    return bytes(out)


def png_bytes(size, rgba):
    def chunk(tag, data):
        body = tag + data
        return struct.pack(">I", len(data)) + body + struct.pack(">I", zlib.crc32(body) & 0xFFFFFFFF)

    raw = b"".join(b"\x00" + rgba[y * size * 4:(y + 1) * size * 4] for y in range(size))
    ihdr = struct.pack(">IIBBBBB", size, size, 8, 6, 0, 0, 0)
    return b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", ihdr) + chunk(b"IDAT", zlib.compress(raw, 9)) + chunk(b"IEND", b"")


def icns_bytes(entries):
    body = b"".join(tag + struct.pack(">I", len(data) + 8) + data for tag, data in entries)
    return b"icns" + struct.pack(">I", len(body) + 8) + body


def ico_bytes(entries):
    header = struct.pack("<HHH", 0, 1, len(entries))
    offset = 6 + 16 * len(entries)
    table = b""
    data = b""
    for size, blob in entries:
        dim = size if size < 256 else 0
        table += struct.pack("<BBBBHHII", dim, dim, 0, 0, 1, 32, len(blob), offset)
        offset += len(blob)
        data += blob
    return header + table + data


def main():
    sizes = [16, 32, 48, 64, 128, 256, 512, 1024]
    images = {s: png_bytes(s, render(s)) for s in sizes}
    with open(os.path.join(OUT, "32x32.png"), "wb") as f:
        f.write(images[32])
    with open(os.path.join(OUT, "128x128.png"), "wb") as f:
        f.write(images[128])
    with open(os.path.join(OUT, "128x128@2x.png"), "wb") as f:
        f.write(images[256])
    with open(os.path.join(OUT, "icon.png"), "wb") as f:
        f.write(images[512])

    mac_types = [
        (b"icp4", 16), (b"icp5", 32), (b"icp6", 64),
        (b"ic07", 128), (b"ic08", 256), (b"ic09", 512), (b"ic10", 1024),
        (b"ic11", 32), (b"ic12", 64), (b"ic13", 256), (b"ic14", 512),
    ]
    with open(os.path.join(OUT, "icon.icns"), "wb") as f:
        f.write(icns_bytes([(tag, images[s]) for tag, s in mac_types]))

    with open(os.path.join(OUT, "icon.ico"), "wb") as f:
        f.write(ico_bytes([(s, images[s]) for s in (16, 32, 48, 64, 128, 256)]))
    print("icons written to", OUT)


if __name__ == "__main__":
    main()
