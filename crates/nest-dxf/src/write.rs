//! DXF writer (PLAN §10.2): R12 and R2000, closed polylines or lines/arcs, text, layers, origin corner,
//! output rotation, parts as blocks, combined files, file names and manifest.
//!
//! The writer takes placed parts (original geometry + rigid transform) and returns bytes; it does no file
//! I/O. R2000 files carry the full structure AutoCAD expects (tables, block records, layouts, root
//! dictionaries) with consistent handles; R12 files carry no handles.

use nest_geom::orig::BBox;
use nest_geom::{Affine2, Contour, Edge, P2, PartGeometry, TextMark};
use std::fmt::Write as _;
use std::path::{Path, PathBuf};

/// DXF version written.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum DxfVersion {
    /// AC1009.
    R12,
    /// AC1015 (default, Q1).
    #[default]
    R2000,
}

/// How contours are written (`export.contours`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum ContourMode {
    /// One closed polyline with bulges per contour (default, Q1).
    #[default]
    ClosedPolylines,
    /// LINE / ARC entities, full circles as CIRCLE.
    LinesArcs,
}

/// Sheet corner that becomes (0, 0) (`export.origin`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Corner {
    /// Bottom-left (default).
    #[default]
    BottomLeft,
    /// Bottom-right.
    BottomRight,
    /// Top-left.
    TopLeft,
    /// Top-right.
    TopRight,
}

/// Writer options (`export.*`, PLAN §4).
#[derive(Clone, Debug, PartialEq)]
pub struct WriteOptions {
    /// `export.dxf_version`.
    pub version: DxfVersion,
    /// `export.contours`.
    pub contours: ContourMode,
    /// `export.parts_as_blocks`.
    pub parts_as_blocks: bool,
    /// `export.text = keep`.
    pub text: bool,
    /// `export.sheet_border = layer`.
    pub sheet_border: bool,
    /// `export.origin`.
    pub origin: Corner,
    /// `export.rotate_output` in degrees (0, 90, 180, 270; other values are rounded to a quarter turn).
    pub rotate_output: i32,
    /// `export.layer_cut`.
    pub layer_cut: String,
    /// `export.layer_mark`.
    pub layer_mark: String,
    /// `export.layer_sheet`.
    pub layer_sheet: String,
}

impl Default for WriteOptions {
    fn default() -> Self {
        WriteOptions {
            version: DxfVersion::R2000,
            contours: ContourMode::ClosedPolylines,
            parts_as_blocks: false,
            text: true,
            sheet_border: false,
            origin: Corner::BottomLeft,
            rotate_output: 0,
            layer_cut: "CUT".into(),
            layer_mark: "MARK".into(),
            layer_sheet: "SHEET".into(),
        }
    }
}

/// A part to write.
#[derive(Clone, Debug, PartialEq)]
pub struct PartOut {
    /// Part code (manifest).
    pub code: String,
    /// Part name (block name, manifest).
    pub name: String,
    /// Original geometry in part coordinates.
    pub geometry: PartGeometry,
}

/// One placement on a sheet.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Placement {
    /// Index into the parts list.
    pub part: usize,
    /// Part coordinates → sheet coordinates (rigid, possibly mirrored).
    pub transform: Affine2,
    /// Placement index of the host when this part sits inside a hole of another part (part-in-part).
    pub host: Option<usize>,
}

/// One sheet layout (sheet coordinates: origin at the bottom-left corner, mm).
#[derive(Clone, Debug, PartialEq)]
pub struct SheetOut {
    /// Width (x), mm.
    pub width: f64,
    /// Height (y), mm.
    pub height: f64,
    /// Placements.
    pub placements: Vec<Placement>,
}

/// Something the user should know about a written file.
#[derive(Clone, Debug, PartialEq)]
pub enum WriteWarning {
    /// Texts on mirrored parts were written readable (not mirrored).
    MirroredText {
        /// Number of texts.
        count: usize,
    },
    /// Texts inside mirrored block inserts are mirrored by the CAD program (parts as blocks).
    MirroredBlockText {
        /// Number of mirrored inserts with text.
        count: usize,
    },
    /// A placement refers to a missing part or has a non-rigid transform; it was skipped.
    SkippedPlacement {
        /// Sheet index.
        sheet: usize,
        /// Placement index.
        placement: usize,
    },
}

/// A written file.
#[derive(Clone, Debug, PartialEq)]
pub struct Written {
    /// File content.
    pub bytes: Vec<u8>,
    /// Warnings.
    pub warnings: Vec<WriteWarning>,
}

/// Gap between sheets in a combined file (`export.layout = combined`), mm.
pub const COMBINED_GAP_MM: f64 = 100.0;

// ------------------------------------------------------------------------------------------- formatting

fn num(x: f64, scale: f64) -> String {
    if !x.is_finite() {
        return "0.0".into();
    }
    let r = (x * scale).round() / scale;
    if r == 0.0 {
        return "0.0".into();
    }
    let s = format!("{r}");
    if s.contains('.') || s.contains('e') {
        s
    } else {
        s + ".0"
    }
}

/// Coordinates: 1e-9 mm.
fn c(x: f64) -> String {
    num(x, 1e9)
}

/// Angles (degrees) and bulges: 1e-12.
fn a(x: f64) -> String {
    num(x, 1e12)
}

/// Text for a DXF string value: ASCII as is, other characters as `\U+XXXX`, no line breaks.
fn dxf_text(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for ch in s.chars() {
        match ch {
            '\r' | '\n' => out.push(' '),
            c if c.is_ascii() && !c.is_ascii_control() => out.push(c),
            c if (c as u32) <= 0xFFFF => {
                let _ = write!(out, "\\U+{:04X}", c as u32);
            }
            _ => out.push('?'),
        }
    }
    out
}

/// Block name from a part name: letters, digits, `_`, `-`; prefixed by the part index so names are unique.
fn block_name(index: usize, name: &str, version: DxfVersion) -> String {
    let clean: String = name
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '_' || c == '-' {
                c
            } else {
                '_'
            }
        })
        .collect();
    let mut s = format!("P{}_{clean}", index + 1);
    if version == DxfVersion::R12 {
        s = s.to_ascii_uppercase();
        s.truncate(31);
    } else {
        s.truncate(255);
    }
    s
}

// ------------------------------------------------------------------------------------------- the file

