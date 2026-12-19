//! Minimal, independent DXF emitter used only by the corpus generator.
//!
//! It is deliberately separate from `nest-dxf` so the corpus does not share bugs with the
//! importer under test. It writes ASCII (R12 / R2000) and binary (R2000) DXF.

use std::f64::consts::PI;
use std::fmt::Write as _;

/// One DXF group: code + value.
#[derive(Clone, Debug)]
pub enum Val {
    S(String),
    F(f64),
    I(i64),
}

pub type Group = (i32, Val);

pub fn s(code: i32, v: impl Into<String>) -> Group {
    (code, Val::S(v.into()))
}
pub fn f(code: i32, v: f64) -> Group {
    (code, Val::F(v))
}
pub fn i(code: i32, v: i64) -> Group {
    (code, Val::I(v))
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Ver {
    R12,
    R2000,
}

/// A layer table entry.
pub struct Layer {
    pub name: String,
    pub off: bool,
    pub frozen: bool,
}

/// A block definition.
pub struct Block {
    pub name: String,
    pub base: (f64, f64),
    pub ents: Vec<Ent>,
}

/// An entity: a type name plus its groups (without code 0, handle and layer).
#[derive(Clone, Debug)]
pub struct Ent {
    pub kind: &'static str,
    pub layer: String,
    pub groups: Vec<Group>,
    /// Extra entities that follow this one (VERTEX/SEQEND for R12 POLYLINE).
    pub tail: Vec<Ent>,
}

pub struct Doc {
    pub ver: Ver,
    pub units: Option<i64>,
    pub codepage: Option<String>,
    pub layers: Vec<Layer>,
    pub blocks: Vec<Block>,
    pub ents: Vec<Ent>,
}

impl Doc {
    pub fn new(ver: Ver) -> Self {
        Doc {
            ver,
            units: Some(4),
            codepage: None,
            layers: Vec::new(),
            blocks: Vec::new(),
            ents: Vec::new(),
        }
    }
    pub fn push(&mut self, e: Ent) -> &mut Self {
        self.ents.push(e);
        self
    }
    pub fn extend(&mut self, es: impl IntoIterator<Item = Ent>) -> &mut Self {
        self.ents.extend(es);
        self
    }

    fn groups(&self) -> Vec<Group> {
        let mut g: Vec<Group> = Vec::new();
        let mut handle: i64 = 0x100;
        let r2000 = self.ver == Ver::R2000;
        let mut next = |g: &mut Vec<Group>| {
            if r2000 {
                handle += 1;
                g.push(s(5, format!("{handle:X}")));
            }
        };
        // HEADER
        g.push(s(0, "SECTION"));
        g.push(s(2, "HEADER"));
        g.push(s(9, "$ACADVER"));
        g.push(s(1, if r2000 { "AC1015" } else { "AC1009" }));
        if let Some(cp) = &self.codepage {
            g.push(s(9, "$DWGCODEPAGE"));
            g.push(s(3, cp.clone()));
        }
        if let Some(u) = self.units {
            g.push(s(9, "$INSUNITS"));
            g.push(i(70, u));
        }
        g.push(s(0, "ENDSEC"));
        // TABLES (layers)
        g.push(s(0, "SECTION"));
        g.push(s(2, "TABLES"));
        g.push(s(0, "TABLE"));
        g.push(s(2, "LAYER"));
        next(&mut g);
        if r2000 {
            g.push(s(100, "AcDbSymbolTable"));
        }
        g.push(i(70, self.layers.len() as i64 + 1));
        let mut layers = vec![Layer {
            name: "0".into(),
            off: false,
            frozen: false,
        }];
        layers.extend(self.layers.iter().map(|l| Layer {
            name: l.name.clone(),
            off: l.off,
            frozen: l.frozen,
        }));
        for l in &layers {
            g.push(s(0, "LAYER"));
            next(&mut g);
            if r2000 {
                g.push(s(100, "AcDbSymbolTableRecord"));
                g.push(s(100, "AcDbLayerTableRecord"));
            }
            g.push(s(2, l.name.clone()));
            g.push(i(70, if l.frozen { 1 } else { 0 }));
            g.push(i(62, if l.off { -7 } else { 7 }));
            g.push(s(6, "CONTINUOUS"));
        }
        g.push(s(0, "ENDTAB"));
        g.push(s(0, "ENDSEC"));
        // BLOCKS
        g.push(s(0, "SECTION"));
        g.push(s(2, "BLOCKS"));
        for b in &self.blocks {
            g.push(s(0, "BLOCK"));
            next(&mut g);
            if r2000 {
                g.push(s(100, "AcDbEntity"));
            }
            g.push(s(8, "0"));
            if r2000 {
                g.push(s(100, "AcDbBlockBegin"));
            }
            g.push(s(2, b.name.clone()));
            g.push(i(70, 0));
            g.push(f(10, b.base.0));
            g.push(f(20, b.base.1));
            g.push(f(30, 0.0));
            g.push(s(3, b.name.clone()));
            for e in &b.ents {
                emit_ent(&mut g, e, r2000, &mut next);
            }
            g.push(s(0, "ENDBLK"));
            next(&mut g);
            if r2000 {
                g.push(s(100, "AcDbEntity"));
            }
            g.push(s(8, "0"));
            if r2000 {
                g.push(s(100, "AcDbBlockEnd"));
            }
        }
        g.push(s(0, "ENDSEC"));
        // ENTITIES
        g.push(s(0, "SECTION"));
        g.push(s(2, "ENTITIES"));
        for e in &self.ents {
            emit_ent(&mut g, e, r2000, &mut next);
        }
        g.push(s(0, "ENDSEC"));
        g.push(s(0, "EOF"));
        g
    }

    /// ASCII DXF text.
    pub fn to_ascii(&self) -> String {
        let mut out = String::new();
        for (code, v) in self.groups() {
            let _ = writeln!(out, "{code:>3}");
            match v {
                Val::S(t) => out.push_str(&t),
                Val::F(x) => {
                    let _ = write!(out, "{}", fmt_f(x));
                }
                Val::I(n) => {
                    let _ = write!(out, "{n:>6}");
                }
            }
            out.push('\n');
        }
        out
    }

    /// ASCII DXF where strings are encoded with a single-byte code page (non-UTF-8 output).
    pub fn to_ascii_bytes(&self, encode: impl Fn(char) -> u8) -> Vec<u8> {
        self.to_ascii()
            .chars()
            .map(|c| if c.is_ascii() { c as u8 } else { encode(c) })
            .collect()
    }

    /// Binary DXF (R13+ layout: 2-byte group codes).
    pub fn to_binary(&self) -> Vec<u8> {
        let mut out = b"AutoCAD Binary DXF\r\n\x1a\0".to_vec();
        for (code, v) in self.groups() {
            out.extend_from_slice(&(code as u16).to_le_bytes());
            match binary_kind(code) {
                BinKind::Str => {
                    let t = match v {
                        Val::S(t) => t,
                        Val::F(x) => fmt_f(x),
                        Val::I(n) => n.to_string(),
                    };
                    out.extend_from_slice(t.as_bytes());
                    out.push(0);
                }
                BinKind::F64 => out.extend_from_slice(&as_f(&v).to_le_bytes()),
                BinKind::I16 => out.extend_from_slice(&(as_i(&v) as i16).to_le_bytes()),
                BinKind::I32 => out.extend_from_slice(&(as_i(&v) as i32).to_le_bytes()),
                BinKind::I64 => out.extend_from_slice(&as_i(&v).to_le_bytes()),
                BinKind::Bool => out.push(u8::from(as_i(&v) != 0)),
            }
        }
        out
    }
}

fn as_f(v: &Val) -> f64 {
    match v {
        Val::F(x) => *x,
        Val::I(n) => *n as f64,
        Val::S(t) => t.trim().parse().unwrap_or(0.0),
    }
}
fn as_i(v: &Val) -> i64 {
    match v {
        Val::I(n) => *n,
        Val::F(x) => *x as i64,
        Val::S(t) => t.trim().parse().unwrap_or(0),
    }
}

enum BinKind {
    Str,
    F64,
    I16,
    I32,
    I64,
    Bool,
}

fn binary_kind(code: i32) -> BinKind {
    match code {
        0..=9
        | 100..=109
        | 300..=369
        | 390..=399
        | 410..=419
        | 430..=439
        | 470..=481
        | 999
        | 1000..=1009 => BinKind::Str,
        10..=59 | 110..=149 | 210..=239 | 460..=469 | 1010..=1059 => BinKind::F64,
        90..=99 | 420..=429 | 440..=459 | 1071 => BinKind::I32,
        160..=169 => BinKind::I64,
        290..=299 => BinKind::Bool,
        _ => BinKind::I16,
    }
}

fn fmt_f(x: f64) -> String {
    let t = format!("{x:.10}");
    let t = t.trim_end_matches('0');
    let t = t.strip_suffix('.').unwrap_or(t);
    if t == "-0" { "0".into() } else { t.into() }
}

fn subclass(kind: &str, minsert: bool) -> &'static str {
    match kind {
        "LINE" => "AcDbLine",
        "CIRCLE" | "ARC" => "AcDbCircle",
        "LWPOLYLINE" => "AcDbPolyline",
        "TEXT" => "AcDbText",
        "MTEXT" => "AcDbMText",
        "INSERT" if minsert => "AcDbMInsertBlock",
        "INSERT" => "AcDbBlockReference",
        "ELLIPSE" => "AcDbEllipse",
        "SPLINE" => "AcDbSpline",
        "HATCH" => "AcDbHatch",
        "DIMENSION" => "AcDbDimension",
        "POINT" => "AcDbPoint",
        _ => "AcDbEntity",
    }
}

