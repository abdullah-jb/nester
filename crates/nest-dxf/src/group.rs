//! Stage 13 (PLAN §7.3): identical parts → one part with a quantity and a transform per instance; mirror
//! images linked as pairs (never merged); rotational and mirror symmetry of every resulting part.

use crate::import::{ImportedPart, Question};
use crate::options::{ImportOptions, Mode};
use nest_geom::shape::Shape;
use nest_geom::{Affine2, PartGeometry};
use std::collections::BTreeMap;

/// Marking must agree too: two parts with different engraving are different parts.
fn same_marking(a: &PartGeometry, b: &PartGeometry) -> bool {
    fn texts(g: &PartGeometry) -> Vec<&str> {
        let mut t: Vec<&str> = g.texts.iter().map(|t| t.text.as_str()).collect();
        t.sort_unstable();
        t
    }
    let mark_len = |g: &PartGeometry| -> f64 {
        g.marks
            .iter()
            .flat_map(|m| m.edges.iter())
            .map(|e| e.length())
            .sum()
    };
    a.marks.len() == b.marks.len()
        && (mark_len(a) - mark_len(b)).abs() <= 0.01 * mark_len(a).max(1.0)
        && texts(a) == texts(b)
}

/// Area bucket (1 mm²) used to find candidates quickly; neighbours within the slack are also searched.
fn bucket(s: &Shape) -> i64 {
    s.net_area.round() as i64
}

fn slack(s: &Shape, tol: f64) -> i64 {
    // `as i64` saturates; absurd coordinates (damaged files) must not overflow here.
    ((tol * 2.0 * s.perimeter + 1.0 + 1e-3 * s.net_area).ceil() as i64).saturating_add(1)
}

/// Groups identical parts per `import.dedupe_in_file`, links mirror pairs, computes symmetry.
pub fn group_parts(
    parts: Vec<ImportedPart>,
    opts: &ImportOptions,
    questions: &mut Vec<Question>,
) -> Vec<ImportedPart> {
    let tol = opts.match_tolerance_mm;
    let mut out: Vec<ImportedPart> = Vec::with_capacity(parts.len());
    let mut shapes: Vec<Shape> = Vec::with_capacity(parts.len());
    let mut by_area: BTreeMap<i64, Vec<usize>> = BTreeMap::new();
    let mut merged_any = false;
    for p in parts {
        let s = Shape::new(&p.geometry);
        if opts.dedupe_in_file != Mode::Off {
            let (b, d) = (bucket(&s), slack(&s, tol));
            let mut cands: Vec<usize> = by_area
                .range(b.saturating_sub(d)..=b.saturating_add(d))
                .flat_map(|(_, v)| v.iter().copied())
                .filter(|&r| same_marking(&out[r].geometry, &p.geometry))
                .collect();
            cands.sort_unstable();
            let hit = cands
                .into_iter()
                .find_map(|r| shapes[r].match_transform(&s, tol, false).map(|t| (r, t)));
            if let Some((r, t)) = hit {
                // `t` maps the representative onto this part; this part's instances map it further.
                let rep = &mut out[r];
                rep.instances
                    .extend(p.instances.iter().map(|i| i.then_after(&t)));
                rep.quantity = rep.instances.len() as u32;
                rep.candidates.extend(p.candidates.iter().copied());
                merged_any = true;
                continue;
            }
        }
        by_area.entry(bucket(&s)).or_default().push(out.len());
        shapes.push(s);
        out.push(p);
    }
    if merged_any && opts.dedupe_in_file == Mode::Ask {
        questions.push(Question::DedupeInFile);
    }

    // Canonical orientation and symmetry.
    for (p, s) in out.iter_mut().zip(&shapes) {
        if opts.auto_orient_split {
            orient_upright(p, s);
        }
        p.symmetry = s.rotational_symmetry(tol);
        p.mirror_symmetric = s.mirror_symmetric(tol);
    }

    // Mirror pairs (separate parts, linked both ways). A mirror-symmetric part is its own mirror image:
    // it is never linked (with `dedupe_in_file = Off` its copies would otherwise pair up).
    for i in 0..out.len() {
        if out[i].mirror_of.is_some() || out[i].mirror_symmetric {
            continue;
        }
        let (b, d) = (bucket(&shapes[i]), slack(&shapes[i], tol));
        let mut cands: Vec<usize> = by_area
            .range(b.saturating_sub(d)..=b.saturating_add(d))
            .flat_map(|(_, v)| v.iter().copied())
            .filter(|&j| j > i && out[j].mirror_of.is_none() && !out[j].mirror_symmetric)
            .collect();
        cands.sort_unstable();
        let mirrored = shapes[i].mirrored();
        if let Some(j) = cands
            .into_iter()
            .find(|&j| mirrored.match_rotation(&shapes[j], tol).is_some())
        {
            out[i].mirror_of = Some(j);
            out[j].mirror_of = Some(i);
        }
    }
    out
}

/// Rotates the representative geometry so its minimum-area rectangle is axis-aligned (about the centroid);
/// instance transforms are corrected so every instance stays where it was in the drawing.
fn orient_upright(p: &mut ImportedPart, s: &Shape) {
    let a = s.rect_angle();
    if a.abs() < 1e-12 {
        return;
    }
    let c = s.centroid;
    let r = Affine2::translate(c.x, c.y)
        .then_after(&Affine2::rotate_deg(-a.to_degrees()))
        .then_after(&Affine2::translate(-c.x, -c.y));
    let (Some(g), Some(inv)) = (p.geometry.transform(&r), r.inverse()) else {
        return;
    };
    p.geometry = g;
    for t in &mut p.instances {
        *t = t.then_after(&inv);
    }
}
