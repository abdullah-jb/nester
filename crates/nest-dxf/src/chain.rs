//! Stages 5–6 (PLAN §7.1): clean (snap, zero-length, duplicates, overlaps) and chain cut edges into closed
//! contours and open paths.

use crate::issue::{Issue, IssueCode, Location, Severity};
use crate::options::{ImportOptions, Mode, Role};
use crate::read::{Flat, Geom, Source};
use nest_geom::orig::norm_angle;
use nest_geom::{Contour, Edge, MarkPath, P2, TextMark};
use std::collections::HashMap;
use std::f64::consts::TAU;

/// A closed cut contour with where it came from.
#[derive(Clone, Debug, PartialEq)]
pub struct CutContour {
    /// The contour (orientation as chained; normalized in stage 7).
    pub contour: Contour,
    /// Layer of its first edge.
    pub layer: String,
    /// Source of its first edge.
    pub src: Source,
    /// Contours produced by repairing one self-intersecting contour share a group id; their outer
    /// contours become one part with several islands.
    pub group: Option<usize>,
}

/// An open cut chain that could not be closed.
#[derive(Clone, Debug, PartialEq)]
pub struct OpenChain {
    /// Edges in order.
    pub edges: Vec<Edge>,
    /// Layer of its first edge.
    pub layer: String,
}

/// A marking path (one source entity).
#[derive(Clone, Debug, PartialEq)]
pub struct Mark {
    /// Path.
    pub path: MarkPath,
    /// Layer.
    pub layer: String,
}

/// Result of stages 5–6.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Chained {
    /// Closed cut contours.
    pub contours: Vec<CutContour>,
    /// Open cut chains (gaps larger than the closing limit, or branches).
    pub open: Vec<OpenChain>,
    /// Closed contours removed because an identical contour exists at the same place (double-drawn).
    pub double_drawn: Vec<Contour>,
    /// Nodes where more than two edges meet (shared edges / branches).
    pub junctions: Vec<P2>,
    /// Marking paths.
    pub marks: Vec<Mark>,
    /// Texts.
    pub texts: Vec<(TextMark, String)>,
    /// Issues of these stages.
    pub issues: Vec<Issue>,
}

#[derive(Clone, Copy, Debug)]
struct ERec {
    e: Edge,
    a: usize,
    b: usize,
    item: usize,
}

/// Union–find.
struct Dsu(Vec<usize>);
impl Dsu {
    fn find(&mut self, x: usize) -> usize {
        let mut r = x;
        while self.0[r] != r {
            r = self.0[r];
        }
        let mut y = x;
        while self.0[y] != r {
            let n = self.0[y];
            self.0[y] = r;
            y = n;
        }
        r
    }
    fn union(&mut self, a: usize, b: usize) {
        let (ra, rb) = (self.find(a), self.find(b));
        if ra != rb {
            // keep the smaller index as root (deterministic representative)
            let (lo, hi) = if ra < rb { (ra, rb) } else { (rb, ra) };
            self.0[hi] = lo;
        }
    }
}

/// Clusters points closer than `tol` (transitively); returns the cluster id of every point and the
/// representative position of every cluster (its first point).
fn cluster(points: &[P2], tol: f64) -> (Vec<usize>, Vec<P2>) {
    let cell = tol.max(1e-9);
    let key = |p: P2| ((p.x / cell).floor() as i64, (p.y / cell).floor() as i64);
    let mut grid: HashMap<(i64, i64), Vec<usize>> = HashMap::new();
    let mut dsu = Dsu((0..points.len()).collect());
    for (i, &p) in points.iter().enumerate() {
        let (kx, ky) = key(p);
        for dx in -1..=1 {
            for dy in -1..=1 {
                if let Some(v) = grid.get(&(kx.wrapping_add(dx), ky.wrapping_add(dy))) {
                    for &j in v {
                        if points[j].dist(p) <= tol {
                            dsu.union(i, j);
                        }
                    }
                }
            }
        }
        grid.entry((kx, ky)).or_default().push(i);
    }
    let mut id_of_root: HashMap<usize, usize> = HashMap::new();
    let mut reps = Vec::new();
    let mut ids = Vec::with_capacity(points.len());
    for i in 0..points.len() {
        let r = dsu.find(i);
        let id = *id_of_root.entry(r).or_insert_with(|| {
            reps.push(points[r]);
            reps.len() - 1
        });
        ids.push(id);
    }
    (ids, reps)
}

