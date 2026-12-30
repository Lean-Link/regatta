"""Draws the Regatta icon and writes it as icon.svg, icon.png, icon.ico and icon.icns (for macOS), all from the shapes below.

Three boats in lanes, each further along than the one above: the bars of a Gantt chart as hulls.
Lean-Link's gold and ink, as on the Catamaran icon. The sails of the two boats behind are ink at 55%,
which reads as grey; the sail of the boat in front is emerald, the colour that means "running". Run it again after changing a shape: python src-tauri/icons/make_icon.py
"""
import struct
import sys
import zlib
from pathlib import Path

GOLD, INK, EMERALD = (0xF5, 0xBC, 0x1E), (0x0D, 0x0D, 0x0D), (0x0E, 0x91, 0x5B)
N, FINE = 256, 4  # pixels a side, and samples a side in each pixel
RADIUS = 22  # of the corners, on a square of 100

# (points on a square of 100, colour, opacity), drawn in this order.
SHAPES = []
for lane, (x, y) in enumerate(((11, 34), (31, 56), (51, 78))):
    front = lane == 2
    # The sail: its upright edge is the mast, which stands clear of the hull in the lane above.
    SHAPES.append((((x + 19, y - 21), (x + 19, y - 1.5), (x + 35, y - 1.5)), EMERALD if front else INK, 1.0 if front else 0.55))
    # The hull: flat at the stern, pointed at the bow.
    SHAPES.append((((x, y), (x + 38, y), (x + 31, y + 7.5), (x + 3, y + 7.5)), INK, 1.0))


def inside(px, py, points):
    hit = False
    for (ax, ay), (bx, by) in zip(points, points[1:] + points[:1]):
        if (ay > py) != (by > py) and px < ax + (py - ay) * (bx - ax) / (by - ay):
            hit = not hit
    return hit


def sample(px, py):
    """The colour at a point of the square of 100, or None outside the rounded square."""
    cx, cy = min(max(px, RADIUS), 100 - RADIUS), min(max(py, RADIUS), 100 - RADIUS)
    if (px - cx) ** 2 + (py - cy) ** 2 > RADIUS * RADIUS:
        return None
    colour = GOLD
    for points, paint, opacity in SHAPES:
        if inside(px, py, points):
            colour = tuple(c + (p - c) * opacity for c, p in zip(colour, paint))
    return colour


def pixel(x, y, n):
    total, covered = [0.0, 0.0, 0.0], 0
    for i in range(FINE):
        for j in range(FINE):
            colour = sample((x + (i + 0.5) / FINE) * 100 / n, (y + (j + 0.5) / FINE) * 100 / n)
            if colour:
                covered += 1
                total = [t + c for t, c in zip(total, colour)]
    if not covered:
        return (0, 0, 0, 0)
    return (*(round(t / covered) for t in total), round(255 * covered / FINE**2))


def svg():
    hexed = lambda c: "#%02x%02x%02x" % c
    lines = [
        '<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 100 100" width="1024" height="1024">',
        "  <!-- Regatta: three boats in lanes, each further along than the one above, as the bars of a Gantt",
        "       chart. Lean-Link's gold and ink; the sails behind are grey, the one in front is emerald. Made by make_icon.py: change",
        "       the shapes there, not here. -->",
        f'  <rect width="100" height="100" rx="{RADIUS}" fill="{hexed(GOLD)}"/>',
    ]
    for points, paint, opacity in SHAPES:
        path = " ".join(f"{x},{y}" for x, y in points)
        faint = "" if opacity == 1 else f' opacity="{opacity}"'
        lines.append(f'  <polygon points="{path}" fill="{hexed(paint)}"{faint}/>')
    return "\n".join(lines + ["</svg>", ""])


def png(n):
    raw = b"".join(b"\0" + bytes(c for x in range(n) for c in pixel(x, y, n)) for y in range(n))
    chunk = lambda t, d: struct.pack(">I", len(d)) + t + d + struct.pack(">I", zlib.crc32(t + d))
    return b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", struct.pack(">IIBBBBB", n, n, 8, 6, 0, 0, 0)) + chunk(b"IDAT", zlib.compress(raw, 9)) + chunk(b"IEND", b"")


here = Path(sys.argv[0]).parent
usual = png(N)
(here / "icon.svg").write_text(svg(), encoding="utf-8", newline="\n")
(here / "icon.png").write_bytes(usual)
(here / "icon.ico").write_bytes(struct.pack("<HHH", 0, 1, 1) + struct.pack("<BBBBHHII", 0, 0, 0, 0, 1, 32, len(usual), 22) + usual)
# The names are Apple's for 128, 256 and 512 pixels a side.
sizes = b"".join(t + struct.pack(">I", len(p) + 8) + p for t, p in ((b"ic07", png(128)), (b"ic08", usual), (b"ic09", png(512))))
(here / "icon.icns").write_bytes(b"icns" + struct.pack(">I", len(sizes) + 8) + sizes)