/// Fixed handles of the R2000 skeleton.
mod h {
    pub const LAYER_TABLE: u64 = 0x1;
    pub const LTYPE_TABLE: u64 = 0x2;
    pub const APPID_TABLE: u64 = 0x3;
    pub const DIMSTYLE_TABLE: u64 = 0x4;
    pub const STYLE_TABLE: u64 = 0x5;
    pub const UCS_TABLE: u64 = 0x6;
    pub const VIEW_TABLE: u64 = 0x7;
    pub const VPORT_TABLE: u64 = 0x8;
    pub const BLOCK_RECORD_TABLE: u64 = 0x9;
    pub const ROOT_DICT: u64 = 0xA;
    pub const GROUP_DICT: u64 = 0xC;
    pub const LAYOUT_DICT: u64 = 0xD;
    pub const MLINESTYLE_DICT: u64 = 0x10;
    pub const PLOTSETTINGS_DICT: u64 = 0x11;
    pub const PLOTSTYLE_DICT: u64 = 0x12;
    pub const PLACEHOLDER: u64 = 0x13;
    pub const MODEL_BR: u64 = 0x17;
    pub const MODEL_BLOCK: u64 = 0x18;
    pub const MODEL_ENDBLK: u64 = 0x19;
    pub const MODEL_LAYOUT: u64 = 0x1A;
    pub const PAPER_BR: u64 = 0x1B;
    pub const PAPER_BLOCK: u64 = 0x1C;
    pub const PAPER_ENDBLK: u64 = 0x1D;
    pub const PAPER_LAYOUT: u64 = 0x1E;
    pub const MLINESTYLE: u64 = 0x22;
    pub const VPORT: u64 = 0x23;
    pub const LTYPE_BYBLOCK: u64 = 0x24;
    pub const LTYPE_BYLAYER: u64 = 0x25;
    pub const LTYPE_CONT: u64 = 0x26;
    pub const LAYER_0: u64 = 0x27;
    pub const STYLE: u64 = 0x29;
    pub const APPID_ACAD: u64 = 0x2A;
    pub const DIMSTYLE: u64 = 0x2B;
    pub const LAYER_CUT: u64 = 0x2C;
    pub const LAYER_MARK: u64 = 0x2D;
    pub const LAYER_SHEET: u64 = 0x2E;
    /// First handle for blocks and entities.
    pub const FIRST_FREE: u64 = 0x100;
}

struct Dxf {
    s: String,
    r2000: bool,
    next: u64,
}

impl Dxf {
    fn new(version: DxfVersion) -> Dxf {
        Dxf {
            s: String::with_capacity(1 << 16),
            r2000: version == DxfVersion::R2000,
            next: h::FIRST_FREE,
        }
    }
    fn p(&mut self, code: i32, v: impl std::fmt::Display) {
        let _ = write!(self.s, "{code:>3}\r\n{v}\r\n");
    }
    fn handle(&mut self) -> u64 {
        let x = self.next;
        self.next += 1;
        x
    }
    fn hx(&mut self, code: i32, handle: u64) {
        self.p(code, format!("{handle:X}"));
    }
    fn xy(&mut self, code: i32, p: P2) {
        self.p(code, c(p.x));
        self.p(code + 10, c(p.y));
        self.p(code + 20, "0.0");
    }
    /// Common entity head. `owner` = block record handle (R2000).
    fn head(&mut self, kind: &str, layer: &str, owner: u64) {
        self.p(0, kind);
        if self.r2000 {
            let hd = self.handle();
            self.hx(5, hd);
            self.hx(330, owner);
            self.p(100, "AcDbEntity");
        }
        self.p(8, layer);
    }
    fn sub(&mut self, marker: &str) {
        if self.r2000 {
            self.p(100, marker);
        }
    }
}

/// Writes one contour (closed) or path.
fn write_path(
    d: &mut Dxf,
    edges: &[Edge],
    closed: bool,
    layer: &str,
    owner: u64,
    mode: ContourMode,
) {
    if edges.is_empty() {
        return;
    }
    // Split full-turn arcs (a bulge can't express 360°).
    let mut es: Vec<Edge> = Vec::with_capacity(edges.len());
    for e in edges {
        match *e {
            Edge::Arc {
                c: cc,
                r,
                start,
                sweep,
            } if sweep.abs() > std::f64::consts::PI * 1.5 => {
                let half = sweep / 2.0;
                es.push(Edge::Arc {
                    c: cc,
                    r,
                    start,
                    sweep: half,
                });
                es.push(Edge::Arc {
                    c: cc,
                    r,
                    start: start + half,
                    sweep: half,
                });
            }
            _ => es.push(*e),
        }
    }
    match mode {
        ContourMode::ClosedPolylines => {
            if d.r2000 {
                d.head("LWPOLYLINE", layer, owner);
                d.sub("AcDbPolyline");
                let n = es.len() + usize::from(!closed);
                d.p(90, n);
                d.p(70, if closed { 1 } else { 0 });
                for e in &es {
                    let s = e.start();
                    d.p(10, c(s.x));
                    d.p(20, c(s.y));
                    let b = e.bulge();
                    if b != 0.0 {
                        d.p(42, a(b));
                    }
                }
                if !closed && let Some(last) = es.last() {
                    let p = last.end();
                    d.p(10, c(p.x));
                    d.p(20, c(p.y));
                }
            } else {
                d.head("POLYLINE", layer, owner);
                d.p(66, 1);
                d.xy(10, P2::new(0.0, 0.0));
                d.p(70, if closed { 1 } else { 0 });
                let vertex = |d: &mut Dxf, p: P2, b: f64| {
                    d.p(0, "VERTEX");
                    d.p(8, layer);
                    d.xy(10, p);
                    if b != 0.0 {
                        d.p(42, a(b));
                    }
                };
                for e in &es {
                    vertex(d, e.start(), e.bulge());
                }
                if !closed && let Some(last) = es.last() {
                    vertex(d, last.end(), 0.0);
                }
                d.p(0, "SEQEND");
                d.p(8, layer);
            }
        }
        ContourMode::LinesArcs => {
            if closed && let Some((cc, r)) = full_circle(&es) {
                d.head("CIRCLE", layer, owner);
                d.sub("AcDbCircle");
                d.xy(10, cc);
                d.p(40, c(r));
                return;
            }
            for e in &es {
                match *e {
                    Edge::Line { a: p0, b: p1 } => {
                        d.head("LINE", layer, owner);
                        d.sub("AcDbLine");
                        d.xy(10, p0);
                        d.xy(11, p1);
                    }
                    Edge::Arc {
                        c: cc,
                        r,
                        start,
                        sweep,
                    } => {
                        // DXF arcs run CCW from start to end angle.
                        let (s0, s1) = if sweep >= 0.0 {
                            (start, start + sweep)
                        } else {
                            (start + sweep, start)
                        };
                        d.head("ARC", layer, owner);
                        d.sub("AcDbCircle");
                        d.xy(10, cc);
                        d.p(40, c(r));
                        d.sub("AcDbArc");
                        d.p(50, a(s0.to_degrees().rem_euclid(360.0)));
                        d.p(51, a(s1.to_degrees().rem_euclid(360.0)));
                    }
                }
            }
        }
    }
}

