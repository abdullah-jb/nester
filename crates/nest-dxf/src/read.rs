//! Stages 1–4 (PLAN §7.1): read, expand blocks, classify layers, convert entities to edges in mm.

use crate::curves::{self, BSpline, EllipseArc};
use crate::issue::{Issue, IssueCode, Location};
use crate::options::{ImportOptions, Role};
use crate::structure::{self, RawBlock, RawDrawing, RawEnt};
use crate::tags::{self, Tag};
use crate::text::{self, Decoder};
use nest_geom::{Affine2, Edge, P2, TextMark};
use std::collections::{BTreeMap, HashMap};
use std::f64::consts::{PI, TAU};

/// Maximum block nesting depth (PLAN §7.1 stage 2).
pub const MAX_BLOCK_DEPTH: usize = 16;
/// Maximum MINSERT cells expanded per insert.
pub const MAX_MINSERT_CELLS: i64 = 10_000;
/// Maximum number of edges produced from one file (protects memory on hostile files).
pub const MAX_EDGES: usize = 5_000_000;

/// Where an item came from.
#[derive(Clone, Debug, PartialEq)]
pub struct Source {
    /// Line (ASCII) or byte offset (binary) of the top-level entity.
    pub pos: u64,
    /// Entity type of the item (e.g. `LWPOLYLINE`).
    pub kind: String,
}

/// Geometry of a flattened item.
#[derive(Clone, Debug, PartialEq)]
pub enum Geom {
    /// A chain of edges (one source entity), in mm.
    Path {
        /// Edges in order; consecutive edges share endpoints.
        edges: Vec<Edge>,
        /// The entity is closed (closed polyline, circle, full ellipse, closed spline).
        closed: bool,
    },
    /// A text.
    Text(TextMark),
}

/// One flattened item in world coordinates (mm).
#[derive(Clone, Debug, PartialEq)]
pub struct Item {
    /// Effective layer (after the layer-0 rule).
    pub layer: String,
    /// Role (cut or mark; ignored items are not kept).
    pub role: Role,
    /// Geometry.
    pub geom: Geom,
    /// Source.
    pub src: Source,
}

/// Layer summary for the import dialog (PLAN §7.5).
#[derive(Clone, Debug, PartialEq)]
pub struct LayerInfo {
    /// Name.
    pub name: String,
    /// Number of entities (after block expansion).
    pub entities: usize,
    /// Role by the rules.
    pub role: Role,
    /// Off or frozen.
    pub hidden: bool,
}

/// Units resolution.
#[derive(Clone, Debug, PartialEq)]
pub struct UnitsInfo {
    /// `$INSUNITS` as found.
    pub insunits: Option<i64>,
    /// Millimetres per drawing unit.
    pub to_mm: f64,
    /// True when the default units were used (IMP001).
    pub assumed: bool,
    /// Name of the units used.
    pub name: &'static str,
}

/// Result of stages 1–4.
#[derive(Clone, Debug, PartialEq)]
pub struct Flat {
    /// `$ACADVER` (empty when missing).
    pub acadver: String,
    /// Binary DXF.
    pub binary: bool,
    /// Units.
    pub units: UnitsInfo,
    /// Layers.
    pub layers: Vec<LayerInfo>,
    /// Items (cut and mark).
    pub items: Vec<Item>,
    /// Issues found so far.
    pub issues: Vec<Issue>,
    /// The file could not be read (IMP018); `items` is empty.
    pub failed: bool,
}

/// `$INSUNITS` → (mm per unit, name).
pub fn insunits_to_mm(u: i64) -> Option<(f64, &'static str)> {
    Some(match u {
        1 => (25.4, "inch"),
        2 => (304.8, "ft"),
        3 => (1_609_344.0, "mi"),
        4 => (1.0, "mm"),
        5 => (10.0, "cm"),
        6 => (1000.0, "m"),
        7 => (1.0e6, "km"),
        8 => (2.54e-5, "µin"),
        9 => (0.0254, "mil"),
        10 => (914.4, "yd"),
        11 => (1.0e-7, "Å"),
        12 => (1.0e-6, "nm"),
        13 => (1.0e-3, "µm"),
        14 => (100.0, "dm"),
        15 => (1.0e4, "dam"),
        16 => (1.0e5, "hm"),
        17 => (1.0e12, "Gm"),
        18 => (1.495_978_707e14, "AU"),
        19 => (9.460_730_472_580_8e18, "ly"),
        20 => (3.085_677_581_49e19, "pc"),
        _ => return None,
    })
}