/// Edge with its endpoints moved to `a` and `b` (arcs keep their bulge).
fn with_ends(e: &Edge, a: P2, b: P2) -> Edge {
    match *e {
        Edge::Line { .. } => Edge::line(a, b),
        Edge::Arc { .. } => {
            if e.start() == a && e.end() == b {
                *e
            } else {
                Edge::from_bulge(a, b, e.bulge())
            }
        }
    }
}

/// Canonical key of an edge for whole-contour comparison (quantized, direction-free).
fn edge_key(e: &Edge, q: f64) -> EdgeKey {
    let k = |v: f64| (v / q).round() as i64;
    let (s, t) = (e.start(), e.end());
    let (p, r) = if (k(s.x), k(s.y)) <= (k(t.x), k(t.y)) {
        (s, t)
    } else {
        (t, s)
    };
    let mid = e.point_at(0.5);
    [k(p.x), k(p.y), k(r.x), k(r.y), k(mid.x), k(mid.y)]
}

type EdgeKey = [i64; 6];

/// Stage 5 + 6 on the output of stages 1–4.
pub fn chain(flat: &Flat, opts: &ImportOptions) -> Chained {
    let tol = opts.join_tolerance_mm.max(0.0);
    let mut out = Chained::default();

    // Marks and texts pass through.
    for it in &flat.items {
        match (&it.geom, it.role) {
            (Geom::Path { edges, closed }, Role::Mark) => out.marks.push(Mark {
                path: MarkPath {
                    edges: edges.clone(),
                    closed: *closed,
                },
                layer: it.layer.clone(),
            }),
            (Geom::Text(t), _) => out.texts.push((t.clone(), it.layer.clone())),
            _ => {}
        }
    }

    // Cut items.
    let cut: Vec<(usize, &Vec<Edge>, bool)> = flat
        .items
        .iter()
        .enumerate()
        .filter_map(|(i, it)| match (&it.geom, it.role) {
            (Geom::Path { edges, closed }, Role::Cut) => Some((i, edges, *closed)),
            _ => None,
        })
        .collect();

    // --- 5a. Double-drawn closed contours (whole entity copies) ---
    let q = tol.max(1e-6);
    let mut seen: HashMap<Vec<EdgeKey>, usize> = HashMap::new();
    let mut skip_item = vec![false; flat.items.len()];
    for &(i, edges, closed) in &cut {
        if !closed {
            continue;
        }
        let mut key: Vec<_> = edges.iter().map(|e| edge_key(e, q)).collect();
        key.sort_unstable();
        match seen.entry(key) {
            std::collections::hash_map::Entry::Occupied(_) => {
                skip_item[i] = true;
                out.double_drawn.push(Contour::new(edges.clone()));
            }
            std::collections::hash_map::Entry::Vacant(v) => {
                v.insert(i);
            }
        }
    }

    // --- 5b. Snap endpoints ---
    let mut recs: Vec<(Edge, usize)> = Vec::new();
    for &(i, edges, _) in &cut {
        if skip_item[i] {
            continue;
        }
        recs.extend(edges.iter().map(|&e| (e, i)));
    }
    let mut pts = Vec::with_capacity(recs.len() * 2);
    for (e, _) in &recs {
        pts.push(e.start());
        pts.push(e.end());
    }
    let (ids, nodes) = cluster(&pts, tol);
    let mut edges: Vec<ERec> = recs
        .iter()
        .enumerate()
        .map(|(k, &(e, item))| {
            let (a, b) = (ids[2 * k], ids[2 * k + 1]);
            ERec {
                e: with_ends(&e, nodes[a], nodes[b]),
                a,
                b,
                item,
            }
        })
        .collect();

    // --- 5c. Zero-length edges ---
    let mut item_edges: HashMap<usize, usize> = HashMap::new();
    for r in &edges {
        *item_edges.entry(r.item).or_insert(0) += 1;
    }
    let mut removed_per_item: HashMap<usize, usize> = HashMap::new();
    let mut zero_at = None;
    edges.retain(|r| {
        let zero = r.a == r.b && r.e.length() <= tol.max(1e-9) * 2.0 + 1e-12;
        let zero = zero || r.e.length() == 0.0;
        if zero {
            *removed_per_item.entry(r.item).or_insert(0) += 1;
            zero_at.get_or_insert(r.e.start());
        }
        !zero
    });
    let zero_entities = removed_per_item
        .iter()
        .filter(|(item, n)| item_edges.get(item) == Some(n))
        .count();
    if zero_entities > 0 {
        let mut i = Issue::new(IssueCode::Imp005)
            .arg("count", zero_entities)
            .fixed();
        if let Some(p) = zero_at {
            i = i.at(Location::Point(p));
        }
        out.issues.push(i);
    }

    // --- 5d. Duplicate and overlapping edges ---
    let (merged, n_overlap, overlap_at) = merge_overlaps(edges, &nodes, tol);
    let edges = merged;
    // Double-drawn closed contours are reported as IMP020 once parts are known (stage 13); here only
    // edge-level duplicates count.
    if n_overlap > 0 {
        let mut i = Issue::new(IssueCode::Imp004)
            .arg("count", n_overlap)
            .fixed();
        if let Some(p) = overlap_at {
            i = i.at(Location::Point(p));
        }
        out.issues.push(i);
    }

    // --- 6. Chain ---
    let mut edges = edges;
    let (mut contours, mut open) = walk(&edges, nodes.len());

    // Gap closing between open ends (pairs within gap_close_max, nearest first).
    let mut reported = vec![false; nodes.len()];
    let mut gap_issues: Vec<Issue> = Vec::new();
    if !open.is_empty() {
        let ends = open_ends(&edges, nodes.len());
        let maxd = opts.gap_close_max_mm.max(0.0);
        let cell = maxd.max(1e-9);
        let key = |p: P2| ((p.x / cell).floor() as i64, (p.y / cell).floor() as i64);
        let mut grid: HashMap<(i64, i64), Vec<usize>> = HashMap::new();
        for &a in &ends {
            grid.entry(key(nodes[a])).or_default().push(a);
        }
        let mut pairs: Vec<(f64, usize, usize)> = Vec::new();
        for &a in &ends {
            let (kx, ky) = key(nodes[a]);
            for dx in -1..=1 {
                for dy in -1..=1 {
                    for &b in grid
                        .get(&(kx.wrapping_add(dx), ky.wrapping_add(dy)))
                        .map_or(&[][..], Vec::as_slice)
                    {
                        let d = nodes[a].dist(nodes[b]);
                        if b > a && d <= maxd {
                            pairs.push((d, a, b));
                        }
                    }
                }
            }
        }
        pairs.sort_by(|p, q| p.0.total_cmp(&q.0).then(p.1.cmp(&q.1)).then(p.2.cmp(&q.2)));
        let fix = opts.auto_fix == Mode::Auto;
        let mut closed_any = false;
        for &(d, a, b) in &pairs {
            if reported[a] || reported[b] {
                continue;
            }
            reported[a] = true;
            reported[b] = true;
            let mid = (nodes[a] + nodes[b]).scale(0.5);
            let issue = Issue::new(IssueCode::Imp003)
                .arg("gap", format!("{d:.3}"))
                .at(Location::Point(mid));
            if fix {
                let item = edges
                    .iter()
                    .find(|r| r.a == a || r.b == a)
                    .map_or(0, |r| r.item);
                edges.push(ERec {
                    e: Edge::line(nodes[a], nodes[b]),
                    a,
                    b,
                    item,
                });
                closed_any = true;
                gap_issues.push(issue.fixed().severity(Severity::Info));
            } else {
                gap_issues.push(issue.severity(Severity::Warning));
            }
        }
        if closed_any {
            let r = walk(&edges, nodes.len());
            contours = r.0;
            open = r.1;
        }
    }
    // Open chains that are still open: one warning each, with the distance between their two ends.
    let mut deg = vec![0usize; nodes.len()];
    for r in &edges {
        deg[r.a] += 1;
        deg[r.b] += 1;
    }
    for (es, _, a, b) in &open {
        if (deg[*a] != 1 && deg[*b] != 1) || reported[*a] || reported[*b] {
            continue; // between junctions: shared edges / branches (IMP007)
        }
        reported[*a] = true;
        reported[*b] = true;
        let (pa, pb) = (
            es.first().map_or(nodes[*a], Edge::start),
            es.last().map_or(nodes[*b], Edge::end),
        );
        gap_issues.push(
            Issue::new(IssueCode::Imp003)
                .arg("gap", format!("{:.3}", pa.dist(pb)))
                .severity(Severity::Warning)
                .at(Location::Point(pa)),
        );
    }
    const MAX_GAP_ISSUES: usize = 50;
    if gap_issues.len() > MAX_GAP_ISSUES {
        let rest = gap_issues.len() - MAX_GAP_ISSUES;
        let worst = gap_issues[MAX_GAP_ISSUES..]
            .iter()
            .map(|i| i.severity)
            .max()
            .unwrap_or(Severity::Info);
        gap_issues.truncate(MAX_GAP_ISSUES);
        gap_issues.push(
            Issue::new(IssueCode::Imp003)
                .arg("gap", "…")
                .arg("more", rest)
                .severity(worst),
        );
    }
    out.issues.extend(gap_issues);

    // Junctions (degree > 2).
    out.junctions = deg
        .iter()
        .enumerate()
        .filter(|(_, d)| **d > 2)
        .map(|(i, _)| nodes[i])
        .collect();
    if let Some(&p) = out.junctions.first() {
        out.issues.push(
            Issue::new(IssueCode::Imp007)
                .arg("count", out.junctions.len())
                .at(Location::Point(p)),
        );
    }

    let src_of = |item: usize| {
        flat.items.get(item).map_or_else(
            || {
                (
                    String::new(),
                    Source {
                        pos: 0,
                        kind: String::new(),
                    },
                )
            },
            |it| (it.layer.clone(), it.src.clone()),
        )
    };
    for (es, item) in contours {
        let (layer, src) = src_of(item);
        out.contours.push(CutContour {
            contour: Contour::new(es),
            layer,
            src,
            group: None,
        });
    }
    for (es, item, _, _) in open {
        let (layer, _) = src_of(item);
        out.open.push(OpenChain { edges: es, layer });
    }
    out
}