fn full_circle(es: &[Edge]) -> Option<(P2, f64)> {
    let mut total = 0.0;
    let mut first: Option<(P2, f64)> = None;
    for e in es {
        let Edge::Arc {
            c: cc, r, sweep, ..
        } = *e
        else {
            return None;
        };
        if let Some((c0, r0)) = first {
            if cc.dist(c0) > 1e-9 || (r - r0).abs() > 1e-9 {
                return None;
            }
        } else {
            first = Some((cc, r));
        }
        total += sweep;
    }
    ((total.abs() - std::f64::consts::TAU).abs() < 1e-9)
        .then_some(first)
        .flatten()
}

/// Line spacing of multi-line text (AutoCAD's default MTEXT spacing), in text heights.
pub const LINE_SPACING: f64 = 5.0 / 3.0;

/// TEXT entities; a multi-line text becomes one TEXT per line, each [`LINE_SPACING`] below the previous
/// one (TEXT is understood by every laser program, MTEXT is not).
fn write_text(d: &mut Dxf, t: &TextMark, layer: &str, owner: u64) {
    let rot = t.rot_deg.rem_euclid(360.0);
    let down = P2::polar(
        P2::new(0.0, 0.0),
        t.height * LINE_SPACING,
        (rot - 90.0).to_radians(),
    );
    for (k, line) in t.text.split('\n').enumerate() {
        let line = line.trim_end_matches('\r');
        if line.trim().is_empty() {
            continue;
        }
        d.head("TEXT", layer, owner);
        d.sub("AcDbText");
        d.xy(10, t.pos + down.scale(k as f64));
        d.p(40, c(t.height));
        d.p(1, dxf_text(line));
        if rot.abs() > 1e-12 {
            d.p(50, a(rot));
        }
        d.p(7, if d.r2000 { "Standard" } else { "STANDARD" });
        d.sub("AcDbText");
    }
}

/// Writes a part's geometry (already in output coordinates): per island holes first, then the outline;
/// then marks and texts.
fn write_geometry(d: &mut Dxf, g: &PartGeometry, opts: &WriteOptions, owner: u64) {
    for isl in &g.islands {
        for hole in &isl.holes {
            write_path(d, &hole.edges, true, &opts.layer_cut, owner, opts.contours);
        }
        write_path(
            d,
            &isl.outer.edges,
            true,
            &opts.layer_cut,
            owner,
            opts.contours,
        );
    }
    for m in &g.marks {
        write_path(
            d,
            &m.edges,
            m.closed,
            &opts.layer_mark,
            owner,
            opts.contours,
        );
    }
    if opts.text {
        for t in &g.texts {
            write_text(d, t, &opts.layer_mark, owner);
        }
    }
}

fn header(d: &mut Dxf, version: DxfVersion, ext: BBox, handseed: u64) {
    d.p(0, "SECTION");
    d.p(2, "HEADER");
    d.p(9, "$ACADVER");
    d.p(
        1,
        match version {
            DxfVersion::R12 => "AC1009",
            DxfVersion::R2000 => "AC1015",
        },
    );
    if d.r2000 {
        d.p(9, "$ACADMAINTVER");
        d.p(70, 6);
        d.p(9, "$DWGCODEPAGE");
        d.p(3, "ANSI_1252");
    }
    d.p(9, "$INSBASE");
    d.xy(10, P2::new(0.0, 0.0));
    d.p(9, "$EXTMIN");
    d.xy(10, ext.min);
    d.p(9, "$EXTMAX");
    d.xy(10, ext.max);
    d.p(9, "$LIMMIN");
    d.p(10, c(ext.min.x));
    d.p(20, c(ext.min.y));
    d.p(9, "$LIMMAX");
    d.p(10, c(ext.max.x));
    d.p(20, c(ext.max.y));
    d.p(9, "$MIRRTEXT");
    d.p(70, 0);
    d.p(9, "$INSUNITS");
    d.p(70, 4);
    d.p(9, "$MEASUREMENT");
    d.p(70, 1);
    if d.r2000 {
        d.p(9, "$HANDSEED");
        d.p(5, format!("{handseed:X}"));
    }
    d.p(0, "ENDSEC");
}

fn table_head(d: &mut Dxf, name: &str, handle: u64, count: usize) {
    d.p(0, "TABLE");
    d.p(2, name);
    if d.r2000 {
        d.hx(5, handle);
        d.hx(330, 0);
        d.p(100, "AcDbSymbolTable");
    }
    d.p(70, count);
}

fn record(d: &mut Dxf, kind: &str, handle: u64, table: u64, marker: &str) {
    d.p(0, kind);
    if d.r2000 {
        d.hx(if kind == "DIMSTYLE" { 105 } else { 5 }, handle);
        d.hx(330, table);
        d.p(100, "AcDbSymbolTableRecord");
        d.p(100, marker);
    }
}

struct LayerDef<'a> {
    name: &'a str,
    handle: u64,
    color: i32,
    plot: bool,
}

