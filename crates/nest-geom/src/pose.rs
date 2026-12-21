//! Pose and affine transform (PLAN G4, G5).

use crate::UM_PER_MM;
use crate::int::{IP, MilliDeg, Um};
use crate::orig::P2;

/// Normalizes an angle in millidegrees to `[0, 360000)` (G4).
pub fn norm_mdeg(a: i64) -> MilliDeg {
    a.rem_euclid(360_000) as MilliDeg
}

/// Placement of a part instance: translation in µm, rotation in millidegrees, optional mirror.
///
/// The transform order is fixed (G5): mirror (x → −x) → rotate → translate. The local origin of a part is
/// the area centroid of its outline(s).
#[derive(
    Clone, Copy, Debug, PartialEq, Eq, Hash, Default, serde::Serialize, serde::Deserialize,
)]
pub struct Pose {
    /// Translation x in µm.
    pub x: Um,
    /// Translation y in µm.
    pub y: Um,
    /// Rotation in millidegrees, `[0, 360000)`.
    pub rot: MilliDeg,
    /// Mirror across the local Y axis (x → −x) before rotation.
    pub mirror: bool,
}

impl Pose {
    /// Creates a pose, normalizing the angle.
    pub fn new(x: Um, y: Um, rot: i64, mirror: bool) -> Self {
        Pose {
            x,
            y,
            rot: norm_mdeg(rot),
            mirror,
        }
    }

    /// The affine transform of this pose, in millimetres.
    pub fn affine(&self) -> Affine2 {
        let r = f64::from(self.rot) / 1000.0;
        let (s, c) = r.to_radians().sin_cos();
        // Exact values for the four right angles avoid 1e-17 noise.
        let (s, c) = match self.rot {
            0 => (0.0, 1.0),
            90_000 => (1.0, 0.0),
            180_000 => (0.0, -1.0),
            270_000 => (-1.0, 0.0),
            _ => (s, c),
        };
        let m = if self.mirror { -1.0 } else { 1.0 };
        Affine2 {
            a: c * m,
            b: -s,
            c: s * m,
            d: c,
            tx: self.x as f64 / UM_PER_MM,
            ty: self.y as f64 / UM_PER_MM,
        }
    }
}

/// 2D affine transform `p' = [a b; c d] · p + t` (millimetres).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Affine2 {
    /// Row 0, column 0.
    pub a: f64,
    /// Row 0, column 1.
    pub b: f64,
    /// Row 1, column 0.
    pub c: f64,
    /// Row 1, column 1.
    pub d: f64,
    /// Translation x.
    pub tx: f64,
    /// Translation y.
    pub ty: f64,
}

impl Affine2 {
    /// Identity transform.
    pub const IDENTITY: Affine2 = Affine2 {
        a: 1.0,
        b: 0.0,
        c: 0.0,
        d: 1.0,
        tx: 0.0,
        ty: 0.0,
    };

    /// Translation only.
    pub fn translate(tx: f64, ty: f64) -> Self {
        Affine2 {
            tx,
            ty,
            ..Self::IDENTITY
        }
    }

    /// Rotation by `deg` degrees (CCW) about the origin.
    pub fn rotate_deg(deg: f64) -> Self {
        let (s, c) = deg.to_radians().sin_cos();
        Affine2 {
            a: c,
            b: -s,
            c: s,
            d: c,
            tx: 0.0,
            ty: 0.0,
        }
    }

    /// Non-uniform scale about the origin.
    pub fn scale(sx: f64, sy: f64) -> Self {
        Affine2 {
            a: sx,
            b: 0.0,
            c: 0.0,
            d: sy,
            tx: 0.0,
            ty: 0.0,
        }
    }

    /// Applies the transform to a point.
    pub fn apply(&self, p: P2) -> P2 {
        P2 {
            x: self.a * p.x + self.b * p.y + self.tx,
            y: self.c * p.x + self.d * p.y + self.ty,
        }
    }

    /// Applies only the linear part (for direction vectors).
    pub fn apply_vec(&self, p: P2) -> P2 {
        P2 {
            x: self.a * p.x + self.b * p.y,
            y: self.c * p.x + self.d * p.y,
        }
    }

    /// Applies the transform and rounds to integer micrometres (input in mm).
    pub fn apply_um(&self, p: P2) -> IP {
        let q = self.apply(p);
        IP::from_mm(q.x, q.y)
    }