/// Nodes of degree 1.
fn open_ends(edges: &[ERec], n_nodes: usize) -> Vec<usize> {
    let mut deg = vec![0usize; n_nodes];
    for r in edges {
        deg[r.a] += 1;
        deg[r.b] += 1;
    }
    (0..n_nodes).filter(|&i| deg[i] == 1).collect()
}

type Chains = Vec<(Vec<Edge>, usize)>;
type OpenChains = Vec<(Vec<Edge>, usize, usize, usize)>;

/// Walks the edge graph: closed contours (cycles through degree-2 nodes, or chains that return to their
/// start) and open chains (between nodes of degree ≠ 2).
fn walk(edges: &[ERec], n_nodes: usize) -> (Chains, OpenChains) {
    let mut adj: Vec<Vec<usize>> = vec![Vec::new(); n_nodes];
    for (k, r) in edges.iter().enumerate() {
        adj[r.a].push(k);
        if r.b != r.a {
            adj[r.b].push(k);
        } else {
            adj[r.a].push(k);
        }
    }
    let deg: Vec<usize> = adj.iter().map(Vec::len).collect();
    let mut used = vec![false; edges.len()];
    let mut closed = Vec::new();
    let mut open = Vec::new();

    // Follows edges from `start` via edge `k`; returns oriented edges and the end node.
    let follow = |start: usize, k0: usize, used: &mut Vec<bool>| -> (Vec<Edge>, usize) {
        let mut chain = Vec::new();
        let mut node = start;
        let mut k = k0;
        loop {
            used[k] = true;
            let r = &edges[k];
            let (e, next) = if r.a == node {
                (r.e, r.b)
            } else {
                (r.e.reversed(), r.a)
            };
            chain.push(e);
            node = next;
            if deg[node] != 2 || node == start {
                break;
            }
            match adj[node].iter().find(|&&j| !used[j]) {
                Some(&j) => k = j,
                None => break,
            }
        }
        (chain, node)
    };

    // Chains starting at nodes of degree ≠ 2.
    for s in 0..n_nodes {
        if deg[s] == 2 {
            continue;
        }
        for &k in &adj[s] {
            if used[k] {
                continue;
            }
            let (chain, end) = follow(s, k, &mut used);
            let item = edges[k].item;
            if end == s && chain.len() >= 2 {
                closed.push((chain, item));
            } else {
                open.push((chain, item, s, end));
            }
        }
    }
    // Remaining edges form pure cycles.
    for k in 0..edges.len() {
        if used[k] {
            continue;
        }
        let s = edges[k].a;
        let (chain, end) = follow(s, k, &mut used);
        let item = edges[k].item;
        if end == s {
            closed.push((chain, item));
        } else {
            open.push((chain, item, s, end));
        }
    }
    (closed, open)
}