fn tables(d: &mut Dxf, opts: &WriteOptions, ext: BBox, blocks: &[(String, u64, u64, u64)]) {
    d.p(0, "SECTION");
    d.p(2, "TABLES");
    let r2000 = d.r2000;
    if r2000 {
        // VPORT
        table_head(d, "VPORT", h::VPORT_TABLE, 1);
        record(
            d,
            "VPORT",
            h::VPORT,
            h::VPORT_TABLE,
            "AcDbViewportTableRecord",
        );
        d.p(2, "*Active");
        d.p(70, 0);
        d.p(10, "0.0");
        d.p(20, "0.0");
        d.p(11, "1.0");
        d.p(21, "1.0");
        d.p(12, c((ext.min.x + ext.max.x) / 2.0));
        d.p(22, c((ext.min.y + ext.max.y) / 2.0));
        for (k, v) in [
            (13, "0.0"),
            (23, "0.0"),
            (14, "0.5"),
            (24, "0.5"),
            (15, "0.5"),
            (25, "0.5"),
            (16, "0.0"),
            (26, "0.0"),
            (36, "1.0"),
            (17, "0.0"),
            (27, "0.0"),
            (37, "0.0"),
        ] {
            d.p(k, v);
        }
        let hgt = (ext.height().max(ext.width() / 1.5) * 1.1).max(10.0);
        d.p(40, c(hgt));
        d.p(41, "1.5");
        d.p(42, "50.0");
        for (k, v) in [(43, "0.0"), (44, "0.0"), (50, "0.0"), (51, "0.0")] {
            d.p(k, v);
        }
        for (k, v) in [
            (71, 0),
            (72, 1000),
            (73, 1),
            (74, 3),
            (75, 0),
            (76, 0),
            (77, 0),
            (78, 0),
        ] {
            d.p(k, v);
        }
        d.p(0, "ENDTAB");
    }
    // LTYPE
    let lt: &[(&str, u64)] = if r2000 {
        &[
            ("ByBlock", h::LTYPE_BYBLOCK),
            ("ByLayer", h::LTYPE_BYLAYER),
            ("Continuous", h::LTYPE_CONT),
        ]
    } else {
        &[("CONTINUOUS", 0)]
    };
    table_head(d, "LTYPE", h::LTYPE_TABLE, lt.len());
    for &(name, hd) in lt {
        record(d, "LTYPE", hd, h::LTYPE_TABLE, "AcDbLinetypeTableRecord");
        d.p(2, name);
        d.p(70, 0);
        d.p(
            3,
            if name.eq_ignore_ascii_case("continuous") {
                "Solid line"
            } else {
                ""
            },
        );
        d.p(72, 65);
        d.p(73, 0);
        d.p(40, "0.0");
    }
    d.p(0, "ENDTAB");
    // LAYER
    let mut layers = vec![
        LayerDef {
            name: "0",
            handle: h::LAYER_0,
            color: 7,
            plot: true,
        },
        LayerDef {
            name: &opts.layer_cut,
            handle: h::LAYER_CUT,
            color: 7,
            plot: true,
        },
        LayerDef {
            name: &opts.layer_mark,
            handle: h::LAYER_MARK,
            color: 3,
            plot: true,
        },
    ];
    if opts.sheet_border {
        layers.push(LayerDef {
            name: &opts.layer_sheet,
            handle: h::LAYER_SHEET,
            color: 8,
            plot: false,
        });
    }
    table_head(d, "LAYER", h::LAYER_TABLE, layers.len());
    for l in &layers {
        record(d, "LAYER", l.handle, h::LAYER_TABLE, "AcDbLayerTableRecord");
        d.p(2, l.name);
        d.p(70, 0);
        d.p(62, l.color);
        d.p(6, if r2000 { "Continuous" } else { "CONTINUOUS" });
        if r2000 {
            if !l.plot {
                d.p(290, 0);
            }
            d.p(370, -3);
            d.hx(390, h::PLACEHOLDER);
        }
    }
    d.p(0, "ENDTAB");
    // STYLE
    table_head(d, "STYLE", h::STYLE_TABLE, 1);
    record(
        d,
        "STYLE",
        h::STYLE,
        h::STYLE_TABLE,
        "AcDbTextStyleTableRecord",
    );
    d.p(2, if r2000 { "Standard" } else { "STANDARD" });
    d.p(70, 0);
    d.p(40, "0.0");
    d.p(41, "1.0");
    d.p(50, "0.0");
    d.p(71, 0);
    d.p(42, "2.5");
    d.p(3, "txt");
    d.p(4, "");
    d.p(0, "ENDTAB");
    if r2000 {
        table_head(d, "VIEW", h::VIEW_TABLE, 0);
        d.p(0, "ENDTAB");
        table_head(d, "UCS", h::UCS_TABLE, 0);
        d.p(0, "ENDTAB");
        table_head(d, "APPID", h::APPID_TABLE, 1);
        record(
            d,
            "APPID",
            h::APPID_ACAD,
            h::APPID_TABLE,
            "AcDbRegAppTableRecord",
        );
        d.p(2, "ACAD");
        d.p(70, 0);
        d.p(0, "ENDTAB");
        table_head(d, "DIMSTYLE", h::DIMSTYLE_TABLE, 1);
        d.p(100, "AcDbDimStyleTable");
        record(
            d,
            "DIMSTYLE",
            h::DIMSTYLE,
            h::DIMSTYLE_TABLE,
            "AcDbDimStyleTableRecord",
        );
        d.p(2, "Standard");
        d.p(70, 0);
        for (k, v) in [
            (40, "1.0"),
            (41, "2.5"),
            (42, "0.625"),
            (43, "3.75"),
            (44, "1.25"),
            (140, "2.5"),
            (141, "2.5"),
            (143, "0.03937007874"),
            (147, "0.625"),
        ] {
            d.p(k, v);
        }
        for (k, v) in [(77, 1), (78, 8), (271, 2), (272, 2), (278, 44)] {
            d.p(k, v);
        }
        d.p(0, "ENDTAB");
        table_head(d, "BLOCK_RECORD", h::BLOCK_RECORD_TABLE, 2 + blocks.len());
        for (name, br, layout) in [
            ("*Model_Space", h::MODEL_BR, h::MODEL_LAYOUT),
            ("*Paper_Space", h::PAPER_BR, h::PAPER_LAYOUT),
        ] {
            record(
                d,
                "BLOCK_RECORD",
                br,
                h::BLOCK_RECORD_TABLE,
                "AcDbBlockTableRecord",
            );
            d.p(2, name);
            d.hx(340, layout);
        }
        for (name, br, _, _) in blocks {
            record(
                d,
                "BLOCK_RECORD",
                *br,
                h::BLOCK_RECORD_TABLE,
                "AcDbBlockTableRecord",
            );
            d.p(2, name);
            d.hx(340, 0);
        }
        d.p(0, "ENDTAB");
    }
    d.p(0, "ENDSEC");
}

