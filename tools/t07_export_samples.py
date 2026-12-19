"""T0.7 export-compatibility samples (PLAN §17, Q1).

Writes the same 3000 x 1500 mm sheet layout in several DXF variants so the owner can check which ones the laser
software accepts:

  A1_R2000_polylines.dxf   full R2000 (written by ezdxf): closed LWPOLYLINE with bulges   <- planned default (Q1)
  A2_R2000_lines_arcs.dxf  full R2000: LINE / ARC / CIRCLE
  A3_R12_polylines.dxf     R12: POLYLINE/VERTEX with bulges
  A4_R12_lines_arcs.dxf    R12: LINE / ARC / CIRCLE
  B1_R2000_minimal.dxf     minimal R2000 (only HEADER, LAYER table, ENTITIES) with LWPOLYLINE
  B2_R12_minimal.dxf       minimal R12 (only HEADER, LAYER table, ENTITIES) with POLYLINE

Every file contains: layers CUT and MARK, units mm ($INSUNITS = 4), origin at the bottom-left sheet corner, no sheet
border, holes written before their outline, TEXT on MARK (kept readable on mirrored parts), a bend line on MARK, and
two mirrored parts (an L-bracket and a gusset next to their normal copies).

Run:  pip install ezdxf==1.4.5 && python3 tools/t07_export_samples.py samples/export-compat
"""

import math
import sys
from pathlib import Path

import ezdxf

# ---------------------------------------------------------------------------------------------- geometry
# A contour is a list of segments. Line: ("L", (x0, y0), (x1, y1)). Arc: ("A", (cx, cy), r, a0, a1, ccw) in degrees,
# travelling from angle a0 to a1 in the given direction.


def arc_pt(c, r, a):
    return (c[0] + r * math.cos(math.radians(a)), c[1] + r * math.sin(math.radians(a)))


def seg_start(s):
    return s[1] if s[0] == "L" else arc_pt(s[1], s[2], s[3])


def sweep(s):
    """Signed sweep in degrees (positive = CCW)."""
    _, _, _, a0, a1, ccw = s
    d = (a1 - a0) % 360.0
    if ccw:
        return d if d != 0 else 360.0
    return -((a0 - a1) % 360.0 or 360.0)


def transform_pt(p, mirror, dx, dy):
    x, y = p
    if mirror:
        x = -x
    return (x + dx, y + dy)


def transform_seg(s, mirror, dx, dy):
    if s[0] == "L":
        return ("L", transform_pt(s[1], mirror, dx, dy), transform_pt(s[2], mirror, dx, dy))
    _, c, r, a0, a1, ccw = s
    if mirror:
        # x -> -x: angle a -> 180 - a and the travel direction flips (PLAN §10.2, Appendix B)
        return ("A", transform_pt(c, True, dx, dy), r, 180.0 - a0, 180.0 - a1, not ccw)
    return ("A", transform_pt(c, False, dx, dy), r, a0, a1, ccw)


def transform_contour(cont, mirror, dx, dy):
    out = [transform_seg(s, mirror, dx, dy) for s in cont]
    if mirror:  # keep the original orientation (outer CCW, holes CW): reverse travel
        out = [reverse_seg(s) for s in reversed(out)]
    return out


def reverse_seg(s):
    if s[0] == "L":
        return ("L", s[2], s[1])
    _, c, r, a0, a1, ccw = s
    return ("A", c, r, a1, a0, not ccw)


def rect(x, y, w, h, cw=False):
    p = [(x, y), (x + w, y), (x + w, y + h), (x, y + h)]
    if cw:
        p.reverse()
    return [("L", p[i], p[(i + 1) % 4]) for i in range(4)]


def circle(c, r, cw=False):
    # two half arcs so it also works as a polyline
    if cw:
        return [("A", c, r, 0.0, 180.0, False), ("A", c, r, 180.0, 0.0, False)]
    return [("A", c, r, 0.0, 180.0, True), ("A", c, r, 180.0, 360.0, True)]


def obround(x, y, length, width, cw=False):
    r = width / 2.0
    c0, c1 = (x + r, y + r), (x + length - r, y + r)
    cont = [
        ("L", (x + r, y), (x + length - r, y)),
        ("A", c1, r, 270.0, 90.0, True),
        ("L", (x + length - r, y + width), (x + r, y + width)),
        ("A", c0, r, 90.0, 270.0, True),
    ]
    return [reverse_seg(s) for s in reversed(cont)] if cw else cont