/// Removes duplicate and overlapping collinear lines and coincident arcs. Returns the new edge list, the
/// number of redundant edges, and the first place where one was found.
fn merge_overlaps(edges: Vec<ERec>, nodes: &[P2], tol: f64) -> (Vec<ERec>, usize, Option<P2>) {
    let mut lines: Vec<(f64, f64, usize)> = Vec::new(); // (theta, rho, index)
    let mut arcs: Vec<usize> = Vec::new();
    for (k, r) in edges.iter().enumerate() {
        match r.e {
            Edge::Line { a, b } => {
                let mut d = b - a;
                let l = d.len();
                if l == 0.0 {
                    continue;
                }
                d = d.scale(1.0 / l);
                if d.x < 0.0 || (d.x == 0.0 && d.y < 0.0) {
                    d = d.scale(-1.0);
                }
                let theta = d.y.atan2(d.x);
                let rho = d.cross(a);
                lines.push((theta, rho, k));
            }
            Edge::Arc { .. } => arcs.push(k),
        }
    }
    let mut drop = vec![false; edges.len()];
    let mut added: Vec<ERec> = Vec::new();
    let mut count = 0usize;
    let mut first_at = None;

    // ---- lines ----
    lines.sort_by(|x, y| x.0.total_cmp(&y.0).then(x.1.total_cmp(&y.1)));
    let ang_tol = 1e-7;
    let mut i = 0;
    while i < lines.len() {
        let mut j = i + 1;
        while j < lines.len() && lines[j].0 - lines[j - 1].0 <= ang_tol {
            j += 1;
        }
        // theta cluster [i, j): sort by rho, cluster by rho
        let mut grp: Vec<(f64, f64, usize)> = lines[i..j].to_vec();
        grp.sort_by(|x, y| x.1.total_cmp(&y.1));
        let mut a = 0;
        while a < grp.len() {
            let mut b = a + 1;
            while b < grp.len() && grp[b].1 - grp[b - 1].1 <= tol.max(1e-9) {
                b += 1;
            }
            if b - a >= 2 {
                let idx: Vec<usize> = grp[a..b].iter().map(|g| g.2).collect();
                let (n, at, new) = merge_collinear(&edges, &idx, nodes, tol);
                if n > 0 {
                    count += n;
                    first_at = first_at.or(at);
                    for &k in &idx {
                        drop[k] = true;
                    }
                    added.extend(new);
                }
            }
            a = b;
        }
        i = j;
    }

    // ---- arcs ----
    arcs.sort_by(|&x, &y| {
        let (Edge::Arc { r: rx, .. }, Edge::Arc { r: ry, .. }) = (edges[x].e, edges[y].e) else {
            return std::cmp::Ordering::Equal;
        };
        rx.total_cmp(&ry)
    });
    let radius = |k: usize| match edges[k].e {
        Edge::Arc { r, .. } => r,
        Edge::Line { .. } => 0.0,
    };
    let centre = |k: usize| match edges[k].e {
        Edge::Arc { c, .. } => c,
        Edge::Line { a, .. } => a,
    };
    let mut i = 0;
    while i < arcs.len() {
        let mut j = i + 1;
        while j < arcs.len() && radius(arcs[j]) - radius(arcs[j - 1]) <= tol.max(1e-9) {
            j += 1;
        }
        // same radius band; group by centre
        let band: Vec<usize> = arcs[i..j].to_vec();
        let mut taken = vec![false; band.len()];
        for x in 0..band.len() {
            if taken[x] {
                continue;
            }
            let mut grp = vec![band[x]];
            taken[x] = true;
            for y in x + 1..band.len() {
                if !taken[y] && centre(band[y]).dist(centre(band[x])) <= tol.max(1e-9) {
                    taken[y] = true;
                    grp.push(band[y]);
                }
            }
            if grp.len() >= 2 {
                let (n, at, new) = merge_coincident_arcs(&edges, &grp, nodes, tol);
                if n > 0 {
                    count += n;
                    first_at = first_at.or(at);
                    for &k in &grp {
                        drop[k] = true;
                    }
                    added.extend(new);
                }
            }
        }
        i = j;
    }

    let mut out: Vec<ERec> = edges
        .into_iter()
        .zip(drop)
        .filter_map(|(r, d)| (!d).then_some(r))
        .collect();
    out.extend(added);
    (out, count, first_at)
}