fn block_begin(d: &mut Dxf, name: &str, handle: u64, br: u64, paper: bool) {
    d.p(0, "BLOCK");
    if d.r2000 {
        d.hx(5, handle);
        d.hx(330, br);
        d.p(100, "AcDbEntity");
        if paper {
            d.p(67, 1);
        }
    }
    d.p(8, "0");
    d.sub("AcDbBlockBegin");
    d.p(2, name);
    d.p(70, 0);
    d.xy(10, P2::new(0.0, 0.0));
    d.p(3, name);
    d.p(1, "");
}

fn block_end(d: &mut Dxf, handle: u64, br: u64, paper: bool) {
    d.p(0, "ENDBLK");
    if d.r2000 {
        d.hx(5, handle);
        d.hx(330, br);
        d.p(100, "AcDbEntity");
        if paper {
            d.p(67, 1);
        }
    }
    d.p(8, "0");
    d.sub("AcDbBlockEnd");
}

fn objects(d: &mut Dxf) {
    d.p(0, "SECTION");
    d.p(2, "OBJECTS");
    // root dictionary
    d.p(0, "DICTIONARY");
    d.hx(5, h::ROOT_DICT);
    d.hx(330, 0);
    d.p(100, "AcDbDictionary");
    d.p(281, 1);
    for (name, hd) in [
        ("ACAD_GROUP", h::GROUP_DICT),
        ("ACAD_LAYOUT", h::LAYOUT_DICT),
        ("ACAD_MLINESTYLE", h::MLINESTYLE_DICT),
        ("ACAD_PLOTSETTINGS", h::PLOTSETTINGS_DICT),
        ("ACAD_PLOTSTYLENAME", h::PLOTSTYLE_DICT),
    ] {
        d.p(3, name);
        d.hx(350, hd);
    }
    let dict = |d: &mut Dxf, hd: u64, entries: &[(&str, u64)]| {
        d.p(0, "DICTIONARY");
        d.hx(5, hd);
        d.hx(330, h::ROOT_DICT);
        d.p(100, "AcDbDictionary");
        d.p(281, 1);
        for &(n, e) in entries {
            d.p(3, n);
            d.hx(350, e);
        }
    };
    dict(d, h::GROUP_DICT, &[]);
    dict(
        d,
        h::LAYOUT_DICT,
        &[("Model", h::MODEL_LAYOUT), ("Layout1", h::PAPER_LAYOUT)],
    );
    dict(d, h::MLINESTYLE_DICT, &[("Standard", h::MLINESTYLE)]);
    dict(d, h::PLOTSETTINGS_DICT, &[]);
    d.p(0, "ACDBDICTIONARYWDFLT");
    d.hx(5, h::PLOTSTYLE_DICT);
    d.hx(330, h::ROOT_DICT);
    d.p(100, "AcDbDictionary");
    d.p(281, 1);
    d.p(3, "Normal");
    d.hx(350, h::PLACEHOLDER);
    d.p(100, "AcDbDictionaryWithDefault");
    d.hx(340, h::PLACEHOLDER);
    d.p(0, "ACDBPLACEHOLDER");
    d.hx(5, h::PLACEHOLDER);
    d.hx(330, h::PLOTSTYLE_DICT);
    for (hd, name, tab, br) in [
        (h::MODEL_LAYOUT, "Model", 0, h::MODEL_BR),
        (h::PAPER_LAYOUT, "Layout1", 1, h::PAPER_BR),
    ] {
        d.p(0, "LAYOUT");
        d.hx(5, hd);
        d.hx(330, h::LAYOUT_DICT);
        d.p(100, "AcDbPlotSettings");
        d.p(1, "");
        d.p(4, "A3");
        d.p(6, "");
        for (k, v) in [
            (40, "7.5"),
            (41, "20.0"),
            (42, "7.5"),
            (43, "20.0"),
            (44, "420.0"),
            (45, "297.0"),
            (46, "0.0"),
            (47, "0.0"),
            (48, "0.0"),
            (49, "0.0"),
            (140, "0.0"),
            (141, "0.0"),
            (142, "1.0"),
            (143, "1.0"),
        ] {
            d.p(k, v);
        }
        d.p(70, if tab == 0 { 1024 } else { 0 });
        d.p(72, 1);
        d.p(73, 0);
        d.p(74, 5);
        d.p(7, "");
        d.p(75, 16);
        d.p(76, 0);
        d.p(77, 2);
        d.p(78, 300);
        d.p(147, "1.0");
        d.p(148, "0.0");
        d.p(149, "0.0");
        d.p(100, "AcDbLayout");
        d.p(1, name);
        d.p(70, 1);
        d.p(71, tab);
        for (k, v) in [
            (10, "0.0"),
            (20, "0.0"),
            (11, "420.0"),
            (21, "297.0"),
            (12, "0.0"),
            (22, "0.0"),
            (32, "0.0"),
            (14, "1e20"),
            (24, "1e20"),
            (34, "1e20"),
            (15, "-1e20"),
            (25, "-1e20"),
            (35, "-1e20"),
            (146, "0.0"),
            (13, "0.0"),
            (23, "0.0"),
            (33, "0.0"),
            (16, "1.0"),
            (26, "0.0"),
            (36, "0.0"),
            (17, "0.0"),
            (27, "1.0"),
            (37, "0.0"),
        ] {
            d.p(k, v);
        }
        d.p(76, 1);
        d.hx(330, br);
    }
    d.p(0, "MLINESTYLE");
    d.hx(5, h::MLINESTYLE);
    d.hx(330, h::MLINESTYLE_DICT);
    d.p(100, "AcDbMlineStyle");
    d.p(2, "Standard");
    d.p(70, 0);
    d.p(3, "");
    d.p(62, 256);
    d.p(51, "90.0");
    d.p(52, "90.0");
    d.p(71, 2);
    d.p(49, "0.5");
    d.p(62, 256);
    d.p(6, "BYLAYER");
    d.p(49, "-0.5");
    d.p(62, 256);
    d.p(6, "BYLAYER");
    d.p(0, "ENDSEC");
}

