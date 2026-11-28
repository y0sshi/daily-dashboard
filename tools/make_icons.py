# 単色背景＋太陽マークのシンプルなアイコンを生成する（標準ライブラリのみ）
# 使い方:
#   python tools/make_icons.py static                       # PWA 用 PNG
#   python tools/make_icons.py static desktop/src-tauri/icons  # ＋デスクトップアプリ用 PNG / ICO
import math
import os
import struct
import sys
import zlib


def png_bytes(size):
    bg = (0x1F, 0x6F, 0xEB)
    sun = (0xFF, 0xC8, 0x3D)
    c = size / 2
    r = size * 0.22
    ray_in = size * 0.29
    ray_out = size * 0.38
    rows = []
    for y in range(size):
        row = bytearray([0])
        for x in range(size):
            dx, dy = x + 0.5 - c, y + 0.5 - c
            d = math.hypot(dx, dy)
            col = bg
            if d <= r:
                col = sun
            elif ray_in <= d <= ray_out:
                a = (math.degrees(math.atan2(dy, dx)) + 360) % 45
                if a < 9 or a > 36:
                    col = sun
            row += bytes(col) + b"\xff"
        rows.append(bytes(row))

    def chunk(t, data):
        return struct.pack(">I", len(data)) + t + data + struct.pack(">I", zlib.crc32(t + data) & 0xFFFFFFFF)

    # RGBA（ICO / Tauri のアイコンは RGBA が必要）
    return (
        b"\x89PNG\r\n\x1a\n"
        + chunk(b"IHDR", struct.pack(">IIBBBBB", size, size, 8, 6, 0, 0, 0))
        + chunk(b"IDAT", zlib.compress(b"".join(rows), 9))
        + chunk(b"IEND", b"")
    )


def write(path, data):
    with open(path, "wb") as f:
        f.write(data)


def ico_bytes(sizes):
    """PNG を埋め込んだ ICO（Windows Vista 以降で有効）"""
    images = [png_bytes(s) for s in sizes]
    header = struct.pack("<HHH", 0, 1, len(images))
    offset = 6 + 16 * len(images)
    entries = b""
    for s, img in zip(sizes, images):
        dim = 0 if s >= 256 else s
        entries += struct.pack("<BBBBHHII", dim, dim, 0, 0, 1, 32, len(img), offset)
        offset += len(img)
    return header + entries + b"".join(images)


web_dir = sys.argv[1]
write(os.path.join(web_dir, "icon-192.png"), png_bytes(192))
write(os.path.join(web_dir, "icon-512.png"), png_bytes(512))
write(os.path.join(web_dir, "apple-touch-icon.png"), png_bytes(180))

if len(sys.argv) > 2:
    desk = sys.argv[2]
    os.makedirs(desk, exist_ok=True)
    write(os.path.join(desk, "32x32.png"), png_bytes(32))
    write(os.path.join(desk, "128x128.png"), png_bytes(128))
    write(os.path.join(desk, "128x128@2x.png"), png_bytes(256))
    write(os.path.join(desk, "icon.png"), png_bytes(512))
    write(os.path.join(desk, "icon.ico"), ico_bytes([16, 24, 32, 48, 64, 256]))
