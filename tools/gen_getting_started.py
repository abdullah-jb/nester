"""Sample parts for the user guide (PLAN T7.3).

Writes a small, made-up job that a new user can try: a few machine parts whose file names carry the quantity, a washer
to try gap filling with, one "old arranged sheet" to try splitting, and a quantity list to paste from a spreadsheet.

All files are DXF R2000 in millimetres, cut lines on layer CUT and text on layer MARK.

Run:  pip install ezdxf==1.4.5 && python3 tools/gen_getting_started.py samples/getting-started
"""

import math
import sys
from pathlib import Path

import ezdxf

CUT = {"layer": "CUT"}
MARK = {"layer": "MARK"}


def new_doc():
    doc = ezdxf.new("R2000", setup=False)
    doc.header["$INSUNITS"] = 4  # millimetres
    doc.layers.add("CUT", color=7)
    doc.layers.add("MARK", color=1)
    return doc


def polygon(msp, points, dx=0.0, dy=0.0):
    msp.add_lwpolyline([(x + dx, y + dy) for x, y in points], close=True, dxfattribs=CUT)


def circle(msp, x, y, diameter):
    msp.add_circle((x, y), diameter / 2, dxfattribs=CUT)


def rounded_rect(msp, x, y, w, h, r):
    """A rectangle with rounded corners as one closed polyline (bulge = tan(90 deg / 4))."""
    b = math.tan(math.radians(90) / 4)
    pts = [
        (x + r, y, 0),
        (x + w - r, y, b),
        (x + w, y + r, 0),
        (x + w, y + h - r, b),
        (x + w - r, y + h, 0),
        (x + r, y + h, b),
        (x, y + h - r, 0),
        (x, y + r, b),
    ]
    msp.add_lwpolyline(pts, format="xyb", close=True, dxfattribs=CUT)


def text(msp, value, x, y, height=10):
    msp.add_text(value, height=height, dxfattribs=MARK).set_placement((x, y))


def base_plate(msp, dx=0.0, dy=0.0):
    rounded_rect(msp, dx, dy, 300, 200, 15)
    for x in (30, 270):
        for y in (30, 170):
            circle(msp, dx + x, dy + y, 14)
    rounded_rect(msp, dx + 90, dy + 80, 120, 40, 20)
    text(msp, "BASE", dx + 125, dy + 140, 14)


def flange(msp, dx=0.0, dy=0.0):
    cx, cy = dx + 110, dy + 110
    circle(msp, cx, cy, 220)
    circle(msp, cx, cy, 100)
    for i in range(8):
        a = math.radians(22.5 + 45 * i)
        circle(msp, cx + 85 * math.cos(a), cy + 85 * math.sin(a), 14)


L_BRACKET = [(0, 0), (160, 0), (160, 45), (45, 45), (45, 120), (0, 120)]


def l_bracket(msp, dx=0.0, dy=0.0):
    polygon(msp, L_BRACKET, dx, dy)
    circle(msp, dx + 135, dy + 22, 11)
    circle(msp, dx + 22, dy + 95, 11)


GUSSET = [(0, 0), (130, 0), (130, 15), (15, 130), (0, 130)]


def gusset(msp, dx=0.0, dy=0.0):
    polygon(msp, GUSSET, dx, dy)
    circle(msp, dx + 30, dy + 30, 18)


def washer(msp, dx=0.0, dy=0.0):
    circle(msp, dx + 25, dy + 25, 50)
    circle(msp, dx + 25, dy + 25, 21)


def arranged_sheet(msp):
    """Parts that someone already laid out inside a drawn sheet border, as in an old production file."""
    polygon(msp, [(0, 0), (1000, 0), (1000, 500), (0, 500)])
    for i in range(3):
        base_plate(msp, 30 + i * 320, 30)
    for i in range(4):
        l_bracket(msp, 30 + i * 175, 260)
    for i in range(2):
        gusset(msp, 740 + i * 115, 340 - i * 5)


FILES = {
    "base-plate_x6.dxf": base_plate,
    "flange_x8.dxf": flange,
    "bracket-L_x24.dxf": l_bracket,
    "gusset_x24.dxf": gusset,
    "washer.dxf": washer,
    "old-arranged-sheet.dxf": arranged_sheet,
}

# For "Paste quantities from Excel": part name and quantity, separated by a tab.
QUANTITIES = [("base-plate_x6", 10), ("flange_x8", 4), ("bracket-L_x24", 30), ("gusset_x24", 16)]


def main(out_dir: Path):
    out_dir.mkdir(parents=True, exist_ok=True)
    for name, draw in FILES.items():
        doc = new_doc()
        draw(doc.modelspace())
        doc.saveas(out_dir / name)
    (out_dir / "quantities.tsv").write_text(
        "".join(f"{n}\t{q}\n" for n, q in QUANTITIES), encoding="utf-8", newline="\n"
    )


if __name__ == "__main__":
    main(Path(sys.argv[1] if len(sys.argv) > 1 else "samples/getting-started"))