fn emit_ent(g: &mut Vec<Group>, e: &Ent, r2000: bool, next: &mut impl FnMut(&mut Vec<Group>)) {
    g.push(s(0, e.kind));
    next(g);
    if r2000 {
        g.push(s(100, "AcDbEntity"));
    }
    g.push(s(8, e.layer.clone()));
    if r2000 {
        let minsert = e.groups.iter().any(|(c, _)| *c == 70) && e.kind == "INSERT";
        g.push(s(100, subclass(e.kind, minsert)));
    }
    for gr in &e.groups {
        if r2000 && e.kind == "ARC" && gr.0 == 50 {
            g.push(s(100, "AcDbArc"));
        }
        g.push(gr.clone());
    }
    for t in &e.tail {
        emit_ent(g, t, r2000, next);
    }
}

// ---------------------------------------------------------------- entity builders

fn ent(kind: &'static str, layer: &str, groups: Vec<Group>) -> Ent {
    Ent {
        kind,
        layer: layer.into(),
        groups,
        tail: Vec::new(),
    }
}

pub fn line(layer: &str, a: (f64, f64), b: (f64, f64)) -> Ent {
    ent(
        "LINE",
        layer,
        vec![
            f(10, a.0),
            f(20, a.1),
            f(30, 0.0),
            f(11, b.0),
            f(21, b.1),
            f(31, 0.0),
        ],
    )
}