fn failed(reason: String, pos: Option<(u64, bool)>, binary: bool, opts: &ImportOptions) -> Flat {
    let mut i = Issue::new(IssueCode::Imp018).arg("reason", reason);
    if let Some((at, byte_offset)) = pos {
        i = i.at(Location::Source { at, byte_offset });
    }
    Flat {
        acadver: String::new(),
        binary,
        units: UnitsInfo {
            insunits: None,
            to_mm: opts.default_units.mm(),
            assumed: true,
            name: opts.default_units.as_str(),
        },
        layers: Vec::new(),
        items: Vec::new(),
        issues: vec![i],
        failed: true,
    }
}

/// Reads a DXF file (stages 1–4). Never panics on malformed input; problems become issues.
pub fn read(data: &[u8], opts: &ImportOptions) -> Flat {
    let binary = data.starts_with(tags::BINARY_SENTINEL);
    if tags::looks_like_dwg(data) {
        return failed(
            "this is a DWG file; save it as DXF in the CAD program".into(),
            None,
            false,
            opts,
        );
    }
    let tags = match tags::tokenize(data) {
        Ok(t) => t,
        Err(e) => return failed(e.reason, Some((e.pos, e.binary)), binary, opts),
    };
    let raw = match structure::parse(&tags) {
        Ok(r) => r,
        Err(e) => return failed(e.reason, Some((e.pos, binary)), binary, opts),
    };
    convert(&raw, binary, opts)
}

/// [`read`] behind `catch_unwind` (G9): a panic becomes an IMP018 issue.
pub fn read_guarded(data: &[u8], opts: &ImportOptions) -> Flat {
    match std::panic::catch_unwind(|| read(data, opts)) {
        Ok(f) => f,
        Err(_) => failed(
            "internal error while reading the file (please report it)".into(),
            None,
            data.starts_with(tags::BINARY_SENTINEL),
            opts,
        ),
    }
}

/// Primitive in an entity's own frame, before mapping to world mm.
enum Prim {
    Seg(P2, P2),
    Arc {
        c: P2,
        r: f64,
        start: f64,
        sweep: f64,
    },
    Ell(EllipseArc),
    Spline(BSpline),
    FitPts(Vec<P2>, Option<P2>, Option<P2>),
}

/// A text entity before decoding.
struct RawText<'r> {
    raw: &'r [u8],
    mtext: bool,
    pos: P2,
    height: f64,
    rot_rad: f64,
}

struct Ctx<'a, 'o> {
    opts: &'o ImportOptions,
    dec: Decoder,
    blocks: &'a HashMap<String, RawBlock<'a>>,
    layer_hidden: HashMap<String, bool>,
    layer_counts: BTreeMap<String, (String, usize)>,
    items: Vec<Item>,
    edges: usize,
    unsupported: BTreeMap<String, usize>,
    nonplanar: usize,
    nonplanar_at: Option<P2>,
    nonuniform: usize,
    fallback_text: bool,
    recursion: Vec<String>,
    minsert_clamped: usize,
    too_big: bool,
}

/// Largest coordinate or axis length accepted, in mm (10 km, far beyond any sheet). Larger values only come
/// from damaged files and make curve fitting run practically forever (ADR-032).
const MAX_ABS_MM: f64 = 1e7;