def bracket():
    """L-bracket 160 x 100, arm 50, inner fillet R15, hole Ø16. Local coordinates."""
    outer = [
        ("L", (0, 0), (160, 0)),
        ("L", (160, 0), (160, 50)),
        ("L", (160, 50), (65, 50)),
        ("A", (65, 65), 15.0, 270.0, 180.0, False),  # concave fillet: CW arc
        ("L", (50, 65), (50, 100)),
        ("L", (50, 100), (0, 100)),
        ("L", (0, 100), (0, 0)),
    ]
    holes = [circle((25, 25), 8.0, cw=True), circle((135, 25), 8.0, cw=True)]
    return outer, holes, [((20, 70), 8.0, "L-01")], []


def gusset():
    """Gusset 150 x 150 with a concave quarter-circle edge R100 and a hole."""
    outer = [
        ("L", (0, 0), (150, 0)),
        ("L", (150, 0), (150, 50)),
        ("A", (150, 150), 100.0, 270.0, 180.0, False),
        ("L", (50, 150), (0, 150)),
        ("L", (0, 150), (0, 0)),
    ]
    return outer, [circle((30, 30), 10.0, cw=True)], [((15, 110), 6.0, "G-02")], []


def plate():
    outer = rect(0, 0, 300, 150)
    holes = [circle((40, 75), 12.0, cw=True), circle((260, 75), 12.0, cw=True), rect(120, 50, 60, 50, cw=True)]
    marks = [[(150, 10), (150, 40)]]  # bend line
    return outer, holes, [((20, 120), 12.0, "P-101")], marks


def slot_part():
    return obround(0, 0, 220, 60), [obround(40, 20, 140, 20, cw=True)], [], []


def washer():
    return circle((60, 60), 60.0), [circle((60, 60), 22.0, cw=True)], [], []


def layout():
    """List of (part, mirror, dx, dy). Sheet 3000 x 1500, edge margin >= 5 mm, spacing >= 10 mm."""
    return [
        (plate(), False, 50, 50),
        (plate(), False, 400, 50),
        (slot_part(), False, 50, 250),
        (washer(), False, 320, 250),
        (washer(), False, 470, 250),
        (bracket(), False, 50, 450),
        (bracket(), True, 400, 450),  # mirrored: occupies x in [240, 400]
        (gusset(), False, 50, 600),
        (gusset(), True, 400, 600),  # mirrored: occupies x in [250, 400]
    ]


# ---------------------------------------------------------------------------------------------- writers


def bulge_of(s):
    return math.tan(math.radians(sweep(s)) / 4.0) if s[0] == "A" else 0.0


def poly_points(cont):
    return [(*seg_start(s), bulge_of(s)) for s in cont]


def add_contour(msp, cont, mode, layer):
    if mode == "polylines_r2000":
        msp.add_lwpolyline(poly_points(cont), format="xyb", close=True, dxfattribs={"layer": layer})
    elif mode == "polylines_r12":
        pl = msp.add_polyline2d([], close=True, dxfattribs={"layer": layer})
        pl.append_formatted_vertices(poly_points(cont), format="xyb")
    else:
        if len(cont) == 2 and all(s[0] == "A" for s in cont) and cont[0][1] == cont[1][1]:
            msp.add_circle(cont[0][1], cont[0][2], dxfattribs={"layer": layer})
            return
        for s in cont:
            if s[0] == "L":
                msp.add_line(s[1], s[2], dxfattribs={"layer": layer})
            else:
                _, c, r, a0, a1, ccw = s
                start, end = (a0, a1) if ccw else (a1, a0)  # DXF ARC is always CCW
                msp.add_arc(c, r, start % 360.0, end % 360.0, dxfattribs={"layer": layer})