/// Merges a group of collinear lines. Returns (redundant count, location, replacement edges); count 0
/// means nothing overlapped and the group is left as is.
fn merge_collinear(
    edges: &[ERec],
    idx: &[usize],
    nodes: &[P2],
    tol: f64,
) -> (usize, Option<P2>, Vec<ERec>) {
    let r0 = &edges[idx[0]];
    let (o, d) = match r0.e {
        Edge::Line { a, b } => {
            let v = b - a;
            (a, v.scale(1.0 / v.len()))
        }
        Edge::Arc { .. } => return (0, None, Vec::new()),
    };
    let t = |p: P2| d.dot(p - o);
    // intervals with node ids
    let mut iv: Vec<(f64, f64, usize, usize, usize)> = idx
        .iter()
        .map(|&k| {
            let r = &edges[k];
            let (ta, tb) = (t(nodes[r.a]), t(nodes[r.b]));
            if ta <= tb {
                (ta, tb, r.a, r.b, r.item)
            } else {
                (tb, ta, r.b, r.a, r.item)
            }
        })
        .collect();
    iv.sort_by(|x, y| x.0.total_cmp(&y.0).then(x.1.total_cmp(&y.1)));
    // overlap detection
    let mut redundant = 0;
    let mut at = None;
    let mut end = f64::NEG_INFINITY;
    for &(s, e, ..) in &iv {
        if s < end - tol {
            redundant += 1;
            at.get_or_insert(o + d.scale(s.max(0.0).min(e)));
        }
        end = end.max(e);
    }
    if redundant == 0 {
        return (0, None, Vec::new());
    }
    // union intervals, split at every endpoint inside
    let mut out = Vec::new();
    let mut k = 0;
    while k < iv.len() {
        let mut e = iv[k].1;
        let mut m = k + 1;
        while m < iv.len() && iv[m].0 < e - tol {
            e = e.max(iv[m].1);
            m += 1;
        }
        let mut bp: Vec<(f64, usize)> = Vec::new();
        for &(s, ee, na, nb, _) in &iv[k..m] {
            bp.push((s, na));
            bp.push((ee, nb));
        }
        bp.sort_by(|x, y| x.0.total_cmp(&y.0).then(x.1.cmp(&y.1)));
        bp.dedup_by(|x, y| x.1 == y.1);
        let item = iv[k].4;
        for w in bp.windows(2) {
            let (na, nb) = (w[0].1, w[1].1);
            if na != nb && nodes[na].dist(nodes[nb]) > 0.0 {
                out.push(ERec {
                    e: Edge::line(nodes[na], nodes[nb]),
                    a: na,
                    b: nb,
                    item,
                });
            }
        }
        k = m;
    }
    (redundant, at, out)
}