/// True when the primitive, mapped by `t`, stays within [`MAX_ABS_MM`] (NaN and infinity do not).
fn in_range(p: &Prim, t: &Affine2) -> bool {
    let ok = |q: P2| q.x.abs() <= MAX_ABS_MM && q.y.abs() <= MAX_ABS_MM;
    let at = |q: P2| ok(t.apply(q));
    let vec = |v: P2| ok(t.apply_vec(v));
    match p {
        Prim::Seg(a, b) => at(*a) && at(*b),
        // Points on the arc, not its centre: a nearly straight bulge has a legitimately huge radius.
        &Prim::Arc { c, r, start, sweep } => [0.0, 0.5, 1.0].iter().all(|k| {
            let (sn, cs) = (start + sweep * k).sin_cos();
            at(c + P2::new(cs, sn).scale(r))
        }),
        Prim::Ell(e) => at(e.c) && vec(e.u) && vec(e.v),
        Prim::Spline(s) => s.ctrl.iter().all(|&q| at(q)),
        Prim::FitPts(pts, ..) => pts.iter().all(|&q| at(q)),
    }
}

/// Arbitrary-axis algorithm restricted to ±Z: OCS → WCS map, `None` when the extrusion is not ±Z.
fn ocs(ext: (f64, f64, f64)) -> Option<Affine2> {
    let l = (ext.0 * ext.0 + ext.1 * ext.1 + ext.2 * ext.2).sqrt();
    if l.is_nan() || l <= 0.0 {
        return Some(Affine2::IDENTITY);
    }
    let (nx, ny, nz) = (ext.0 / l, ext.1 / l, ext.2 / l);
    if nx.abs() > 1e-6 || ny.abs() > 1e-6 {
        return None;
    }
    Some(if nz > 0.0 {
        Affine2::IDENTITY
    } else {
        Affine2::scale(-1.0, 1.0)
    })
}

impl Ctx<'_, '_> {
    fn hidden(&self, layer: &str) -> bool {
        !self.opts.include_hidden_layers
            && self
                .layer_hidden
                .get(&layer.to_uppercase())
                .copied()
                .unwrap_or(false)
    }

    fn count_layer(&mut self, layer: &str) {
        let e = self
            .layer_counts
            .entry(layer.to_uppercase())
            .or_insert_with(|| (layer.to_string(), 0));
        e.1 += 1;
    }

    fn unsupported(&mut self, kind: &str) {
        *self.unsupported.entry(kind.to_string()).or_insert(0) += 1;
    }

    fn nonplanar(&mut self, m: &Affine2, e: &RawEnt<'_>) {
        self.nonplanar += 1;
        if self.nonplanar_at.is_none() {
            self.nonplanar_at = Some(m.apply(P2::new(e.f(10, 0.0), e.f(20, 0.0))));
        }
    }

    /// Maps primitives to world edges.
    fn emit(&mut self, prims: Vec<Prim>, t: &Affine2) -> Vec<Edge> {
        let tol = self.opts.curve_tolerance_mm;
        let similar = t.is_similarity(1e-9);
        let mut out = Vec::new();
        let mut warned_nonuniform = false;
        for p in prims {
            match p {
                Prim::Seg(a, b) => out.push(Edge::line(t.apply(a), t.apply(b))),
                Prim::Arc { c, r, start, sweep } => {
                    let arc = Edge::Arc { c, r, start, sweep };
                    match (similar, arc.transform(t)) {
                        (true, Some(e)) => out.push(e),
                        _ => {
                            if !warned_nonuniform {
                                self.nonuniform += 1;
                                warned_nonuniform = true;
                            }
                            let ell = curves::arc_as_ellipse(
                                c,
                                r,
                                start,
                                sweep,
                                |p| t.apply(p),
                                |v| t.apply_vec(v),
                            );
                            out.extend(curves::ellipse_to_edges(&ell, tol));
                        }
                    }
                }
                Prim::Ell(e) => {
                    let m = EllipseArc {
                        c: t.apply(e.c),
                        u: t.apply_vec(e.u),
                        v: t.apply_vec(e.v),
                        ..e
                    };
                    out.extend(curves::ellipse_to_edges(&m, tol));
                }
                Prim::Spline(s) => {
                    let s = BSpline {
                        ctrl: s.ctrl.iter().map(|&p| t.apply(p)).collect(),
                        ..s
                    };
                    out.extend(curves::spline_to_edges(&s, tol));
                }
                Prim::FitPts(pts, a, b) => {
                    let pts: Vec<P2> = pts.iter().map(|&p| t.apply(p)).collect();
                    out.extend(curves::fit_points_to_edges(
                        &pts,
                        a.map(|v| t.apply_vec(v)),
                        b.map(|v| t.apply_vec(v)),
                    ));
                }
            }
        }
        out
    }