/// Output transform: the layout is rotated by `export.rotate_output` first; then the chosen corner of the
/// rotated layout (in the output frame) is moved to (0, 0), so every coordinate is ≥ 0 for the default
/// bottom-left origin whatever the rotation.
fn output_transform(opts: &WriteOptions, total_w: f64, total_h: f64) -> Affine2 {
    let quarter = (f64::from(opts.rotate_output) / 90.0).round() as i64;
    let rot = match quarter.rem_euclid(4) {
        1 => Affine2 {
            a: 0.0,
            b: -1.0,
            c: 1.0,
            d: 0.0,
            tx: 0.0,
            ty: 0.0,
        },
        2 => Affine2::scale(-1.0, -1.0),
        3 => Affine2 {
            a: 0.0,
            b: 1.0,
            c: -1.0,
            d: 0.0,
            tx: 0.0,
            ty: 0.0,
        },
        _ => Affine2::IDENTITY,
    };
    let b = [
        P2::new(0.0, 0.0),
        P2::new(total_w, 0.0),
        P2::new(total_w, total_h),
        P2::new(0.0, total_h),
    ]
    .into_iter()
    .fold(BBox::EMPTY, |b, p| b.include(rot.apply(p)));
    let corner = match opts.origin {
        Corner::BottomLeft => b.min,
        Corner::BottomRight => P2::new(b.max.x, b.min.y),
        Corner::TopLeft => P2::new(b.min.x, b.max.y),
        Corner::TopRight => b.max,
    };
    Affine2::translate(-corner.x, -corner.y).then_after(&rot)
}

/// Order of placements: part-in-part guests before their hosts (deepest first), otherwise as given.
fn placement_order(pl: &[Placement]) -> Vec<usize> {
    let depth = |mut i: usize| {
        let mut d = 0usize;
        while let Some(hst) = pl.get(i).and_then(|p| p.host) {
            d += 1;
            if d > pl.len() {
                break; // cycle: give up
            }
            i = hst;
        }
        d
    };
    let mut idx: Vec<(usize, usize)> = (0..pl.len()).map(|i| (depth(i), i)).collect();
    idx.sort_by(|x, y| y.0.cmp(&x.0).then(x.1.cmp(&y.1)));
    idx.into_iter().map(|(_, i)| i).collect()
}

fn is_rigid(t: &Affine2) -> bool {
    let (sx, sy) = t.scale_factors();
    t.is_similarity(1e-9) && (sx - 1.0).abs() < 1e-9 && (sy - 1.0).abs() < 1e-9
}

/// Writes one sheet layout.
pub fn write_sheet(parts: &[PartOut], sheet: &SheetOut, opts: &WriteOptions) -> Written {
    write_layout(parts, std::slice::from_ref(sheet), opts)
}

/// Writes several sheets side by side in one file (`export.layout = combined`), [`COMBINED_GAP_MM`] apart.
pub fn write_combined(parts: &[PartOut], sheets: &[SheetOut], opts: &WriteOptions) -> Written {
    write_layout(parts, sheets, opts)
}

fn write_layout(parts: &[PartOut], sheets: &[SheetOut], opts: &WriteOptions) -> Written {
    let mut warnings = Vec::new();
    let mut offsets = Vec::with_capacity(sheets.len());
    let mut x = 0.0;
    let mut total_h: f64 = 0.0;
    for s in sheets {
        offsets.push(x);
        x += s.width + COMBINED_GAP_MM;
        total_h = total_h.max(s.height);
    }
    let total_w = (x - COMBINED_GAP_MM).max(0.0);
    let out_t = output_transform(opts, total_w, total_h);

    // Everything to draw, in output coordinates.
    struct Item {
        part: usize,
        t: Affine2,
    }
    let mut items: Vec<Item> = Vec::new();
    let mut borders: Vec<Contour> = Vec::new();
    for (si, s) in sheets.iter().enumerate() {
        let sheet_t = out_t.then_after(&Affine2::translate(offsets[si], 0.0));
        if opts.sheet_border {
            let r = Contour::polygon(&[
                P2::new(0.0, 0.0),
                P2::new(s.width, 0.0),
                P2::new(s.width, s.height),
                P2::new(0.0, s.height),
            ]);
            if let Some(r) = r.transform(&sheet_t) {
                borders.push(r);
            }
        }
        for i in placement_order(&s.placements) {
            let p = &s.placements[i];
            if p.part >= parts.len() || !is_rigid(&p.transform) {
                warnings.push(WriteWarning::SkippedPlacement {
                    sheet: si,
                    placement: i,
                });
                continue;
            }
            items.push(Item {
                part: p.part,
                t: sheet_t.then_after(&p.transform),
            });
        }
    }

    // Extents.
    let mut ext = BBox::EMPTY;
    for it in &items {
        let b = parts[it.part].geometry.bbox();
        for q in [
            b.min,
            P2::new(b.max.x, b.min.y),
            b.max,
            P2::new(b.min.x, b.max.y),
        ] {
            ext = ext.include(it.t.apply(q));
        }
    }
    for b in &borders {
        ext = ext.union(b.bbox());
    }
    if ext.is_empty() {
        ext = BBox::EMPTY.include(P2::new(0.0, 0.0));
    }

    let mut d = Dxf::new(opts.version);
    // Block handles first (R2000): record, BLOCK, ENDBLK per part used.
    let mut used: Vec<usize> = items.iter().map(|it| it.part).collect();
    used.sort_unstable();
    used.dedup();
    let mut blocks: Vec<(String, u64, u64, u64)> = Vec::new();
    if opts.parts_as_blocks {
        for &pi in &used {
            let (br, b, e) = if d.r2000 {
                (d.handle(), d.handle(), d.handle())
            } else {
                (0, 0, 0)
            };
            blocks.push((block_name(pi, &parts[pi].name, opts.version), br, b, e));
        }
    }

    // Body first (entities need handles), header last (it needs $HANDSEED).
    let mut body = Dxf::new(opts.version);
    body.next = d.next;
    tables(&mut body, opts, ext, &blocks);
    body.p(0, "SECTION");
    body.p(2, "BLOCKS");
    if body.r2000 {
        block_begin(
            &mut body,
            "*Model_Space",
            h::MODEL_BLOCK,
            h::MODEL_BR,
            false,
        );
        block_end(&mut body, h::MODEL_ENDBLK, h::MODEL_BR, false);
        block_begin(&mut body, "*Paper_Space", h::PAPER_BLOCK, h::PAPER_BR, true);
        block_end(&mut body, h::PAPER_ENDBLK, h::PAPER_BR, true);
    }
    for (k, &pi) in used.iter().enumerate() {
        let Some((name, br, b, e)) = blocks.get(k).cloned() else {
            break;
        };
        block_begin(&mut body, &name, b, br, false);
        write_geometry(&mut body, &parts[pi].geometry, opts, br);
        block_end(&mut body, e, br, false);
    }
    body.p(0, "ENDSEC");

    body.p(0, "SECTION");
    body.p(2, "ENTITIES");
    let mut mirrored_text = 0usize;
    let mut mirrored_inserts_with_text = 0usize;
    for b in &borders {
        write_path(
            &mut body,
            &b.edges,
            true,
            &opts.layer_sheet,
            h::MODEL_BR,
            opts.contours,
        );
    }
    for it in &items {
        let g = &parts[it.part].geometry;
        let has_text = opts.text && !g.texts.is_empty();
        if opts.parts_as_blocks {
            let k = used.binary_search(&it.part).unwrap_or(0);
            let name = blocks.get(k).map(|b| b.0.clone()).unwrap_or_default();
            let t = it.t;
            let mirror = t.is_mirror();
            // linear part = R(θ)·diag(sx, 1) with sx = −1 when mirrored
            let theta = if mirror {
                (-t.c).atan2(-t.a)
            } else {
                t.c.atan2(t.a)
            };
            body.head("INSERT", "0", h::MODEL_BR);
            body.sub("AcDbBlockReference");
            body.p(2, &name);
            body.xy(10, P2::new(t.tx, t.ty));
            body.p(41, if mirror { "-1.0" } else { "1.0" });
            body.p(42, "1.0");
            body.p(43, "1.0");
            let deg = theta.to_degrees().rem_euclid(360.0);
            if deg.abs() > 1e-12 {
                body.p(50, a(deg));
            }
            if mirror && has_text {
                mirrored_inserts_with_text += 1;
            }
        } else {
            let Some(g2) = g.transform(&it.t) else {
                continue;
            };
            if it.t.is_mirror() && has_text {
                mirrored_text += g.texts.len();
            }
            write_geometry(&mut body, &g2, opts, h::MODEL_BR);
        }
    }
    body.p(0, "ENDSEC");
    if body.r2000 {
        objects(&mut body);
    }
    body.p(0, "EOF");

    header(&mut d, opts.version, ext, body.next);
    if d.r2000 {
        d.p(0, "SECTION");
        d.p(2, "CLASSES");
        d.p(0, "ENDSEC");
    }
    let mut s = d.s;
    s.push_str(&body.s);
    if mirrored_text > 0 {
        warnings.push(WriteWarning::MirroredText {
            count: mirrored_text,
        });
    }
    if mirrored_inserts_with_text > 0 {
        warnings.push(WriteWarning::MirroredBlockText {
            count: mirrored_inserts_with_text,
        });
    }
    Written {
        bytes: s.into_bytes(),
        warnings,
    }
}

