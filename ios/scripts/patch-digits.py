#!/usr/bin/env python3
"""Redraws the "2" and "5" of Pixelify Sans, which read as an "S" at small sizes (DESIGN_UI §1).

The font's licence (SIL OFL 1.1, no reserved name) allows modified copies. Run once on a fresh
download of `PixelifySans[wght].ttf`: scripts/patch-digits.py <in.ttf> <out.ttf>
Only the glyphs' outlines and weight deltas change; both fit where the old ones were.
"""
import struct
import sys

# Glyph id → new outline, clockwise from the bottom left.
GLYPHS = {
    421: [  # two
        (60, -12), (60, 359), (423, 359), (423, 530), (161, 530), (161, 440), (60, 440), (60, 540), (151, 540),
        (151, 631), (433, 631), (433, 540), (525, 540), (525, 350), (433, 350), (433, 260), (161, 260), (161, 88), (525, 88), (525, -12),
    ],
    424: [  # five
        (151, -12), (151, 78), (60, 78), (60, 179), (161, 179), (161, 88), (423, 88), (423, 260), (60, 260), (60, 631),
        (525, 631), (525, 530), (161, 530), (161, 359), (433, 359), (433, 270), (525, 270), (525, 78), (433, 78), (433, -12),
    ],
}
# How far each coordinate moves at the heaviest weight (from the originals, so strokes match).
DX = {151: -2, 60: 1, 161: 27, 423: -9, 433: 20, 525: 17}
DY = {-12: 1, 78: -4, 179: 32, 88: 37, 260: -14, 631: 7, 530: -29, 359: 22, 270: 27, 440: -24, 540: 12, 350: -19}
ADVANCE_DELTA = 17


def u16(b, o):
    return struct.unpack_from(">H", b, o)[0]


def u32(b, o):
    return struct.unpack_from(">I", b, o)[0]


def main(src, dst):
    d = bytearray(open(src, "rb").read())
    tables = {bytes(d[12 + 16 * i:16 + 16 * i]).decode(): 12 + 16 * i for i in range(u16(d, 4))}

    def table(name):
        return u32(d, tables[name] + 8)

    for glyph, outline in GLYPHS.items():
        redraw(d, table, glyph, outline)

    head = table("head")
    struct.pack_into(">I", d, head + 8, 0)
    for record in tables.values():
        start, size = u32(d, record + 8), u32(d, record + 12)
        struct.pack_into(">I", d, record + 4, checksum(d[start:start + size]))
    struct.pack_into(">I", d, head + 8, (0xB1B0AFBA - checksum(d)) & 0xFFFFFFFF)
    open(dst, "wb").write(d)


def redraw(d, table, glyph_id, outline):
    long_loca = u16(d, table("head") + 50)
    loca = table("loca")
    span = [u32(d, loca + 4 * g) if long_loca else 2 * u16(d, loca + 2 * g) for g in (glyph_id, glyph_id + 1)]
    flags, xs, ys, px, py = bytearray(), bytearray(), bytearray(), 0, 0
    for x, y in outline:
        flag = 1
        for delta, out, short, same in ((x - px, xs, 2, 16), (y - py, ys, 4, 32)):
            if delta == 0:
                flag |= same
            elif abs(delta) < 256:
                flag |= short | (same if delta > 0 else 0)
                out.append(abs(delta))
            else:
                out += struct.pack(">h", delta)
        flags.append(flag)
        px, py = x, y
    glyph = struct.pack(">5hHH", 1, 60, -12, 525, 631, len(outline) - 1, 0) + flags + xs + ys
    put(d, table("glyf") + span[0], span[1] - span[0], glyph)

    gvar = table("gvar")
    offsets = [u32(d, gvar + 20 + 4 * g) if u16(d, gvar + 14) & 1 else 2 * u16(d, gvar + 20 + 2 * g) for g in (glyph_id, glyph_id + 1)]
    # Every point, then the four phantom points (only the advance moves).
    dx = [DX[x] for x, _ in outline] + [0, ADVANCE_DELTA, 0, 0]
    dy = [DY[y] for _, y in outline]
    deltas = b"\0" + bytes([len(dx) - 1]) + struct.pack(f">{len(dx)}b", *dx)
    deltas += bytes([len(dy) - 1]) + struct.pack(f">{len(dy)}b", *dy) + b"\x83"
    entry = struct.pack(">HHHH", 1, 8, len(deltas), 0x2000) + deltas
    put(d, gvar + u32(d, gvar + 16) + offsets[0], offsets[1] - offsets[0], entry)


def put(d, at, room, data):
    assert len(data) <= room, f"{len(data)} bytes don't fit in {room}"
    d[at:at + room] = data + b"\0" * (room - len(data))


def checksum(b):
    b = bytes(b) + b"\0" * (-len(b) % 4)
    return sum(struct.unpack(f">{len(b) // 4}I", b)) & 0xFFFFFFFF


if __name__ == "__main__":
    main(sys.argv[1], sys.argv[2])