    fn push_path(&mut self, layer: &str, role: Role, edges: Vec<Edge>, closed: bool, src: &Source) {
        if self.too_big {
            return;
        }
        self.edges += edges.len();
        if self.edges > MAX_EDGES {
            self.too_big = true;
            return;
        }
        self.items.push(Item {
            layer: layer.to_string(),
            role,
            geom: Geom::Path { edges, closed },
            src: src.clone(),
        });
    }

    fn push_text(&mut self, layer: &str, role: Role, txt: RawText<'_>, t: &Affine2, src: &Source) {
        let RawText {
            raw,
            mtext,
            pos,
            height,
            rot_rad,
        } = txt;
        if role == Role::Ignore || !self.opts.text_as_mark || !self.opts.marking {
            return;
        }
        let (s, fb) = self.dec.decode(raw);
        self.fallback_text |= fb;
        let s = text::unescape_unicode(&s);
        let s = if mtext {
            text::strip_mtext(&s)
        } else {
            text::text_control_codes(&s)
        };
        if s.trim().is_empty() {
            return;
        }
        let dir = t.apply_vec(P2::new(rot_rad.cos(), rot_rad.sin()));
        let scale = t.det().abs().sqrt();
        self.items.push(Item {
            layer: layer.to_string(),
            role: Role::Mark,
            geom: Geom::Text(TextMark {
                pos: t.apply(pos),
                height: height * scale,
                rot_deg: dir.y.atan2(dir.x).to_degrees(),
                text: s,
            }),
            src: src.clone(),
        });
    }