def write_ezdxf(path, version, mode):
    doc = ezdxf.new(version, setup=False)
    doc.header["$INSUNITS"] = 4
    doc.header["$MEASUREMENT"] = 1
    doc.layers.add("CUT", color=7)
    doc.layers.add("MARK", color=3)
    msp = doc.modelspace()
    for (outer, holes, texts, marks), mirror, dx, dy in layout():
        for h in holes:  # holes before the outline (PLAN §10.2)
            add_contour(msp, transform_contour(h, mirror, dx, dy), mode, "CUT")
        add_contour(msp, transform_contour(outer, mirror, dx, dy), mode, "CUT")
        for m in marks:
            a, b = (transform_pt(p, mirror, dx, dy) for p in m)
            msp.add_line(a, b, dxfattribs={"layer": "MARK"})
        for pos, h, t in texts:
            p = transform_pt(pos, mirror, dx, dy)
            if mirror:  # keep text readable: anchor stays left of the text
                p = (p[0] - h * 0.7 * len(t), p[1])
            msp.add_text(t, height=h, dxfattribs={"layer": "MARK", "insert": p})
    doc.saveas(path)


def write_minimal(path, version, mode):
    """Bare structure: HEADER, LAYER table, ENTITIES. R2000 entities get handles and subclass markers."""
    r2000 = version == "R2000"
    out = []
    handle = [0x100]

    def g(code, value):
        out.append(f"{code:>3}\n{value}\n")

    def ent(kind, layer, sub=None):
        g(0, kind)
        if r2000:
            handle[0] += 1
            g(5, f"{handle[0]:X}")
            g(100, "AcDbEntity")
        g(8, layer)
        if r2000 and sub:
            g(100, sub)

    g(0, "SECTION"), g(2, "HEADER"), g(9, "$ACADVER"), g(1, "AC1015" if r2000 else "AC1009")
    g(9, "$INSUNITS"), g(70, 4), g(0, "ENDSEC")
    g(0, "SECTION"), g(2, "TABLES"), g(0, "TABLE"), g(2, "LAYER"), g(70, 3)
    for name, color in (("0", 7), ("CUT", 7), ("MARK", 3)):
        g(0, "LAYER"), g(2, name), g(70, 0), g(62, color), g(6, "CONTINUOUS")
    g(0, "ENDTAB"), g(0, "ENDSEC")
    g(0, "SECTION"), g(2, "ENTITIES")
    for (outer, holes, texts, marks), mirror, dx, dy in layout():
        for cont in [*holes, outer]:
            pts = poly_points(transform_contour(cont, mirror, dx, dy))
            if r2000:
                ent("LWPOLYLINE", "CUT", "AcDbPolyline")
                g(90, len(pts)), g(70, 1)
                for x, y, b in pts:
                    g(10, f"{x:.6f}"), g(20, f"{y:.6f}")
                    if b:
                        g(42, f"{b:.12f}")
            else:
                ent("POLYLINE", "CUT")
                g(66, 1), g(10, 0), g(20, 0), g(30, 0), g(70, 1)
                for x, y, b in pts:
                    ent("VERTEX", "CUT")
                    g(10, f"{x:.6f}"), g(20, f"{y:.6f}"), g(30, 0)
                    if b:
                        g(42, f"{b:.12f}")
                ent("SEQEND", "CUT")
        for m in marks:
            a, b = (transform_pt(p, mirror, dx, dy) for p in m)
            ent("LINE", "MARK", "AcDbLine")
            g(10, a[0]), g(20, a[1]), g(30, 0), g(11, b[0]), g(21, b[1]), g(31, 0)
        for pos, h, t in texts:
            p = transform_pt(pos, mirror, dx, dy)
            if mirror:
                p = (p[0] - h * 0.7 * len(t), p[1])
            ent("TEXT", "MARK", "AcDbText")
            g(10, p[0]), g(20, p[1]), g(30, 0), g(40, h), g(1, t)
            if r2000:
                g(100, "AcDbText")
    g(0, "ENDSEC"), g(0, "EOF")
    Path(path).write_text("".join(out), encoding="ascii")


def main():
    out = Path(sys.argv[1] if len(sys.argv) > 1 else "samples/export-compat")
    out.mkdir(parents=True, exist_ok=True)
    write_ezdxf(out / "A1_R2000_polylines.dxf", "R2000", "polylines_r2000")
    write_ezdxf(out / "A2_R2000_lines_arcs.dxf", "R2000", "lines_arcs")
    write_ezdxf(out / "A3_R12_polylines.dxf", "R12", "polylines_r12")
    write_ezdxf(out / "A4_R12_lines_arcs.dxf", "R12", "lines_arcs")
    write_minimal(out / "B1_R2000_minimal.dxf", "R2000", "polylines")
    write_minimal(out / "B2_R12_minimal.dxf", "R12", "polylines")
    print(f"wrote 6 files to {out}")


if __name__ == "__main__":
    main()