    /// `self ∘ other`: first `other`, then `self`.
    pub fn then_after(&self, other: &Affine2) -> Affine2 {
        Affine2 {
            a: self.a * other.a + self.b * other.c,
            b: self.a * other.b + self.b * other.d,
            c: self.c * other.a + self.d * other.c,
            d: self.c * other.b + self.d * other.d,
            tx: self.a * other.tx + self.b * other.ty + self.tx,
            ty: self.c * other.tx + self.d * other.ty + self.ty,
        }
    }

    /// Determinant of the linear part.
    pub fn det(&self) -> f64 {
        self.a * self.d - self.b * self.c
    }

    /// True when the transform mirrors (negative determinant).
    pub fn is_mirror(&self) -> bool {
        self.det() < 0.0
    }

    /// Scale factors along x and y of the linear part (lengths of the column vectors).
    pub fn scale_factors(&self) -> (f64, f64) {
        (self.a.hypot(self.c), self.b.hypot(self.d))
    }

    /// True when the linear part is a similarity (uniform scale, no shear) within a relative tolerance.
    pub fn is_similarity(&self, rel_tol: f64) -> bool {
        let (sx, sy) = self.scale_factors();
        let dot = self.a * self.b + self.c * self.d;
        (sx - sy).abs() <= rel_tol * sx.max(sy) && dot.abs() <= rel_tol * sx * sy
    }

    /// Inverse transform, if the determinant is not zero.
    pub fn inverse(&self) -> Option<Affine2> {
        let det = self.det();
        if det.abs() < 1e-300 {
            return None;
        }
        let (a, b, c, d) = (self.d / det, -self.b / det, -self.c / det, self.a / det);
        Some(Affine2 {
            a,
            b,
            c,
            d,
            tx: -(a * self.tx + b * self.ty),
            ty: -(c * self.tx + d * self.ty),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    #[test]
    fn angles_normalize() {
        assert_eq!(norm_mdeg(-90_000), 270_000);
        assert_eq!(norm_mdeg(360_000), 0);
        assert_eq!(norm_mdeg(725_000), 5_000);
    }

    #[test]
    fn mirror_then_rotate_then_translate() {
        let p = Pose::new(10_000, 0, 90_000, true);
        let q = p.affine().apply(P2::new(1.0, 0.0));
        // mirror: (-1, 0); rotate 90°: (0, -1); translate by (10 mm, 0)
        assert!(
            (q.x - 10.0).abs() < 1e-12 && (q.y + 1.0).abs() < 1e-12,
            "{q:?}"
        );
        assert!(p.affine().is_mirror());
    }

    proptest! {
        #[test]
        fn inverse_round_trip(x in -10_000_000i64..10_000_000, y in -10_000_000i64..10_000_000, r in 0i64..360_000, m: bool,
                              px in -5000.0f64..5000.0, py in -5000.0f64..5000.0) {
            let t = Pose::new(x, y, r, m).affine();
            let inv = t.inverse().expect("invertible");
            let q = inv.apply(t.apply(P2::new(px, py)));
            prop_assert!((q.x - px).abs() < 1e-9 && (q.y - py).abs() < 1e-9);
        }

        #[test]
        fn rotation_by_full_turn_is_identity(r in 0i64..360_000, px in -5000.0f64..5000.0, py in -5000.0f64..5000.0) {
            let a = Pose::new(0, 0, r, false).affine();
            let b = Pose::new(0, 0, r + 360_000, false).affine();
            let (p, q) = (a.apply(P2::new(px, py)), b.apply(P2::new(px, py)));
            prop_assert!((p.x - q.x).abs() < 1e-12 && (p.y - q.y).abs() < 1e-12);
        }

        #[test]
        fn composition_matches_sequential(r1 in 0i64..360_000, r2 in 0i64..360_000, m1: bool, m2: bool,
                                          px in -100.0f64..100.0, py in -100.0f64..100.0) {
            let (a, b) = (Pose::new(5_000, -3_000, r1, m1).affine(), Pose::new(-7_000, 2_000, r2, m2).affine());
            let p = P2::new(px, py);
            let seq = a.apply(b.apply(p));
            let comp = a.then_after(&b).apply(p);
            prop_assert!((seq.x - comp.x).abs() < 1e-9 && (seq.y - comp.y).abs() < 1e-9);
        }
    }
}