// ------------------------------------------------------------------------------------------- files

/// Expands `export.file_pattern` (`{job}`, `{n}`, `{repeat}`…) with the given values and makes the result a
/// safe Windows file name (without extension). Unknown variables stay as they are.
pub fn expand_pattern(pattern: &str, vars: &[(&str, String)]) -> String {
    let mut s = pattern.to_string();
    for (k, v) in vars {
        s = s.replace(&format!("{{{k}}}"), v);
    }
    let mut out: String = s
        .chars()
        .map(|c| {
            if c.is_control() || matches!(c, '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*') {
                '_'
            } else {
                c
            }
        })
        .collect();
    while out.ends_with(['.', ' ']) {
        out.pop();
    }
    if out.is_empty() {
        out.push_str("sheet");
    }
    // Windows device names can't be file names, whatever the extension.
    let base = out
        .split('.')
        .next()
        .unwrap_or("")
        .trim_end()
        .to_ascii_uppercase();
    let reserved = matches!(base.as_str(), "CON" | "PRN" | "AUX" | "NUL")
        || (base.len() == 4
            && (base.starts_with("COM") || base.starts_with("LPT"))
            && base.as_bytes()[3].is_ascii_digit()
            && base.as_bytes()[3] != b'0');
    if reserved {
        out.insert(0, '_');
    }
    out
}

/// `export.overwrite`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Overwrite {
    /// Ask the user (default).
    #[default]
    Ask,
    /// Overwrite existing files.
    Overwrite,
    /// Add " (2)", " (3)"… to the name.
    Rename,
}

/// What to do with a target file.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Target {
    /// Write to this path.
    Write(PathBuf),
    /// The file exists; ask the user (policy `Ask`).
    Ask(PathBuf),
}

/// Resolves the target path of `name` (with extension) in `dir` per the overwrite policy; `exists` tells
/// whether a path exists (injected for tests).
pub fn target_path(
    dir: &Path,
    name: &str,
    policy: Overwrite,
    exists: impl Fn(&Path) -> bool,
) -> Target {
    let first = dir.join(name);
    if !exists(&first) {
        return Target::Write(first);
    }
    match policy {
        Overwrite::Overwrite => Target::Write(first),
        Overwrite::Ask => Target::Ask(first),
        Overwrite::Rename => {
            let (stem, ext) = match name.rfind('.') {
                Some(i) if i > 0 => (&name[..i], &name[i..]),
                _ => (name, ""),
            };
            for k in 2..10_000 {
                let p = dir.join(format!("{stem} ({k}){ext}"));
                if !exists(&p) {
                    return Target::Write(p);
                }
            }
            Target::Ask(first)
        }
    }
}

/// One manifest row (`features.manifest`).
#[derive(Clone, Debug, PartialEq)]
pub struct ManifestRow {
    /// File name.
    pub file: String,
    /// How many times the sheet is cut.
    pub repeat: u32,
    /// Part code.
    pub part_code: String,
    /// Part name.
    pub part_name: String,
    /// Quantity on one sheet.
    pub quantity: u32,
    /// Material.
    pub material: String,
    /// Thickness (mm).
    pub thickness: f64,
}

