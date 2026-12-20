#!/usr/bin/env python3
"""Generate the FerKit application icon set (PNG sizes, .ico, .icns) from a procedural
squircle-gradient + geometric "F" design that mirrors assets/icons/icon.svg.

Pure Python standard library (no Pillow / ImageMagick required).
"""

import os
import struct
import zlib

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
OUT_DIR = os.path.join(ROOT, "assets", "icons")

PNG_SIZES = [16, 24, 32, 48, 64, 128, 256, 512, 1024]
ICO_SIZES = [16, 24, 32, 48, 64, 128, 256]
ICNS_SIZES = {
    "icp4": 16,
    "icp5": 32,
    "icp6": 64,
    "ic07": 128,
    "ic08": 256,
    "ic09": 512,
    "ic10": 1024,
    "ic11": 32,
    "ic12": 64,
    "ic13": 256,
    "ic14": 512,
}

# Gradient endpoints: #2563EB (blue) -> #7C3AED (violet)
C0 = (0x25, 0x63, 0xEB)
C1 = (0x7C, 0x3A, 0xED)


def _rounded_rect_sdf(u, v, margin=0.06, radius=0.21):
    half = 0.5 - margin
    qx = abs(u - 0.5) - (half - radius)
    qy = abs(v - 0.5) - (half - radius)
    outside = (max(qx, 0.0) ** 2 + max(qy, 0.0) ** 2) ** 0.5
    inside = min(max(qx, qy), 0.0)
    return outside + inside - radius


def _in_letter_f(u, v):
    # Vertical stem
    if 0.335 <= u <= 0.455 and 0.245 <= v <= 0.755:
        return True
    # Top bar
    if 0.335 <= u <= 0.700 and 0.245 <= v <= 0.365:
        return True
    # Middle bar
    if 0.335 <= u <= 0.625 and 0.445 <= v <= 0.565:
        return True
    return False


def _sample(u, v):
    if _rounded_rect_sdf(u, v) > 0.0:
        return (0, 0, 0, 0)
    if _in_letter_f(u, v):
        return (255, 255, 255, 255)
    t = (u + v - 0.12) / 1.76
    t = 0.0 if t < 0.0 else 1.0 if t > 1.0 else t
    r = int(C0[0] + (C1[0] - C0[0]) * t + 0.5)
    g = int(C0[1] + (C1[1] - C0[1]) * t + 0.5)
    b = int(C0[2] + (C1[2] - C0[2]) * t + 0.5)
    return (r, g, b, 255)


def render_rgba(size):
    """Render an anti-aliased RGBA image of `size` x `size` via 4x4 supersampling."""
    samples = 4
    inv = 1.0 / (samples * size)
    rows = []
    for y in range(size):
        row = bytearray(size * 4)
        for x in range(size):
            r = g = b = a = 0
            for sy in range(samples):
                v = (y * samples + sy + 0.5) * inv
                for sx in range(samples):
                    u = (x * samples + sx + 0.5) * inv
                    sr, sg, sb, sa = _sample(u, v)
                    r += sr * sa
                    g += sg * sa
                    b += sb * sa
                    a += sa
            n = samples * samples
            if a == 0:
                rows_px = (0, 0, 0, 0)
            else:
                rows_px = (
                    (r + a // 2) // a,
                    (g + a // 2) // a,
                    (b + a // 2) // a,
                    (a + n // 2) // n,
                )
            i = x * 4
            row[i : i + 4] = bytes(rows_px)
        rows.append(bytes(row))
    return rows


def write_png(path, size, rows):
    def chunk(tag, data):
        return (
            struct.pack(">I", len(data))
            + tag
            + data
            + struct.pack(">I", zlib.crc32(tag + data) & 0xFFFFFFFF)
        )

    raw = b"".join(b"\x00" + row for row in rows)
    ihdr = struct.pack(">IIBBBBB", size, size, 8, 6, 0, 0, 0)
    png = (
        b"\x89PNG\r\n\x1a\n"
        + chunk(b"IHDR", ihdr)
        + chunk(b"IDAT", zlib.compress(raw, 9))
        + chunk(b"IEND", b"")
    )
    with open(path, "wb") as fh:
        fh.write(png)


def write_ico(path, png_by_size):
    sizes = [s for s in ICO_SIZES if s in png_by_size]
    header = struct.pack("<HHH", 0, 1, len(sizes))
    offset = 6 + 16 * len(sizes)
    entries = []
    blobs = []
    for size in sizes:
        data = png_by_size[size]
        dim = 0 if size >= 256 else size
        entries.append(
            struct.pack("<BBBBHHII", dim, dim, 0, 0, 1, 32, len(data), offset)
        )
        blobs.append(data)
        offset += len(data)
    with open(path, "wb") as fh:
        fh.write(header + b"".join(entries) + b"".join(blobs))


def write_icns(path, png_by_size):
    chunks = []
    for code, size in ICNS_SIZES.items():
        data = png_by_size[size]
        chunk = code.encode("ascii") + struct.pack(">I", len(data) + 8) + data
        chunks.append(chunk)
    body = b"".join(chunks)
    with open(path, "wb") as fh:
        fh.write(b"icns" + struct.pack(">I", len(body) + 8) + body)


def main():
    os.makedirs(OUT_DIR, exist_ok=True)
    png_by_size = {}
    for size in PNG_SIZES:
        rows = render_rgba(size)
        target = os.path.join(OUT_DIR, f"icon-{size}.png")
        if size == 1024:
            # Keep the canvas at 1024; copy alias for app bundlers expecting icon.png
            pass
        write_png(target, size, rows)
        # Re-encode to bytes for ICO/ICNS embedding
        with open(target, "rb") as fh:
            png_by_size[size] = fh.read()
        print(f"wrote {target}")
    # Copy 512 PNG as the canonical Linux/window icon.png
    with open(os.path.join(OUT_DIR, "icon-512.png"), "rb") as src:
        with open(os.path.join(OUT_DIR, "icon.png"), "wb") as dst:
            dst.write(src.read())
    write_ico(os.path.join(OUT_DIR, "icon.ico"), png_by_size)
    print("wrote", os.path.join(OUT_DIR, "icon.ico"))
    write_icns(os.path.join(OUT_DIR, "icon.icns"), png_by_size)
    print("wrote", os.path.join(OUT_DIR, "icon.icns"))


if __name__ == "__main__":
    main()
