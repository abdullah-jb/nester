//! Corpus cases: one DXF per edge case (PLAN §14.2, Appendix A), each with its expectation.

use super::emit::*;

/// Expected import result for one corpus file. Field meanings are documented in
/// `testdata/dxf/synthetic/README.md`.
#[derive(Default, Clone)]
pub struct Expect {
    pub description: &'static str,
    pub units: &'static str,
    pub parts: Option<u32>,
    pub unique_parts: Option<u32>,
    pub holes: Option<u32>,
    pub border: bool,
    pub issues: &'static [&'static str],
    pub texts: Option<u32>,
    pub part_bbox_mm: Option<(f64, f64)>,
    pub notes: &'static str,
}

pub enum Bytes {
    Text(String),
    Raw(Vec<u8>),
}

pub struct Case {
    pub name: &'static str,
    pub data: Bytes,
    pub expect: Expect,
}

const CUT: &str = "CUT";

fn ascii(d: &Doc) -> Bytes {
    Bytes::Text(d.to_ascii())
}

fn doc(layers: &[&str]) -> Doc {
    let mut d = Doc::new(Ver::R2000);
    for l in layers {
        d.layers.push(Layer {
            name: (*l).into(),
            off: false,
            frozen: false,
        });
    }
    d
}

/// L-shaped bracket 120 × 80 (arm width 40) with one Ø16 hole; outline CCW.
fn bracket(dx: f64, dy: f64, deg: f64) -> Vec<Ent> {
    let outline = [
        (0.0, 0.0, 0.0),
        (120.0, 0.0, 0.0),
        (120.0, 40.0, 0.0),
        (40.0, 40.0, 0.0),
        (40.0, 80.0, 0.0),
        (0.0, 80.0, 0.0),
    ];
    let c = (0.0, 0.0);
    vec![
        lwpoly(CUT, &place(&outline, c, deg, (dx, dy)), true),
        circle(CUT, rot_pt((20.0, 20.0), c, deg, (dx, dy)), 8.0),
    ]
}

/// Plate 100 × 60 with two Ø12 holes.
fn plate(dx: f64, dy: f64, deg: f64) -> Vec<Ent> {
    let outline = [
        (0.0, 0.0, 0.0),
        (100.0, 0.0, 0.0),
        (100.0, 60.0, 0.0),
        (0.0, 60.0, 0.0),
    ];
    let c = (0.0, 0.0);
    vec![
        lwpoly(CUT, &place(&outline, c, deg, (dx, dy)), true),
        circle(CUT, rot_pt((20.0, 30.0), c, deg, (dx, dy)), 6.0),
        circle(CUT, rot_pt((80.0, 30.0), c, deg, (dx, dy)), 6.0),
    ]
}

/// Washer Ø80 / Ø30 centred at (cx, cy).
fn washer(cx: f64, cy: f64) -> Vec<Ent> {
    vec![circle(CUT, (cx, cy), 40.0), circle(CUT, (cx, cy), 15.0)]
}

/// Rounded rectangle w × h with corner radius r built from LINE + ARC entities.
fn rounded_rect_lines_arcs(x: f64, y: f64, w: f64, h: f64, r: f64) -> Vec<Ent> {
    vec![
        line(CUT, (x + r, y), (x + w - r, y)),
        arc(CUT, (x + w - r, y + r), r, 270.0, 360.0),
        line(CUT, (x + w, y + r), (x + w, y + h - r)),
        arc(CUT, (x + w - r, y + h - r), r, 0.0, 90.0),
        line(CUT, (x + w - r, y + h), (x + r, y + h)),
        arc(CUT, (x + r, y + h - r), r, 90.0, 180.0),
        line(CUT, (x, y + h - r), (x, y + r)),
        arc(CUT, (x + r, y + r), r, 180.0, 270.0),
    ]
}