/// ARC, angles in degrees, CCW from `a0` to `a1`.
pub fn arc(layer: &str, c: (f64, f64), r: f64, a0: f64, a1: f64) -> Ent {
    ent(
        "ARC",
        layer,
        vec![
            f(10, c.0),
            f(20, c.1),
            f(30, 0.0),
            f(40, r),
            f(50, a0),
            f(51, a1),
        ],
    )
}

pub fn circle(layer: &str, c: (f64, f64), r: f64) -> Ent {
    ent(
        "CIRCLE",
        layer,
        vec![f(10, c.0), f(20, c.1), f(30, 0.0), f(40, r)],
    )
}

/// Adds an extrusion direction (OCS) to an entity.
pub fn with_extrusion(mut e: Ent, n: (f64, f64, f64)) -> Ent {
    e.groups.push(f(210, n.0));
    e.groups.push(f(220, n.1));
    e.groups.push(f(230, n.2));
    e
}

/// LWPOLYLINE (R2000). Each vertex: (x, y, bulge).
pub fn lwpoly(layer: &str, pts: &[(f64, f64, f64)], closed: bool) -> Ent {
    let mut g = vec![i(90, pts.len() as i64), i(70, i64::from(closed))];
    for &(x, y, b) in pts {
        g.push(f(10, x));
        g.push(f(20, y));
        if b != 0.0 {
            g.push(f(42, b));
        }
    }
    ent("LWPOLYLINE", layer, g)
}