/// Manifest rows of one sheet file: one row per part, in order of first appearance.
pub fn manifest_rows(
    file: &str,
    repeat: u32,
    parts: &[PartOut],
    sheet: &SheetOut,
    material: &str,
    thickness: f64,
) -> Vec<ManifestRow> {
    let mut rows: Vec<ManifestRow> = Vec::new();
    for p in &sheet.placements {
        // the same placements the writer writes
        let Some(part) = parts.get(p.part).filter(|_| is_rigid(&p.transform)) else {
            continue;
        };
        match rows
            .iter_mut()
            .find(|r| r.part_code == part.code && r.part_name == part.name)
        {
            Some(r) => r.quantity += 1,
            None => rows.push(ManifestRow {
                file: file.to_string(),
                repeat,
                part_code: part.code.clone(),
                part_name: part.name.clone(),
                quantity: 1,
                material: material.to_string(),
                thickness,
            }),
        }
    }
    rows
}

fn csv_field(s: &str) -> String {
    if s.contains([',', '"', '\n', '\r']) {
        format!("\"{}\"", s.replace('"', "\"\""))
    } else {
        s.to_string()
    }
}

/// Manifest CSV (UTF-8 with BOM so Excel shows Arabic names correctly).
pub fn manifest_csv(rows: &[ManifestRow]) -> String {
    let mut s =
        String::from("\u{FEFF}file,repeat,part_code,part_name,quantity,material,thickness_mm\r\n");
    for r in rows {
        let _ = write!(
            s,
            "{},{},{},{},{},{},{}\r\n",
            csv_field(&r.file),
            r.repeat,
            csv_field(&r.part_code),
            csv_field(&r.part_name),
            r.quantity,
            csv_field(&r.material),
            r.thickness
        );
    }
    s
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers_and_text() {
        assert_eq!(c(1.0), "1.0");
        assert_eq!(c(-0.0), "0.0");
        assert_eq!(c(1e-12), "0.0");
        assert_eq!(c(2.5), "2.5");
        assert_eq!(c(f64::NAN), "0.0");
        assert_eq!(dxf_text("A-1"), "A-1");
        assert_eq!(dxf_text("قطعة"), "\\U+0642\\U+0637\\U+0639\\U+0629");
        assert_eq!(dxf_text("a\nb"), "a b");
        assert_eq!(
            block_name(0, "Bracket L/R", DxfVersion::R2000),
            "P1_Bracket_L_R"
        );
        assert_eq!(block_name(2, "x", DxfVersion::R12), "P3_X");
    }

    #[test]
    fn patterns_and_targets() {
        let v = [
            ("job", "J1".to_string()),
            ("n", "3".to_string()),
            ("repeat", "2".to_string()),
        ];
        assert_eq!(expand_pattern("{job}_S{n}_x{repeat}", &v), "J1_S3_x2");
        assert_eq!(expand_pattern("a/b:c?{x}", &v), "a_b_c_{x}");
        assert_eq!(expand_pattern("...", &v), "sheet");
        assert_eq!(expand_pattern("con", &v), "_con");
        assert_eq!(
            expand_pattern("{job}", &[("job", "LPT1.x".into())]),
            "_LPT1.x"
        );
        assert_eq!(expand_pattern("COM0", &v), "COM0");
        assert_eq!(expand_pattern("CONSOLE", &v), "CONSOLE");
        let dir = Path::new("out");
        let taken = |p: &Path| p == Path::new("out/a.dxf") || p == Path::new("out/a (2).dxf");
        assert_eq!(
            target_path(dir, "a.dxf", Overwrite::Rename, taken),
            Target::Write(PathBuf::from("out/a (3).dxf"))
        );
        assert_eq!(
            target_path(dir, "a.dxf", Overwrite::Ask, taken),
            Target::Ask(PathBuf::from("out/a.dxf"))
        );
        assert_eq!(
            target_path(dir, "b.dxf", Overwrite::Ask, taken),
            Target::Write(PathBuf::from("out/b.dxf"))
        );
    }

    #[test]
    fn manifest() {
        let part = |code: &str| PartOut {
            code: code.into(),
            name: format!("name, {code}"),
            geometry: PartGeometry::default(),
        };
        let parts = vec![part("A"), part("B")];
        let pl = |p| Placement {
            part: p,
            transform: Affine2::IDENTITY,
            host: None,
        };
        let sheet = SheetOut {
            width: 100.0,
            height: 100.0,
            placements: vec![pl(0), pl(1), pl(0)],
        };
        let rows = manifest_rows("s1.dxf", 3, &parts, &sheet, "S235", 2.0);
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0].quantity, 2);
        let csv = manifest_csv(&rows);
        assert!(csv.contains("s1.dxf,3,A,\"name, A\",2,S235,2\r\n"), "{csv}");
    }

    #[test]
    fn guests_first() {
        let pl = |host| Placement {
            part: 0,
            transform: Affine2::IDENTITY,
            host,
        };
        let v = vec![pl(None), pl(Some(0)), pl(Some(1)), pl(None)];
        assert_eq!(placement_order(&v), vec![2, 1, 0, 3]);
        // a cycle does not hang
        let w = vec![pl(Some(1)), pl(Some(0))];
        assert_eq!(placement_order(&w).len(), 2);
    }

    #[test]
    fn output_transform_corners_and_rotation() {
        let o = WriteOptions {
            origin: Corner::TopRight,
            ..Default::default()
        };
        let t = output_transform(&o, 3000.0, 1500.0);
        let p = t.apply(P2::new(3000.0, 1500.0));
        assert!(p.x.abs() < 1e-12 && p.y.abs() < 1e-12);
        // 90°: the sheet stands upright, its bottom-left (in the output) at (0, 0)
        let o = WriteOptions {
            rotate_output: 90,
            ..Default::default()
        };
        let t = output_transform(&o, 3000.0, 1500.0);
        let p = t.apply(P2::new(3000.0, 0.0));
        assert!((p.x - 1500.0).abs() < 1e-12 && (p.y - 3000.0).abs() < 1e-12);
        let q = t.apply(P2::new(0.0, 1500.0));
        assert!(q.x.abs() < 1e-12 && q.y.abs() < 1e-12);
        for rot in [0, 90, 180, 270] {
            let o = WriteOptions {
                rotate_output: rot,
                ..Default::default()
            };
            let t = output_transform(&o, 3000.0, 1500.0);
            for p in [
                P2::new(0.0, 0.0),
                P2::new(3000.0, 0.0),
                P2::new(3000.0, 1500.0),
                P2::new(0.0, 1500.0),
            ] {
                let r = t.apply(p);
                assert!(r.x > -1e-9 && r.y > -1e-9, "{rot}");
            }
        }
    }
}
