//! Synthetic scene for the T0.6 prototype: sheets with many small parts.

use iced::{Point, Size, Vector};

/// A part type: a star-shaped polygon (mm, centred on the origin) and its fan triangulation.
pub struct PartType {
    pub outline: Vec<[f32; 2]>,
    pub radius: f32,
    pub color: [f32; 4],
}

/// One placed part (or a sheet when `kind == SHEET`).
#[derive(Clone, Copy)]
pub struct Placement {
    pub kind: u32,
    pub pos: [f32; 2],
    pub angle: f32,
    pub scale: [f32; 2],
}

/// Placement kind used for sheet rectangles (unit square scaled to the sheet size).
pub const SHEET: u32 = u32::MAX;

pub struct Scene {
    pub types: Vec<PartType>,
    /// Sheets first, then parts sorted by type (the GPU draws one instance range per type).
    pub sheets: Vec<Placement>,
    pub parts: Vec<Placement>,
    pub bounds: (f32, f32, f32, f32),
}

/// Okabe–Ito based palette (colour-blind safe), PLAN §11.9.
const PALETTE: [[f32; 3]; 8] = [
    [0.902, 0.624, 0.0],
    [0.337, 0.706, 0.914],
    [0.0, 0.620, 0.451],
    [0.941, 0.894, 0.259],
    [0.0, 0.447, 0.698],
    [0.835, 0.369, 0.0],
    [0.800, 0.475, 0.655],
    [0.6, 0.6, 0.6],
];

struct Rng(u64);
impl Rng {
    fn f(&mut self) -> f32 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        ((z ^ (z >> 31)) >> 40) as f32 / (1u64 << 24) as f32
    }
}

impl Scene {
    /// `n_parts` parts on sheets of 3000 × 1500 mm (2,000 parts per sheet).
    pub fn generate(n_parts: usize) -> Self {
        let mut rng = Rng(7);
        let types: Vec<PartType> = (0..20)
            .map(|k| {
                let n = 5 + (rng.f() * 20.0) as usize;
                let r = 10.0 + rng.f() * 8.0;
                let outline = (0..n)
                    .map(|i| {
                        let a = std::f32::consts::TAU * i as f32 / n as f32;
                        let rr = r * (0.55 + 0.45 * rng.f());
                        [rr * a.cos(), rr * a.sin()]
                    })
                    .collect();
                let c = PALETTE[k % PALETTE.len()];
                PartType {
                    outline,
                    radius: r,
                    color: [c[0], c[1], c[2], 0.85],
                }
            })
            .collect();
        let per_sheet = 2000;
        let (sw, sh) = (3000.0f32, 1500.0f32);
        let (cols, rows) = (50usize, 40usize);
        let n_sheets = n_parts.div_ceil(per_sheet);
        let sheets: Vec<Placement> = (0..n_sheets)
            .map(|s| Placement {
                kind: SHEET,
                pos: [s as f32 * (sw + 200.0), 0.0],
                angle: 0.0,
                scale: [sw, sh],
            })
            .collect();
        let mut parts = Vec::with_capacity(n_parts);
        for i in 0..n_parts {
            let (s, k) = (i / per_sheet, i % per_sheet);
            let (c, r) = (k % cols, k / cols % rows);
            let x = s as f32 * (sw + 200.0) + (c as f32 + 0.5) * sw / cols as f32;
            let y = (r as f32 + 0.5) * sh / rows as f32;
            let kind = (rng.f() * types.len() as f32) as u32 % types.len() as u32;
            parts.push(Placement {
                kind,
                pos: [x, y],
                angle: rng.f() * std::f32::consts::TAU,
                scale: [1.0, 1.0],
            });
        }
        parts.sort_by_key(|p| p.kind);
        let bounds = (0.0, 0.0, n_sheets as f32 * (sw + 200.0) - 200.0, sh);
        Scene {
            types,
            sheets,
            parts,
            bounds,
        }
    }
}

/// Camera: world (mm, Y up) → screen (logical px, Y down).
#[derive(Clone, Copy, Debug)]
pub struct View {
    pub center: [f32; 2],
    /// Pixels per millimetre.
    pub zoom: f32,
}

impl View {
    pub fn fit(bounds: (f32, f32, f32, f32), size: Size) -> Self {
        let (w, h) = (bounds.2 - bounds.0, bounds.3 - bounds.1);
        let zoom = (size.width / w).min(size.height / h) * 0.95;
        View {
            center: [(bounds.0 + bounds.2) / 2.0, (bounds.1 + bounds.3) / 2.0],
            zoom: zoom.max(1e-4),
        }
    }
    pub fn to_screen(self, p: [f32; 2], size: Size) -> Point {
        Point::new(
            (p[0] - self.center[0]) * self.zoom + size.width / 2.0,
            size.height / 2.0 - (p[1] - self.center[1]) * self.zoom,
        )
    }
    pub fn pan(&mut self, d: Vector) {
        self.center[0] -= d.x / self.zoom;
        self.center[1] += d.y / self.zoom;
    }
    /// Zoom by `factor` keeping the world point under `anchor` (screen px) fixed.
    pub fn zoom_at(&mut self, factor: f32, anchor: Point, size: Size) {
        let wx = self.center[0] + (anchor.x - size.width / 2.0) / self.zoom;
        let wy = self.center[1] - (anchor.y - size.height / 2.0) / self.zoom;
        self.zoom = (self.zoom * factor).clamp(1e-4, 1e3);
        self.center[0] = wx - (anchor.x - size.width / 2.0) / self.zoom;
        self.center[1] = wy + (anchor.y - size.height / 2.0) / self.zoom;
    }
}