/// POLYLINE + VERTEX + SEQEND (R12 style). Each vertex: (x, y, bulge).
pub fn polyline_r12(layer: &str, pts: &[(f64, f64, f64)], closed: bool) -> Ent {
    let mut p = ent(
        "POLYLINE",
        layer,
        vec![
            i(66, 1),
            f(10, 0.0),
            f(20, 0.0),
            f(30, 0.0),
            i(70, i64::from(closed)),
        ],
    );
    for &(x, y, b) in pts {
        let mut v = vec![f(10, x), f(20, y), f(30, 0.0)];
        if b != 0.0 {
            v.push(f(42, b));
        }
        p.tail.push(ent("VERTEX", layer, v));
    }
    p.tail.push(ent("SEQEND", layer, vec![]));
    p
}

pub fn text(layer: &str, pos: (f64, f64), h: f64, rot: f64, t: &str) -> Ent {
    ent(
        "TEXT",
        layer,
        vec![
            f(10, pos.0),
            f(20, pos.1),
            f(30, 0.0),
            f(40, h),
            s(1, t),
            f(50, rot),
        ],
    )
}

pub fn mtext(layer: &str, pos: (f64, f64), h: f64, t: &str) -> Ent {
    ent(
        "MTEXT",
        layer,
        vec![f(10, pos.0), f(20, pos.1), f(30, 0.0), f(40, h), s(1, t)],
    )
}

/// INSERT with scale, rotation (degrees), and optional MINSERT grid (cols, rows, col spacing, row spacing).
pub fn insert(
    layer: &str,
    block: &str,
    at: (f64, f64),
    scale: (f64, f64),
    rot: f64,
    grid: Option<(i64, i64, f64, f64)>,
) -> Ent {
    let mut g = vec![
        s(2, block),
        f(10, at.0),
        f(20, at.1),
        f(30, 0.0),
        f(41, scale.0),
        f(42, scale.1),
        f(43, 1.0),
        f(50, rot),
    ];
    if let Some((c, r, dc, dr)) = grid {
        g.extend([i(70, c), i(71, r), f(44, dc), f(45, dr)]);
    }
    ent("INSERT", layer, g)
}

/// ELLIPSE: centre, major axis vector (relative), ratio, start/end parameter (radians).
pub fn ellipse(layer: &str, c: (f64, f64), major: (f64, f64), ratio: f64, p0: f64, p1: f64) -> Ent {
    ent(
        "ELLIPSE",
        layer,
        vec![
            f(10, c.0),
            f(20, c.1),
            f(30, 0.0),
            f(11, major.0),
            f(21, major.1),
            f(31, 0.0),
            f(40, ratio),
            f(41, p0),
            f(42, p1),
        ],
    )
}