/// Merges arcs of the same circle. Returns (redundant count, location, replacement edges).
fn merge_coincident_arcs(
    edges: &[ERec],
    idx: &[usize],
    nodes: &[P2],
    tol: f64,
) -> (usize, Option<P2>, Vec<ERec>) {
    let Edge::Arc { c, r, .. } = edges[idx[0]].e else {
        return (0, None, Vec::new());
    };
    let ang = |p: P2| norm_angle((p.y - c.y).atan2(p.x - c.x));
    // CCW intervals [s, s + len) with node ids at both ends
    let iv: Vec<(f64, f64, usize, usize, usize)> = idx
        .iter()
        .map(|&k| {
            let rec = &edges[k];
            let Edge::Arc { sweep, .. } = rec.e else {
                return (0.0, 0.0, rec.a, rec.b, rec.item);
            };
            if sweep >= 0.0 {
                (ang(nodes[rec.a]), sweep, rec.a, rec.b, rec.item)
            } else {
                (ang(nodes[rec.b]), -sweep, rec.b, rec.a, rec.item)
            }
        })
        .collect();
    let ang_tol = if r > 0.0 { tol / r } else { 0.0 };
    // overlap test: pairwise on the circle
    let overlap = |a: &(f64, f64, usize, usize, usize), b: &(f64, f64, usize, usize, usize)| {
        let d = norm_angle(b.0 - a.0);
        let ov1 = (a.1 - d).min(b.1); // b starts inside a
        let d2 = norm_angle(a.0 - b.0);
        let ov2 = (b.1 - d2).min(a.1); // a starts inside b
        ov1.max(ov2) > ang_tol
    };
    let mut redundant = 0;
    let mut at = None;
    for x in 0..iv.len() {
        if (0..x).any(|y| overlap(&iv[y], &iv[x])) {
            redundant += 1;
            at.get_or_insert(nodes[iv[x].2]);
        }
    }
    if redundant == 0 {
        return (0, None, Vec::new());
    }
    // Coverage on [0, 2π): mark covered sub-intervals between all breakpoints.
    let mut bp: Vec<(f64, usize)> = Vec::new();
    for &(s, len, na, nb, _) in &iv {
        bp.push((s, na));
        bp.push((norm_angle(s + len), nb));
    }
    bp.sort_by(|x, y| x.0.total_cmp(&y.0).then(x.1.cmp(&y.1)));
    bp.dedup_by(|x, y| x.1 == y.1 || (x.0 - y.0).abs() < 1e-12);
    let covered = |a0: f64, a1: f64| {
        // midpoint of [a0, a1) CCW lies inside some interval
        let span = norm_angle(a1 - a0);
        let span = if span == 0.0 { TAU } else { span };
        let m = norm_angle(a0 + span / 2.0);
        iv.iter().any(|&(s, len, ..)| norm_angle(m - s) < len)
    };
    let item = iv[0].4;
    let mut out = Vec::new();
    let n = bp.len();
    for k in 0..n {
        let (a0, na) = bp[k];
        let (a1, nb) = bp[(k + 1) % n];
        if !covered(a0, a1) {
            continue;
        }
        let mut sweep = norm_angle(a1 - a0);
        if sweep == 0.0 {
            sweep = TAU;
        }
        if na == nb {
            continue; // cannot happen: full circles always have two nodes
        }
        out.push(ERec {
            e: Edge::from_bulge(nodes[na], nodes[nb], (sweep / 4.0).tan()),
            a: na,
            b: nb,
            item,
        });
    }
    (redundant, at, out)
}