pub fn all() -> Vec<Case> {
    let mut v = Vec::new();

    // 1. simple rectangle
    {
        let mut d = doc(&[CUT]);
        d.push(rect(CUT, 0.0, 0.0, 100.0, 50.0));
        v.push(Case {
            name: "simple_rect",
            data: ascii(&d),
            expect: Expect {
                description: "One closed LWPOLYLINE rectangle 100 x 50 mm",
                units: "mm",
                parts: Some(1),
                unique_parts: Some(1),
                holes: Some(0),
                part_bbox_mm: Some((100.0, 50.0)),
                ..Default::default()
            },
        });
    }

    // 2. plate with holes (circles + a rectangular slot)
    {
        let mut d = doc(&[CUT]);
        d.push(rect(CUT, 0.0, 0.0, 200.0, 100.0));
        d.push(circle(CUT, (40.0, 50.0), 10.0));
        d.push(circle(CUT, (160.0, 50.0), 10.0));
        d.push(lwpoly(
            CUT,
            &[
                (80.0, 40.0, 0.0),
                (80.0, 60.0, 0.0),
                (120.0, 60.0, 0.0),
                (120.0, 40.0, 0.0),
            ],
            true,
        )); // CW on purpose
        v.push(Case {
            name: "plate_with_holes",
            data: ascii(&d),
            expect: Expect {
                description: "Plate 200 x 100 with two circles and one rectangular hole drawn clockwise",
                units: "mm",
                parts: Some(1),
                unique_parts: Some(1),
                holes: Some(3),
                part_bbox_mm: Some((200.0, 100.0)),
                notes: "Hole orientation is normalized on import whatever the drawing direction",
                ..Default::default()
            },
        });
    }

    // 3. lines and arcs
    {
        let mut d = doc(&[CUT]);
        d.extend(rounded_rect_lines_arcs(0.0, 0.0, 150.0, 80.0, 15.0));
        v.push(Case {
            name: "lines_arcs",
            data: ascii(&d),
            expect: Expect {
                description: "Rounded rectangle 150 x 80 (R15) made of separate LINE and ARC entities",
                units: "mm",
                parts: Some(1),
                unique_parts: Some(1),
                holes: Some(0),
                part_bbox_mm: Some((150.0, 80.0)),
                ..Default::default()
            },
        });
    }

    // 4. bulges: obround slot part 120 x 40 with an obround hole
    {
        let mut d = doc(&[CUT]);
        let b = bulge(180.0);
        d.push(lwpoly(
            CUT,
            &[
                (20.0, 0.0, 0.0),
                (100.0, 0.0, b),
                (100.0, 40.0, 0.0),
                (20.0, 40.0, b),
            ],
            true,
        ));
        d.push(lwpoly(
            CUT,
            &[
                (40.0, 15.0, 0.0),
                (80.0, 15.0, b),
                (80.0, 25.0, 0.0),
                (40.0, 25.0, b),
            ],
            true,
        ));
        v.push(Case {
            name: "bulges",
            data: ascii(&d),
            expect: Expect {
                description: "Obround 120 x 40 and an obround hole, both LWPOLYLINE with bulges",
                units: "mm",
                parts: Some(1),
                unique_parts: Some(1),
                holes: Some(1),
                part_bbox_mm: Some((120.0, 40.0)),
                ..Default::default()
            },
        });
    }

    // 5. inch units
    {
        let mut d = doc(&[CUT]);
        d.units = Some(1);
        d.push(rect(CUT, 0.0, 0.0, 4.0, 2.0));
        d.push(circle(CUT, (2.0, 1.0), 0.5));
        v.push(Case {
            name: "inch_units",
            data: ascii(&d),
            expect: Expect {
                description: "$INSUNITS = 1 (inch): rectangle 4 x 2 in with a Ø1 in hole",
                units: "inch",
                parts: Some(1),
                holes: Some(1),
                part_bbox_mm: Some((101.6, 50.8)),
                ..Default::default()
            },
        });
    }

    // 6. no units
    {
        let mut d = doc(&[CUT]);
        d.units = None;
        d.push(rect(CUT, 0.0, 0.0, 80.0, 80.0));
        v.push(Case {
            name: "no_units",
            data: ascii(&d),
            expect: Expect {
                description: "No $INSUNITS: default units (mm) used",
                units: "none",
                parts: Some(1),
                part_bbox_mm: Some((80.0, 80.0)),
                issues: &["IMP001"],
                ..Default::default()
            },
        });
    }

    // 7. arranged file with sheet border
    {
        let mut d = doc(&[CUT]);
        d.push(rect(CUT, 0.0, 0.0, 2500.0, 1250.0));
        for k in 0..6 {
            d.extend(bracket(50.0 + 150.0 * k as f64, 50.0, 0.0));
        }
        for k in 0..4 {
            d.extend(plate(150.0 + 250.0 * k as f64, 450.0, 90.0));
        }
        d.extend(washer(1500.0, 300.0));
        d.extend(washer(1650.0, 300.0));
        v.push(Case {
            name: "arranged_with_border",
            data: ascii(&d),
            expect: Expect {
                description: "Old arranged sheet: 1250 x 2500 border with 6 brackets, 4 plates (rotated 90°), 2 washers",
                units: "mm",
                parts: Some(12),
                unique_parts: Some(3),
                holes: Some(6 + 8 + 2),
                border: true,
                issues: &["IMP010"],
                notes: "Border matches the standard 1250 x 2500 sheet",
                ..Default::default()
            },
        });
    }

    // 8. small gap (auto-closed)
    {
        let mut d = doc(&[CUT]);
        d.push(line(CUT, (0.0, 0.0), (100.0, 0.0)));
        d.push(line(CUT, (100.0, 0.0), (100.0, 60.0)));
        d.push(line(CUT, (100.0, 60.0), (0.0, 60.0)));
        d.push(line(CUT, (0.0, 60.0), (0.0, 0.05)));
        v.push(Case {
            name: "gap_small",
            data: ascii(&d),
            expect: Expect {
                description: "Rectangle of 4 lines with a 0.05 mm gap (below gap_close_max 0.1 mm): closed automatically",
                units: "mm",
                parts: Some(1),
                part_bbox_mm: Some((100.0, 60.0)),
                issues: &["IMP003"],
                notes: "IMP003 with info severity (auto-fixed)",
                ..Default::default()
            },
        });
    }

    // 9. large gap (not closed)
    {
        let mut d = doc(&[CUT]);
        d.push(line(CUT, (0.0, 0.0), (100.0, 0.0)));
        d.push(line(CUT, (100.0, 0.0), (100.0, 60.0)));
        d.push(line(CUT, (100.0, 60.0), (0.0, 60.0)));
        d.push(line(CUT, (0.0, 60.0), (0.0, 2.0)));
        v.push(Case {
            name: "gap_large",
            data: ascii(&d),
            expect: Expect {
                description: "Rectangle of 4 lines with a 2 mm gap: reported, not closed",
                units: "mm",
                parts: Some(0),
                issues: &["IMP003", "IMP017"],
                notes: "IMP003 with warning severity and the gap location; no closed contour remains",
                ..Default::default()
            },
        });
    }

    // 10. duplicate and overlapping entities
    {
        let mut d = doc(&[CUT]);
        d.extend(rect_lines(CUT, 0.0, 0.0, 100.0, 60.0));
        d.push(line(CUT, (0.0, 0.0), (100.0, 0.0))); // exact duplicate
        d.push(line(CUT, (100.0, 60.0), (0.0, 60.0))); // reversed duplicate
        d.push(line(CUT, (20.0, 0.0), (60.0, 0.0))); // collinear overlap
        v.push(Case {
            name: "duplicates",
            data: ascii(&d),
            expect: Expect {
                description: "Rectangle with a duplicate line, a reversed duplicate, and an overlapping collinear segment",
                units: "mm",
                parts: Some(1),
                part_bbox_mm: Some((100.0, 60.0)),
                issues: &["IMP004"],
                ..Default::default()
            },
        });
    }

    // 11. zero-length entities
    {
        let mut d = doc(&[CUT]);
        d.extend(rect_lines(CUT, 0.0, 0.0, 70.0, 70.0));
        d.push(line(CUT, (70.0, 70.0), (70.0, 70.0)));
        d.push(line(CUT, (0.0, 0.0), (0.0, 0.0)));
        v.push(Case {
            name: "zero_length",
            data: ascii(&d),
            expect: Expect {
                description: "Square with two zero-length lines on its corners",
                units: "mm",
                parts: Some(1),
                issues: &["IMP005"],
                ..Default::default()
            },
        });
    }

    // 12. self-intersecting contour
    {
        let mut d = doc(&[CUT]);
        d.push(lwpoly(
            CUT,
            &[
                (0.0, 0.0, 0.0),
                (100.0, 100.0, 0.0),
                (100.0, 0.0, 0.0),
                (0.0, 100.0, 0.0),
            ],
            true,
        ));
        v.push(Case {
            name: "self_intersecting",
            data: ascii(&d),
            expect: Expect {
                description: "Bow-tie polyline (self-intersecting)",
                units: "mm",
                parts: Some(1),
                issues: &["IMP006"],
                notes: "Auto-fix: union outline (two triangles joined at a point → one part or two islands)",
                ..Default::default()
            },
        });
    }

    // 13. shared edges
    {
        let mut d = doc(&[CUT]);
        d.extend(rect_lines(CUT, 0.0, 0.0, 100.0, 50.0));
        d.push(line(CUT, (100.0, 0.0), (200.0, 0.0)));
        d.push(line(CUT, (200.0, 0.0), (200.0, 50.0)));
        d.push(line(CUT, (200.0, 50.0), (100.0, 50.0)));
        v.push(Case {
            name: "shared_edges",
            data: ascii(&d),
            expect: Expect {
                description: "Two rectangles touching through one common line (common-line cut drawing)",
                units: "mm",
                issues: &["IMP007"],
                notes: "v1: offer Block or reject; v2 (F12): split into 2 parts",
                ..Default::default()
            },
        });
    }

    // 14. unsupported entities and ignored layers
    {
        let mut d = doc(&[CUT, "DIM", "TITLE"]);
        d.push(rect(CUT, 0.0, 0.0, 120.0, 60.0));
        d.push(hatch(CUT));
        d.push(dimension("DIM", (0.0, -10.0), (120.0, -10.0)));
        d.push(point(CUT, (500.0, 500.0)));
        d.extend(rect_lines("TITLE", -50.0, -50.0, 300.0, 200.0));
        v.push(Case {
            name: "unsupported_entities",
            data: ascii(&d),
            expect: Expect {
                description: "Rectangle plus HATCH, DIMENSION, POINT; a title frame on layer TITLE (ignored by layer rules)",
                units: "mm",
                parts: Some(1),
                part_bbox_mm: Some((120.0, 60.0)),
                issues: &["IMP008"],
                ..Default::default()
            },
        });
    }

    // 15. block recursion
    {
        let mut d = doc(&[CUT]);
        d.blocks.push(Block {
            name: "A".into(),
            base: (0.0, 0.0),
            ents: vec![
                rect(CUT, 0.0, 0.0, 10.0, 10.0),
                insert("0", "B", (20.0, 0.0), (1.0, 1.0), 0.0, None),
            ],
        });
        d.blocks.push(Block {
            name: "B".into(),
            base: (0.0, 0.0),
            ents: vec![insert("0", "A", (20.0, 0.0), (1.0, 1.0), 0.0, None)],
        });
        d.push(insert(CUT, "A", (0.0, 0.0), (1.0, 1.0), 0.0, None));
        d.push(rect(CUT, 0.0, 100.0, 50.0, 50.0));
        v.push(Case {
            name: "block_recursion",
            data: ascii(&d),
            expect: Expect {
                description: "Block A inserts B, which inserts A again (cycle) plus one normal square",
                units: "mm",
                issues: &["IMP009"],
                notes: "The cycle is cut and reported; the importer must not hang or overflow the stack",
                ..Default::default()
            },
        });
    }

    // 16. OCS-mirrored arcs (extrusion 0,0,-1)
    {
        let mut d = doc(&[CUT]);
        // Part: 100 x 50 rectangle whose right side is a semicircle bulging outwards (centre (100,25), r 25).
        // In OCS with extrusion -Z, WCS x = -OCS x. The arc in WCS goes from -90° to 90° (CCW),
        // which in OCS is centre (-100,25), CCW from 90° to 270°.
        d.push(line(CUT, (0.0, 0.0), (100.0, 0.0)));
        d.push(with_extrusion(
            arc(CUT, (-100.0, 25.0), 25.0, 90.0, 270.0),
            (0.0, 0.0, -1.0),
        ));
        d.push(line(CUT, (100.0, 50.0), (0.0, 50.0)));
        d.push(line(CUT, (0.0, 50.0), (0.0, 0.0)));
        v.push(Case {
            name: "ocs_mirrored_arc",
            data: ascii(&d),
            expect: Expect {
                description: "Rectangle closed by an ARC with extrusion (0,0,-1): the arc must bulge to the right (+X)",
                units: "mm",
                parts: Some(1),
                part_bbox_mm: Some((125.0, 50.0)),
                ..Default::default()
            },
        });
    }

    // 17. nested, scaled, mirrored blocks with layer-0 entities
    {
        let mut d = doc(&[CUT, "PARTS"]);
        d.blocks.push(Block {
            name: "HOLE".into(),
            base: (0.0, 0.0),
            ents: vec![circle("0", (0.0, 0.0), 5.0)],
        });
        d.blocks.push(Block {
            name: "TAB".into(),
            base: (0.0, 0.0),
            ents: vec![
                lwpoly(
                    "0",
                    &[
                        (0.0, 0.0, 0.0),
                        (60.0, 0.0, 0.0),
                        (60.0, 20.0, 0.0),
                        (20.0, 40.0, 0.0),
                        (0.0, 40.0, 0.0),
                    ],
                    true,
                ),
                insert("0", "HOLE", (10.0, 10.0), (1.0, 1.0), 0.0, None),
            ],
        });
        d.push(insert("PARTS", "TAB", (0.0, 0.0), (1.0, 1.0), 0.0, None));
        d.push(insert("PARTS", "TAB", (200.0, 0.0), (-1.0, 1.0), 0.0, None)); // mirrored
        d.push(insert("PARTS", "TAB", (300.0, 0.0), (2.0, 2.0), 30.0, None)); // scaled + rotated
        v.push(Case {
            name: "blocks_nested_mirrored",
            data: ascii(&d),
            expect: Expect {
                description: "Block TAB (with nested block HOLE) inserted normal, mirrored (sx = -1), and scaled ×2 rotated 30°; block entities on layer 0 take the INSERT layer PARTS",
                units: "mm",
                parts: Some(3),
                unique_parts: Some(3),
                holes: Some(3),
                notes: "The mirrored copy is a separate part linked as a mirror pair; the scaled copy is a different part",
                ..Default::default()
            },
        });
    }

    // 18. MINSERT
    {
        let mut d = doc(&[CUT]);
        d.blocks.push(Block {
            name: "SQ".into(),
            base: (0.0, 0.0),
            ents: vec![
                rect("0", 0.0, 0.0, 40.0, 30.0),
                circle("0", (20.0, 15.0), 5.0),
            ],
        });
        d.push(insert(
            CUT,
            "SQ",
            (0.0, 0.0),
            (1.0, 1.0),
            0.0,
            Some((3, 2, 60.0, 50.0)),
        ));
        v.push(Case {
            name: "minsert",
            data: ascii(&d),
            expect: Expect {
                description: "MINSERT of a 40 x 30 part with a hole: 3 columns × 2 rows",
                units: "mm",
                parts: Some(6),
                unique_parts: Some(1),
                holes: Some(6),
                part_bbox_mm: Some((40.0, 30.0)),
                ..Default::default()
            },
        });
    }

    // 19. spline and ellipse
    {
        let mut d = doc(&[CUT]);
        d.push(line(CUT, (0.0, 0.0), (150.0, 0.0)));
        d.push(line(CUT, (150.0, 0.0), (150.0, 60.0)));
        d.push(spline(
            CUT,
            3,
            &[(150.0, 60.0), (110.0, 100.0), (40.0, 20.0), (0.0, 60.0)],
            false,
        ));
        d.push(line(CUT, (0.0, 60.0), (0.0, 0.0)));
        d.push(ellipse(
            CUT,
            (75.0, 25.0),
            (20.0, 0.0),
            0.5,
            0.0,
            std::f64::consts::TAU,
        ));
        v.push(Case {
            name: "spline_ellipse",
            data: ascii(&d),
            expect: Expect {
                description: "Part whose top edge is a cubic SPLINE, with a full ELLIPSE hole (40 x 20)",
                units: "mm",
                parts: Some(1),
                holes: Some(1),
                notes: "Spline and ellipse converted to arcs within import.curve_tolerance_mm",
                ..Default::default()
            },
        });
    }

    // 20. non-uniform block scale on an arc
    {
        let mut d = doc(&[CUT]);
        d.blocks.push(Block {
            name: "DISK".into(),
            base: (0.0, 0.0),
            ents: vec![circle("0", (0.0, 0.0), 20.0)],
        });
        d.push(insert(CUT, "DISK", (100.0, 100.0), (2.0, 1.0), 0.0, None));
        v.push(Case {
            name: "nonuniform_scale",
            data: ascii(&d),
            expect: Expect {
                description: "Circle R20 in a block inserted with scale (2, 1): becomes an 80 x 40 ellipse",
                units: "mm",
                parts: Some(1),
                part_bbox_mm: Some((80.0, 40.0)),
                issues: &["IMP014"],
                ..Default::default()
            },
        });
    }

    // 21. marking and text
    {
        let mut d = doc(&[CUT, "MARK"]);
        d.push(rect(CUT, 0.0, 0.0, 200.0, 100.0));
        d.push(text("MARK", (20.0, 40.0), 10.0, 0.0, "P-101"));
        d.push(mtext("MARK", (20.0, 70.0), 5.0, "{\\fArial;Bend}\\Pup 90"));
        d.push(line("MARK", (100.0, 5.0), (100.0, 95.0)));
        d.push(text("MARK", (500.0, 500.0), 10.0, 0.0, "outside"));
        v.push(Case {
            name: "marking_text",
            data: ascii(&d),
            expect: Expect {
                description: "Part with TEXT, MTEXT and a bend line on layer MARK; one TEXT lies outside any part",
                units: "mm",
                parts: Some(1),
                holes: Some(0),
                texts: Some(2),
                issues: &["IMP011"],
                ..Default::default()
            },
        });
    }

    // 22. exploded text (many tiny closed contours)
    {
        let mut d = doc(&[CUT]);
        d.push(rect(CUT, 0.0, 0.0, 300.0, 150.0));
        for k in 0..12 {
            let x = 30.0 + 18.0 * k as f64;
            d.push(lwpoly(
                CUT,
                &[
                    (x, 60.0, 0.0),
                    (x + 2.0, 60.0, 0.0),
                    (x + 2.0, 70.0, 0.0),
                    (x, 70.0, 0.0),
                ],
                true,
            ));
            d.push(lwpoly(
                CUT,
                &[
                    (x + 4.0, 60.0, 0.0),
                    (x + 8.0, 60.0, 0.0),
                    (x + 6.0, 66.0, 0.0),
                ],
                true,
            ));
        }
        v.push(Case {
            name: "exploded_text",
            data: ascii(&d),
            expect: Expect {
                description: "Plate with 24 tiny closed contours in a row (text exploded into geometry)",
                units: "mm",
                parts: Some(1),
                issues: &["IMP016"],
                notes: "Ask whether the tiny contours are holes or marking",
                ..Default::default()
            },
        });
    }

    // 23. perforated plate (ambiguous border)
    {
        let mut d = doc(&[CUT]);
        d.push(rect(CUT, 0.0, 0.0, 1000.0, 500.0));
        for r in 0..5 {
            for c in 0..10 {
                d.push(circle(
                    CUT,
                    (50.0 + 100.0 * c as f64, 50.0 + 100.0 * r as f64),
                    10.0,
                ));
            }
        }
        v.push(Case {
            name: "perforated_plate",
            data: ascii(&d),
            expect: Expect {
                description: "Rectangular plate 1000 x 500 with 50 equal circular holes: looks like a border but is a part",
                units: "mm",
                parts: Some(1),
                holes: Some(50),
                border: false,
                issues: &["IMP010"],
                notes: "Ambiguous border case: always Ask with a preview, whatever import.sheet_border says. Default answer keeps it as a part",
                ..Default::default()
            },
        });
    }

    // 24. part inside a hole
    {
        let mut d = doc(&[CUT]);
        d.extend(washer(100.0, 100.0));
        d.push(circle(CUT, (100.0, 100.0), 10.0));
        v.push(Case {
            name: "part_in_hole",
            data: ascii(&d),
            expect: Expect {
                description: "Washer Ø80/Ø30 with a Ø20 disk inside its hole (depth 2 = separate part)",
                units: "mm",
                parts: Some(2),
                unique_parts: Some(2),
                holes: Some(1),
                ..Default::default()
            },
        });
    }

    // 25. quantity in file name
    {
        let mut d = doc(&[CUT]);
        d.extend(bracket(0.0, 0.0, 0.0));
        v.push(Case {
            name: "bracket_x12",
            data: ascii(&d),
            expect: Expect {
                description: "Single bracket; the file name carries quantity 12",
                units: "mm",
                parts: Some(1),
                holes: Some(1),
                part_bbox_mm: Some((120.0, 80.0)),
                notes: "import.qty_from_filename → quantity 12",
                ..Default::default()
            },
        });
    }

    // 26. tiny debris and tiny hole
    {
        let mut d = doc(&[CUT]);
        d.push(rect(CUT, 0.0, 0.0, 100.0, 100.0));
        d.push(circle(CUT, (50.0, 50.0), 0.2));
        d.push(rect(CUT, 300.0, 300.0, 1.0, 1.0));
        v.push(Case {
            name: "tiny_debris",
            data: ascii(&d),
            expect: Expect {
                description: "Square with a Ø0.4 hole (too small to cut) and a separate 1 x 1 mm contour (debris)",
                units: "mm",
                parts: Some(2),
                issues: &["IMP012", "IMP019"],
                ..Default::default()
            },
        });
    }

    // 27. tilted extrusion
    {
        let mut d = doc(&[CUT]);
        d.push(rect(CUT, 0.0, 0.0, 60.0, 60.0));
        d.push(with_extrusion(
            circle(CUT, (300.0, 300.0), 20.0),
            (1.0, 0.0, 0.0),
        ));
        v.push(Case {
            name: "tilted_extrusion",
            data: ascii(&d),
            expect: Expect {
                description: "Square plus a circle with extrusion (1,0,0) (not planar with the drawing): skipped",
                units: "mm",
                parts: Some(1),
                issues: &["IMP013"],
                ..Default::default()
            },
        });
    }

    // 28. empty file
    {
        let d = doc(&[CUT]);
        v.push(Case {
            name: "empty",
            data: ascii(&d),
            expect: Expect {
                description: "Valid DXF without entities",
                units: "mm",
                parts: Some(0),
                issues: &["IMP017"],
                ..Default::default()
            },
        });
    }

    // 29. unreadable file
    v.push(Case {
        name: "garbage",
        data: Bytes::Text(
            "  0\nSECTION\n  2\nENTITIES\n  0\nLINE\n 10\nnot-a-number\n 20\n0\n".into(),
        ),
        expect: Expect {
            description: "Broken DXF: a coordinate that is not a number and no EOF",
            units: "none",
            parts: Some(0),
            issues: &["IMP018"],
            notes: "Report must include the line number (8)",
            ..Default::default()
        },
    });

    // 30. double-drawn identical parts
    {
        let mut d = doc(&[CUT]);
        d.extend(plate(0.0, 0.0, 0.0));
        d.extend(plate(0.0, 0.0, 0.0));
        d.extend(plate(200.0, 0.0, 0.0));
        v.push(Case {
            name: "double_drawn",
            data: ascii(&d),
            expect: Expect {
                description: "Three plates; two of them drawn twice at the same location",
                units: "mm",
                parts: Some(2),
                unique_parts: Some(1),
                holes: Some(4),
                issues: &["IMP020"],
                notes: "Auto mode removes the double-drawn copy",
                ..Default::default()
            },
        });
    }

    // 31. R12 POLYLINE with bulges
    {
        let mut d = Doc::new(Ver::R12);
        d.layers.push(Layer {
            name: CUT.into(),
            off: false,
            frozen: false,
        });
        let b = bulge(180.0);
        d.push(polyline_r12(
            CUT,
            &[
                (20.0, 0.0, 0.0),
                (100.0, 0.0, b),
                (100.0, 40.0, 0.0),
                (20.0, 40.0, b),
            ],
            true,
        ));
        d.push(circle(CUT, (60.0, 20.0), 8.0));
        v.push(Case {
            name: "r12_polyline",
            data: ascii(&d),
            expect: Expect {
                description: "R12 file: obround as POLYLINE/VERTEX with bulges, plus a hole",
                units: "mm",
                parts: Some(1),
                holes: Some(1),
                part_bbox_mm: Some((120.0, 40.0)),
                ..Default::default()
            },
        });
    }

    // 32. binary DXF
    {
        let mut d = doc(&[CUT]);
        d.extend(plate(0.0, 0.0, 0.0));
        v.push(Case {
            name: "binary_plate",
            data: Bytes::Raw(d.to_binary()),
            expect: Expect {
                description: "Binary DXF (R2000): plate 100 x 60 with two holes",
                units: "mm",
                parts: Some(1),
                holes: Some(2),
                part_bbox_mm: Some((100.0, 60.0)),
                ..Default::default()
            },
        });
    }

    // 33. Arabic text, code page 1256
    {
        let mut d = doc(&[CUT, "MARK"]);
        d.codepage = Some("ANSI_1256".into());
        d.push(rect(CUT, 0.0, 0.0, 200.0, 80.0));
        d.push(text("MARK", (20.0, 30.0), 10.0, 0.0, "قطعة"));
        v.push(Case {
            name: "arabic_cp1256",
            data: Bytes::Raw(d.to_ascii_bytes(cp1256)),
            expect: Expect {
                description: "Pre-2007 DXF with $DWGCODEPAGE = ANSI_1256 and Arabic TEXT encoded in Windows-1256",
                units: "mm",
                parts: Some(1),
                texts: Some(1),
                notes: "Text must decode to \"قطعة\"",
                ..Default::default()
            },
        });
    }

    // 34. text with unknown encoding (fallback code page)
    {
        let mut d = doc(&[CUT, "MARK"]);
        d.push(rect(CUT, 0.0, 0.0, 200.0, 80.0));
        d.push(text("MARK", (20.0, 30.0), 10.0, 0.0, "Größe"));
        v.push(Case {
            name: "text_fallback_codepage",
            data: Bytes::Raw(d.to_ascii_bytes(cp1252)),
            expect: Expect {
                description: "Text bytes in Windows-1252 but no $DWGCODEPAGE: decoded with the fallback code page",
                units: "mm",
                parts: Some(1),
                texts: Some(1),
                issues: &["IMP015"],
                notes: "Text must decode to \"Größe\"",
                ..Default::default()
            },
        });
    }

    // 35. suspicious size (probably inches drawn as mm)
    {
        let mut d = doc(&[CUT]);
        d.push(rect(CUT, 0.0, 0.0, 1.5, 1.0));
        d.push(rect(CUT, 5.0, 0.0, 1.2, 0.8));
        v.push(Case {
            name: "suspicious_units",
            data: ascii(&d),
            expect: Expect {
                description: "File says mm but all parts are below 2 mm: probably inches",
                units: "mm",
                parts: Some(2),
                issues: &["IMP002", "IMP012"],
                notes: "IMP002 suggests scale ×25.4",
                ..Default::default()
            },
        });
    }

    // 36. layer rules and hidden layers
    {
        let mut d = doc(&["OUTER", "ENGRAVE-TXT", "DEFPOINTS", "FRAME"]);
        d.layers.push(Layer {
            name: "HIDDEN".into(),
            off: true,
            frozen: false,
        });
        d.push(rect("OUTER", 0.0, 0.0, 150.0, 100.0));
        d.push(line("ENGRAVE-TXT", (10.0, 10.0), (60.0, 10.0)));
        d.push(rect("DEFPOINTS", 400.0, 0.0, 10.0, 10.0));
        d.extend(rect_lines("FRAME", -100.0, -100.0, 800.0, 400.0));
        d.push(rect("HIDDEN", 0.0, 200.0, 50.0, 50.0));
        v.push(Case {
            name: "layer_rules",
            data: ascii(&d),
            expect: Expect {
                description: "Layers: OUTER → cut, ENGRAVE-TXT → mark, DEFPOINTS and FRAME → ignore, HIDDEN (off) → ignored by default",
                units: "mm",
                parts: Some(1),
                part_bbox_mm: Some((150.0, 100.0)),
                ..Default::default()
            },
        });
    }

    v
}

/// Windows-1252 encoding for the few non-ASCII characters used here.
fn cp1252(c: char) -> u8 {
    match c {
        'ö' => 0xF6,
        'ß' => 0xDF,
        'ä' => 0xE4,
        'ü' => 0xFC,
        _ => b'?',
    }
}

/// Windows-1256 encoding for the Arabic letters used here.
fn cp1256(c: char) -> u8 {
    match c {
        'ق' => 0xDE,
        'ط' => 0xD8,
        'ع' => 0xDA,
        'ة' => 0xC9,
        _ => b'?',
    }
}