/// Clamped B-spline from control points (uniform clamped knots).
pub fn spline(layer: &str, degree: i64, ctrl: &[(f64, f64)], closed: bool) -> Ent {
    let n = ctrl.len();
    let d = degree as usize;
    let mut knots = vec![0.0; d + 1];
    let inner = n.saturating_sub(d + 1);
    for k in 1..=inner {
        knots.push(k as f64 / (inner + 1) as f64);
    }
    knots.extend(std::iter::repeat_n(1.0, d + 1));
    let flags = 8 + if closed { 1 } else { 0 }; // planar (+ closed)
    let mut g = vec![
        f(210, 0.0),
        f(220, 0.0),
        f(230, 1.0),
        i(70, flags),
        i(71, degree),
        i(72, knots.len() as i64),
        i(73, n as i64),
        i(74, 0),
    ];
    for k in knots {
        g.push(f(40, k));
    }
    for &(x, y) in ctrl {
        g.extend([f(10, x), f(20, y), f(30, 0.0)]);
    }
    ent("SPLINE", layer, g)
}

/// A minimal HATCH (unsupported entity in our importer).
pub fn hatch(layer: &str) -> Ent {
    let mut g = vec![
        f(10, 0.0),
        f(20, 0.0),
        f(30, 0.0),
        f(210, 0.0),
        f(220, 0.0),
        f(230, 1.0),
        s(2, "SOLID"),
        i(70, 1),
        i(71, 0),
        i(91, 1),
    ];
    g.extend([i(92, 2), i(72, 0), i(73, 1), i(93, 4)]);
    for (x, y) in [(0.0, 0.0), (10.0, 0.0), (10.0, 10.0), (0.0, 10.0)] {
        g.extend([f(10, x), f(20, y)]);
    }
    g.extend([i(97, 0), i(75, 0), i(76, 1), i(98, 0)]);
    ent("HATCH", layer, g)
}

/// A minimal DIMENSION (unsupported entity in our importer).
pub fn dimension(layer: &str, a: (f64, f64), b: (f64, f64)) -> Ent {
    ent(
        "DIMENSION",
        layer,
        vec![
            s(2, "*D1"),
            f(10, a.0),
            f(20, a.1),
            f(30, 0.0),
            i(70, 1),
            f(13, a.0),
            f(23, a.1),
            f(14, b.0),
            f(24, b.1),
        ],
    )
}

pub fn point(layer: &str, p: (f64, f64)) -> Ent {
    ent("POINT", layer, vec![f(10, p.0), f(20, p.1), f(30, 0.0)])
}

// ---------------------------------------------------------------- shape helpers

/// Axis-aligned rectangle as a closed LWPOLYLINE (CCW).
pub fn rect(layer: &str, x: f64, y: f64, w: f64, h: f64) -> Ent {
    lwpoly(
        layer,
        &[
            (x, y, 0.0),
            (x + w, y, 0.0),
            (x + w, y + h, 0.0),
            (x, y + h, 0.0),
        ],
        true,
    )
}

/// Rectangle as 4 LINE entities.
pub fn rect_lines(layer: &str, x: f64, y: f64, w: f64, h: f64) -> Vec<Ent> {
    let p = [(x, y), (x + w, y), (x + w, y + h), (x, y + h)];
    (0..4).map(|k| line(layer, p[k], p[(k + 1) % 4])).collect()
}

/// Polygon points rotated by `deg` about `c` and translated by `t`.
pub fn place(
    pts: &[(f64, f64, f64)],
    c: (f64, f64),
    deg: f64,
    t: (f64, f64),
) -> Vec<(f64, f64, f64)> {
    let (sn, cs) = (deg * PI / 180.0).sin_cos();
    pts.iter()
        .map(|&(x, y, b)| {
            let (dx, dy) = (x - c.0, y - c.1);
            (
                c.0 + dx * cs - dy * sn + t.0,
                c.1 + dx * sn + dy * cs + t.1,
                b,
            )
        })
        .collect()
}

pub fn rot_pt(p: (f64, f64), c: (f64, f64), deg: f64, t: (f64, f64)) -> (f64, f64) {
    let v = place(&[(p.0, p.1, 0.0)], c, deg, t);
    (v[0].0, v[0].1)
}

/// Bulge for a CCW arc of `sweep_deg` degrees.
pub fn bulge(sweep_deg: f64) -> f64 {
    (sweep_deg * PI / 180.0 / 4.0).tan()
}