    /// Expands entities with transform `m` (entity frame → world mm).
    fn expand(
        &mut self,
        ents: &[RawEnt<'_>],
        m: &Affine2,
        parent_layer: Option<&str>,
        stack: &mut Vec<String>,
        top_src: Option<&Source>,
    ) {
        for e in ents {
            if self.too_big {
                return;
            }
            let own = e.layer();
            let layer = match parent_layer {
                Some(p) if own == "0" => p.to_string(),
                _ => own,
            };
            if e.i(60, 0) == 1 {
                continue; // invisible entity
            }
            let src = top_src.cloned().unwrap_or_else(|| Source {
                pos: e.pos,
                kind: e.kind.clone(),
            });
            if e.kind != "INSERT" {
                self.count_layer(&layer);
            }
            if self.hidden(&layer) {
                continue;
            }
            let role = self.opts.layer_role(&layer);
            match e.kind.as_str() {
                "INSERT" => self.insert(e, m, &layer, stack, &src),
                "TEXT" | "ATTRIB" => {
                    if e.kind == "ATTRIB" && e.i(70, 0) & 1 == 1 {
                        continue;
                    }
                    let Some(o) = ocs(e.extrusion()) else {
                        self.nonplanar(m, e);
                        continue;
                    };
                    let t = m.then_after(&o);
                    let justified =
                        e.i(72, 0) != 0 || e.i(if e.kind == "TEXT" { 73 } else { 74 }, 0) != 0;
                    let pos = if justified && e.get(11).is_some() {
                        P2::new(e.f(11, 0.0), e.f(21, 0.0))
                    } else {
                        P2::new(e.f(10, 0.0), e.f(20, 0.0))
                    };
                    let raw = e.get(1).map(Tag::bytes).unwrap_or_default();
                    let txt = RawText {
                        raw,
                        mtext: false,
                        pos,
                        height: e.f(40, 1.0),
                        rot_rad: e.f(50, 0.0).to_radians(),
                    };
                    self.push_text(&layer, role, txt, &t, &src);
                }
                "MTEXT" => {
                    // WCS insertion point; text in 3-chunks followed by the final 1.
                    let mut raw: Vec<u8> = Vec::new();
                    for t in e.tags.iter().filter(|t| t.code == 3) {
                        raw.extend_from_slice(t.bytes());
                    }
                    if let Some(t) = e.get(1) {
                        raw.extend_from_slice(t.bytes());
                    }
                    let rot = if e.get(11).is_some() {
                        e.f(21, 0.0).atan2(e.f(11, 1.0))
                    } else {
                        e.f(50, 0.0)
                    };
                    let pos = P2::new(e.f(10, 0.0), e.f(20, 0.0));
                    let txt = RawText {
                        raw: &raw,
                        mtext: true,
                        pos,
                        height: e.f(40, 1.0),
                        rot_rad: rot,
                    };
                    self.push_text(&layer, role, txt, m, &src);
                }
                _ => {
                    if role == Role::Ignore {
                        continue;
                    }
                    if let Some((prims, closed, frame)) = self.entity_prims(e, m) {
                        let t = m.then_after(&frame);
                        if !prims.iter().all(|p| in_range(p, &t)) {
                            self.unsupported(&format!("{} (coordinates out of range)", e.kind));
                            continue;
                        }
                        let edges = self.emit(prims, &t);
                        if !edges.is_empty() {
                            self.push_path(&layer, role, edges, closed, &src);
                        }
                    }
                }
            }
        }
    }

    /// Primitives of a geometric entity, whether it is closed, and its frame (OCS map).
    fn entity_prims(&mut self, e: &RawEnt<'_>, m: &Affine2) -> Option<(Vec<Prim>, bool, Affine2)> {
        let id = Affine2::IDENTITY;
        match e.kind.as_str() {
            "LINE" => Some((
                vec![Prim::Seg(
                    P2::new(e.f(10, 0.0), e.f(20, 0.0)),
                    P2::new(e.f(11, 0.0), e.f(21, 0.0)),
                )],
                false,
                id,
            )),
            "CIRCLE" | "ARC" => {
                let Some(o) = ocs(e.extrusion()) else {
                    self.nonplanar(m, e);
                    return None;
                };
                let c = P2::new(e.f(10, 0.0), e.f(20, 0.0));
                let r = e.f(40, 0.0).abs();
                if e.kind == "CIRCLE" {
                    Some((
                        vec![
                            Prim::Arc {
                                c,
                                r,
                                start: 0.0,
                                sweep: PI,
                            },
                            Prim::Arc {
                                c,
                                r,
                                start: PI,
                                sweep: PI,
                            },
                        ],
                        true,
                        o,
                    ))
                } else {
                    let Edge::Arc { start, sweep, .. } =
                        Edge::dxf_arc(c, r, e.f(50, 0.0), e.f(51, 360.0))
                    else {
                        return None;
                    };
                    Some((vec![Prim::Arc { c, r, start, sweep }], false, o))
                }
            }
            "LWPOLYLINE" => {
                let Some(o) = ocs(e.extrusion()) else {
                    self.nonplanar(m, e);
                    return None;
                };
                let mut verts: Vec<(P2, f64)> = Vec::new();
                for t in e.tags {
                    match t.code {
                        10 => verts.push((P2::new(t.f(), 0.0), 0.0)),
                        20 => {
                            if let Some(v) = verts.last_mut() {
                                v.0.y = t.f();
                            }
                        }
                        42 => {
                            if let Some(v) = verts.last_mut() {
                                v.1 = t.f();
                            }
                        }
                        _ => {}
                    }
                }
                let closed = e.i(70, 0) & 1 == 1;
                Some((poly_prims(&verts, closed), closed, o))
            }
            "POLYLINE" => {
                let flags = e.i(70, 0);
                if flags & (16 | 64) != 0 {
                    self.unsupported(if flags & 64 != 0 {
                        "POLYFACE"
                    } else {
                        "POLYMESH"
                    });
                    return None;
                }
                let three_d = flags & 8 != 0;
                let o = if three_d {
                    id
                } else {
                    match ocs(e.extrusion()) {
                        Some(o) => o,
                        None => {
                            self.nonplanar(m, e);
                            return None;
                        }
                    }
                };
                let verts: Vec<(P2, f64)> = e
                    .children
                    .iter()
                    .filter(|v| v.i(70, 0) & (16 | 128) == 0)
                    .map(|v| (P2::new(v.f(10, 0.0), v.f(20, 0.0)), v.f(42, 0.0)))
                    .collect();
                let closed = flags & 1 == 1;
                Some((poly_prims(&verts, closed), closed, o))
            }
            "ELLIPSE" => {
                let n = e.extrusion();
                if ocs(n).is_none() {
                    self.nonplanar(m, e);
                    return None;
                }
                let c = P2::new(e.f(10, 0.0), e.f(20, 0.0));
                let u = P2::new(e.f(11, 1.0), e.f(21, 0.0));
                let ratio = e.f(40, 1.0);
                // minor = ratio · (N × major); N = ±Z
                let v = if n.2 >= 0.0 {
                    P2::new(-u.y, u.x).scale(ratio)
                } else {
                    P2::new(u.y, -u.x).scale(ratio)
                };
                let (t0, t1) = curves::ellipse_params(e.f(41, 0.0), e.f(42, TAU));
                let closed = (t1 - t0 - TAU).abs() < 1e-9;
                Some((vec![Prim::Ell(EllipseArc { c, u, v, t0, t1 })], closed, id))
            }
            "SPLINE" => {
                if e.get(210).is_some() && ocs(e.extrusion()).is_none() {
                    self.nonplanar(m, e);
                    return None;
                }
                let flags = e.i(70, 0);
                let degree = e.i(71, 3).clamp(0, 32) as usize;
                let mut knots = Vec::new();
                let mut weights = Vec::new();
                let mut ctrl: Vec<P2> = Vec::new();
                let mut fit: Vec<P2> = Vec::new();
                let mut cur: Option<i32> = None;
                for t in e.tags {
                    match t.code {
                        40 => knots.push(t.f()),
                        41 => weights.push(t.f()),
                        10 => {
                            ctrl.push(P2::new(t.f(), 0.0));
                            cur = Some(10);
                        }
                        11 => {
                            fit.push(P2::new(t.f(), 0.0));
                            cur = Some(11);
                        }
                        20 if cur == Some(10) => {
                            if let Some(p) = ctrl.last_mut() {
                                p.y = t.f();
                            }
                        }
                        21 if cur == Some(11) => {
                            if let Some(p) = fit.last_mut() {
                                p.y = t.f();
                            }
                        }
                        _ => {}
                    }
                }
                let closed = flags & 1 == 1;
                if !ctrl.is_empty() {
                    let s = BSpline {
                        degree,
                        knots,
                        ctrl,
                        weights: if flags & 4 != 0 { weights } else { Vec::new() },
                    };
                    match s.validate() {
                        Some(s) => Some((vec![Prim::Spline(s)], closed, id)),
                        None => {
                            self.unsupported("SPLINE (invalid definition)");
                            None
                        }
                    }
                } else if fit.len() >= 2 {
                    let tan =
                        |cx: i32, cy: i32| e.get(cx).map(|_| P2::new(e.f(cx, 0.0), e.f(cy, 0.0)));
                    let mut pts = fit;
                    if closed && pts.first() != pts.last() {
                        let f = pts[0];
                        pts.push(f);
                    }
                    Some((
                        vec![Prim::FitPts(pts, tan(12, 22), tan(13, 23))],
                        closed,
                        id,
                    ))
                } else {
                    self.unsupported("SPLINE (invalid definition)");
                    None
                }
            }
            "ATTDEF" | "SEQEND" | "VERTEX" | "ENDBLK" | "BLOCK" => None,
            other => {
                self.unsupported(other);
                None
            }
        }
    }

    fn insert(
        &mut self,
        e: &RawEnt<'_>,
        m: &Affine2,
        layer: &str,
        stack: &mut Vec<String>,
        src: &Source,
    ) {
        // Attributes are in world (parent) coordinates, not block coordinates.
        if !e.children.is_empty() && !self.hidden(layer) {
            self.expand(&e.children, m, None, stack, Some(src));
        }
        let name = e.get(2).map(Tag::text).unwrap_or_default();
        let key = name.to_uppercase();
        let Some(block) = self.blocks.get(&key) else {
            self.unsupported("INSERT (missing block)");
            return;
        };
        if block.flags & 4 != 0 {
            self.unsupported("XREF");
            return;
        }
        if stack.len() >= MAX_BLOCK_DEPTH || stack.contains(&key) {
            self.recursion.push(name);
            return;
        }
        let Some(o) = ocs(e.extrusion()) else {
            self.nonplanar(m, e);
            return;
        };
        let (sx, sy) = (e.f(41, 1.0), e.f(42, 1.0));
        if sx == 0.0 || sy == 0.0 {
            return;
        }
        let mut cols = e.i(70, 1).max(1);
        let mut rows = e.i(71, 1).max(1);
        if cols.saturating_mul(rows) > MAX_MINSERT_CELLS {
            self.minsert_clamped += 1;
            cols = cols.min(MAX_MINSERT_CELLS);
            rows = rows.min((MAX_MINSERT_CELLS / cols).max(1));
        }
        let (dc, dr) = (e.f(44, 0.0), e.f(45, 0.0));
        let ins = Affine2::translate(e.f(10, 0.0), e.f(20, 0.0));
        let rot = Affine2::rotate_deg(e.f(50, 0.0));
        let scale = Affine2::scale(sx, sy);
        let base = Affine2::translate(-block.base.0, -block.base.1);
        let ents = &block.ents;
        stack.push(key);
        for r in 0..rows {
            for c in 0..cols {
                let cell = Affine2::translate(c as f64 * dc, r as f64 * dr);
                let t = m
                    .then_after(&o)
                    .then_after(&ins)
                    .then_after(&rot)
                    .then_after(&cell)
                    .then_after(&scale)
                    .then_after(&base);
                self.expand(ents, &t, Some(layer), stack, Some(src));
                if self.too_big {
                    break;
                }
            }
        }
        stack.pop();
    }
}

/// Primitives of a polyline (vertices with bulges). Zero-length segments inside the polyline are dropped
/// (a polyline made only of zero-length segments keeps one, so the cleaner can report it).
fn poly_prims(verts: &[(P2, f64)], closed: bool) -> Vec<Prim> {
    let n = verts.len();
    let mut out = Vec::new();
    if n == 0 {
        return out;
    }
    if n == 1 {
        out.push(Prim::Seg(verts[0].0, verts[0].0));
        return out;
    }
    let segs = if closed { n } else { n - 1 };
    for i in 0..segs {
        let (a, b) = (verts[i].0, verts[(i + 1) % n].0);
        if a.dist(b) == 0.0 {
            continue;
        }
        let bulge = verts[i].1;
        match Edge::from_bulge(a, b, bulge) {
            Edge::Arc { c, r, start, sweep } => out.push(Prim::Arc { c, r, start, sweep }),
            Edge::Line { a, b } => out.push(Prim::Seg(a, b)),
        }
    }
    if out.is_empty() {
        out.push(Prim::Seg(verts[0].0, verts[0].0));
    }
    out
}

fn convert(raw: &RawDrawing<'_>, binary: bool, opts: &ImportOptions) -> Flat {
    let mut issues = Vec::new();
    let units = match raw.insunits.and_then(insunits_to_mm) {
        Some((k, name)) => UnitsInfo {
            insunits: raw.insunits,
            to_mm: k,
            assumed: false,
            name,
        },
        None => {
            issues.push(
                Issue::new(IssueCode::Imp001)
                    .arg("units", opts.default_units.as_str())
                    .fixed(),
            );
            UnitsInfo {
                insunits: raw.insunits,
                to_mm: opts.default_units.mm(),
                assumed: true,
                name: opts.default_units.as_str(),
            }
        }
    };
    let mut ctx = Ctx {
        opts,
        dec: Decoder::new(&raw.acadver, raw.codepage.as_deref()),
        blocks: &raw.blocks,
        layer_hidden: raw
            .layers
            .iter()
            .map(|l| (l.name.to_uppercase(), l.hidden))
            .collect(),
        layer_counts: BTreeMap::new(),
        items: Vec::new(),
        edges: 0,
        unsupported: BTreeMap::new(),
        nonplanar: 0,
        nonplanar_at: None,
        nonuniform: 0,
        fallback_text: false,
        recursion: Vec::new(),
        minsert_clamped: 0,
        too_big: false,
    };
    let root = Affine2::scale(units.to_mm, units.to_mm);
    let mut stack = Vec::new();
    ctx.expand(&raw.ents, &root, None, &mut stack, None);

    // Issues.
    if !ctx.unsupported.is_empty() {
        let total: usize = ctx.unsupported.values().sum();
        let types = ctx
            .unsupported
            .iter()
            .map(|(k, v)| format!("{k}: {v}"))
            .collect::<Vec<_>>()
            .join(", ");
        issues.push(
            Issue::new(IssueCode::Imp008)
                .arg("count", total)
                .arg("types", types),
        );
    }
    let mut seen = std::collections::BTreeSet::new();
    for b in &ctx.recursion {
        if seen.insert(b.to_uppercase()) {
            issues.push(Issue::new(IssueCode::Imp009).arg("block", b));
        }
    }
    if ctx.minsert_clamped > 0 {
        issues.push(
            Issue::new(IssueCode::Imp009)
                .arg(
                    "block",
                    format!("MINSERT larger than {MAX_MINSERT_CELLS} cells"),
                )
                .arg("count", ctx.minsert_clamped),
        );
    }
    if ctx.nonplanar > 0 {
        let mut i = Issue::new(IssueCode::Imp013)
            .arg("count", ctx.nonplanar)
            .fixed();
        if let Some(p) = ctx.nonplanar_at {
            i = i.at(Location::Point(p));
        }
        issues.push(i);
    }
    if ctx.nonuniform > 0 {
        issues.push(
            Issue::new(IssueCode::Imp014)
                .arg("count", ctx.nonuniform)
                .fixed(),
        );
    }
    if ctx.fallback_text {
        issues.push(
            Issue::new(IssueCode::Imp015)
                .arg("codepage", "ANSI_1252")
                .fixed(),
        );
    }
    if ctx.too_big {
        issues.push(Issue::new(IssueCode::Imp018).arg(
            "reason",
            format!("more than {MAX_EDGES} edges; the rest of the file was not read"),
        ));
    }

    // Layer table: every table layer plus layers only seen on entities.
    let mut layers: Vec<LayerInfo> = Vec::new();
    let mut listed = std::collections::HashSet::new();
    for l in &raw.layers {
        let key = l.name.to_uppercase();
        if !listed.insert(key.clone()) {
            continue;
        }
        layers.push(LayerInfo {
            name: l.name.clone(),
            entities: ctx.layer_counts.get(&key).map_or(0, |c| c.1),
            role: opts.layer_role(&l.name),
            hidden: l.hidden,
        });
    }
    for (key, (name, count)) in &ctx.layer_counts {
        if listed.insert(key.clone()) {
            layers.push(LayerInfo {
                name: name.clone(),
                entities: *count,
                role: opts.layer_role(name),
                hidden: false,
            });
        }
    }

    Flat {
        acadver: raw.acadver.clone(),
        binary,
        units,
        layers,
        items: ctx.items,
        issues,
        failed: false,
    }
}
