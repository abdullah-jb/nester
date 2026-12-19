//! CPU rendering of sheets and parts (PNG export, thumbnails), shared by CLI and app (PLAN §10.2, §11.3).
//!
//! Everything is drawn with `tiny-skia`: parts are filled with holes cut out (even-odd), outlined, marks
//! and texts are drawn as thin lines and boxes, and part IDs are drawn with a small stroke font
//! ([`font`]). Colours and sizes come from [`Style`]; the app passes values from its `theme` module, the CLI
//! uses [`Style::default`].

#![warn(missing_docs)]

pub mod font;

use nest_geom::orig::BBox;
use nest_geom::polygonize::{flatten, island_to_ipoly};
use nest_geom::surrogate::{PoleOptions, poles};
use nest_geom::{Affine2, P2, PartGeometry, UM_PER_MM};
use tiny_skia::{
    Color, FillRule, LineCap, LineJoin, Paint, PathBuilder, Pixmap, Stroke, Transform,
};

/// Crate version, for diagnostics.
pub const VERSION: &str = env!("CARGO_PKG_VERSION");

/// Rendering errors.
#[derive(Debug, thiserror::Error)]
pub enum RenderError {
    /// The image size is zero or too large.
    #[error("invalid image size {0} × {1}")]
    Size(u32, u32),
    /// PNG encoding failed.
    #[error("PNG encoding failed: {0}")]
    Png(String),
}

/// An RGBA colour.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Rgba(pub u8, pub u8, pub u8, pub u8);

impl Rgba {
    fn color(self) -> Color {
        Color::from_rgba8(self.0, self.1, self.2, self.3)
    }
    fn paint(self) -> Paint<'static> {
        let mut p = Paint::default();
        p.set_color(self.color());
        p.anti_alias = true;
        p
    }
}

/// Visual values (the app maps its theme tokens onto these).
#[derive(Clone, Debug, PartialEq)]
pub struct Style {
    /// Image background.
    pub background: Rgba,
    /// Sheet fill.
    pub sheet: Rgba,
    /// Sheet outline.
    pub sheet_edge: Rgba,
    /// Part fill.
    pub part: Rgba,
    /// Part outline (cut contours).
    pub part_edge: Rgba,
    /// Marking lines and text boxes.
    pub mark: Rgba,
    /// Part ID labels.
    pub label: Rgba,
    /// Outline width (px).
    pub edge_px: f32,
    /// Margin around the drawing (px).
    pub margin_px: f32,
    /// Smallest label height (px); smaller labels are not drawn.
    pub min_label_px: f64,
    /// Largest label height (px).
    pub max_label_px: f64,
}

impl Default for Style {
    fn default() -> Self {
        Style {
            background: Rgba(255, 255, 255, 255),
            sheet: Rgba(236, 238, 241, 255),
            sheet_edge: Rgba(120, 126, 134, 255),
            part: Rgba(84, 132, 196, 217),
            part_edge: Rgba(32, 58, 94, 255),
            mark: Rgba(30, 150, 80, 255),
            label: Rgba(20, 20, 20, 255),
            edge_px: 1.2,
            margin_px: 20.0,
            min_label_px: 7.0,
            max_label_px: 48.0,
        }
    }
}

/// One placed part.
#[derive(Clone, Debug, PartialEq)]
pub struct PlacedPart {
    /// Index into the scene's parts.
    pub part: usize,
    /// Part coordinates → sheet coordinates.
    pub transform: Affine2,
    /// Label (part ID) drawn at the part's widest inner point; empty = no label.
    pub label: String,
}

/// A sheet to draw (sheet coordinates in mm, origin bottom-left).
#[derive(Clone, Debug, PartialEq)]
pub struct SheetScene<'a> {
    /// Sheet width (mm); 0 = no sheet rectangle (the drawing's extents are used).
    pub width: f64,
    /// Sheet height (mm).
    pub height: f64,
    /// Parts (geometry in part coordinates).
    pub parts: &'a [PartGeometry],
    /// Placements.
    pub placed: &'a [PlacedPart],
}

/// Largest image side accepted (px).
pub const MAX_PX: u32 = 16_384;

/// World (mm) → pixel transform for a world box drawn into `w × h` px with a margin, y up.
fn fit(world: BBox, w: u32, h: u32, margin: f32) -> (f64, f64, f64, f64) {
    let m = f64::from(margin);
    let ww = world.width().max(1e-9);
    let wh = world.height().max(1e-9);
    let s = ((f64::from(w) - 2.0 * m) / ww).min((f64::from(h) - 2.0 * m) / wh);
    let s = s.max(1e-9);
    // centre the drawing
    let ox = (f64::from(w) - ww * s) / 2.0 - world.min.x * s;
    let oy = (f64::from(h) - wh * s) / 2.0 + world.max.y * s;
    (s, ox, oy, m)
}

struct Canvas {
    pm: Pixmap,
    s: f64,
    ox: f64,
    oy: f64,
}

impl Canvas {
    fn px(&self, p: P2) -> (f32, f32) {
        (
            (self.ox + p.x * self.s) as f32,
            (self.oy - p.y * self.s) as f32,
        )
    }
    /// Arc flattening tolerance in mm for ¼ px.
    fn tol(&self) -> f64 {
        (0.25 / self.s).max(1e-4)
    }
    fn add_ring(&self, pb: &mut PathBuilder, pts: &[P2]) {
        let mut it = pts.iter();
        if let Some(&p) = it.next() {
            let (x, y) = self.px(p);
            pb.move_to(x, y);
            for &q in it {
                let (x, y) = self.px(q);
                pb.line_to(x, y);
            }
            pb.close();
        }
    }
    fn add_open(&self, pb: &mut PathBuilder, pts: &[P2]) {
        let mut it = pts.iter();
        if let Some(&p) = it.next() {
            let (x, y) = self.px(p);
            pb.move_to(x, y);
            for &q in it {
                let (x, y) = self.px(q);
                pb.line_to(x, y);
            }
        }
    }
    fn stroke(&mut self, pb: PathBuilder, color: Rgba, width: f32) {
        if let Some(path) = pb.finish() {
            let st = Stroke {
                width,
                line_cap: LineCap::Round,
                line_join: LineJoin::Round,
                ..Stroke::default()
            };
            self.pm
                .stroke_path(&path, &color.paint(), &st, Transform::identity(), None);
        }
    }
    fn fill(&mut self, pb: PathBuilder, color: Rgba) {
        if let Some(path) = pb.finish() {
            self.pm.fill_path(
                &path,
                &color.paint(),
                FillRule::EvenOdd,
                Transform::identity(),
                None,
            );
        }
    }

    /// Draws a part already transformed to world coordinates.
    fn part(&mut self, g: &PartGeometry, style: &Style) {
        let tol = self.tol();
        let mut fill = PathBuilder::new();
        let mut edge = PathBuilder::new();
        for isl in &g.islands {
            for c in std::iter::once(&isl.outer).chain(&isl.holes) {
                let pts = flatten(&c.edges, tol, true);
                self.add_ring(&mut fill, &pts);
                self.add_ring(&mut edge, &pts);
            }
        }
        self.fill(fill, style.part);
        self.stroke(edge, style.part_edge, style.edge_px);
        let mut marks = PathBuilder::new();
        for m in &g.marks {
            let pts = flatten(&m.edges, tol, m.closed);
            if m.closed {
                self.add_ring(&mut marks, &pts);
            } else {
                self.add_open(&mut marks, &pts);
            }
        }
        // texts: a thin box along the baseline (glyphs need a real font; the CAD file has the text)
        for t in &g.texts {
            let w = t.height * 0.7 * t.text.chars().count().max(1) as f64;
            let r = t.rot_deg.to_radians();
            let (u, v) = (
                P2::polar(P2::new(0.0, 0.0), 1.0, r),
                P2::polar(P2::new(0.0, 0.0), 1.0, r + std::f64::consts::FRAC_PI_2),
            );
            let p0 = t.pos;
            let pts = [
                p0,
                p0 + u.scale(w),
                p0 + u.scale(w) + v.scale(t.height),
                p0 + v.scale(t.height),
            ];
            self.add_ring(&mut marks, &pts);
        }
        self.stroke(marks, style.mark, (style.edge_px * 0.8).max(0.5));
    }

    /// Draws a label centred at `c` (world) with height `h_px`.
    fn label(&mut self, text: &str, c: P2, h_px: f64, style: &Style) {
        if text.is_empty() || h_px < style.min_label_px {
            return;
        }
        let h_px = h_px.min(style.max_label_px);
        let unit = h_px / font::GLYPH_H;
        let (cx, cy) = self.px(c);
        let x0 = f64::from(cx) - font::text_width(text) * unit / 2.0;
        let y0 = f64::from(cy) + h_px / 2.0; // baseline (pixel y grows down)
        let mut pb = PathBuilder::new();
        for (k, ch) in text.chars().enumerate() {
            let gx = x0 + k as f64 * font::ADVANCE * unit;
            for s in font::glyph(ch) {
                let mut first = true;
                for &(x, y) in *s {
                    let (px, py) = ((gx + x * unit) as f32, (y0 - y * unit) as f32);
                    if first {
                        pb.move_to(px, py);
                        first = false;
                    } else {
                        pb.line_to(px, py);
                    }
                }
            }
        }
        // a light halo keeps labels readable on the part fill
        let w = (h_px / 7.0).max(1.0) as f32;
        let halo = Rgba(255, 255, 255, 200);
        if let Some(path) = pb.clone().finish() {
            let st = Stroke {
                width: w * 3.0,
                line_cap: LineCap::Round,
                line_join: LineJoin::Round,
                ..Stroke::default()
            };
            self.pm
                .stroke_path(&path, &halo.paint(), &st, Transform::identity(), None);
        }
        self.stroke(pb, style.label, w);
    }
}

fn new_canvas(world: BBox, w: u32, h: u32, style: &Style) -> Result<Canvas, RenderError> {
    if w == 0 || h == 0 || w > MAX_PX || h > MAX_PX {
        return Err(RenderError::Size(w, h));
    }
    let mut pm = Pixmap::new(w, h).ok_or(RenderError::Size(w, h))?;
    pm.fill(style.background.color());
    let (s, ox, oy, _) = fit(world, w, h, style.margin_px);
    Ok(Canvas { pm, s, ox, oy })
}

/// Label anchor of a part in part coordinates: the centre of its largest inscribed circle, and that
/// circle's radius (mm).
pub fn label_anchor(g: &PartGeometry) -> Option<(P2, f64)> {
    let shapes: Vec<_> = g.islands.iter().map(|i| island_to_ipoly(i, 0.05)).collect();
    let opt = PoleOptions {
        max_poles: 1,
        ..PoleOptions::default()
    };
    poles(&shapes, opt).first().map(|c| {
        (
            P2::new(c.c.x as f64 / UM_PER_MM, c.c.y as f64 / UM_PER_MM),
            c.r as f64 / UM_PER_MM,
        )
    })
}

fn scene_world(scene: &SheetScene) -> BBox {
    let mut b = BBox::EMPTY;
    if scene.width > 0.0 && scene.height > 0.0 {
        b = b
            .include(P2::new(0.0, 0.0))
            .include(P2::new(scene.width, scene.height));
    }
    for p in scene.placed {
        if let Some(g) = scene.parts.get(p.part) {
            let gb = g.bbox();
            for q in [
                gb.min,
                P2::new(gb.max.x, gb.min.y),
                gb.max,
                P2::new(gb.min.x, gb.max.y),
            ] {
                b = b.include(p.transform.apply(q));
            }
        }
    }
    if b.is_empty() {
        b = b.include(P2::new(0.0, 0.0)).include(P2::new(1.0, 1.0));
    }
    b
}

/// Renders a sheet into an RGBA image `width_px` wide (height from the sheet's aspect ratio).
pub fn render_sheet(
    scene: &SheetScene,
    width_px: u32,
    style: &Style,
) -> Result<Pixmap, RenderError> {
    let world = scene_world(scene);
    let m = f64::from(style.margin_px);
    let aspect = world.height() / world.width().max(1e-9);
    let h = ((f64::from(width_px) - 2.0 * m) * aspect + 2.0 * m)
        .round()
        .clamp(1.0, f64::from(MAX_PX)) as u32;
    let mut cv = new_canvas(world, width_px, h, style)?;
    if scene.width > 0.0 && scene.height > 0.0 {
        let r = [
            P2::new(0.0, 0.0),
            P2::new(scene.width, 0.0),
            P2::new(scene.width, scene.height),
            P2::new(0.0, scene.height),
        ];
        let mut pb = PathBuilder::new();
        cv.add_ring(&mut pb, &r);
        cv.fill(pb, style.sheet);
        let mut pb = PathBuilder::new();
        cv.add_ring(&mut pb, &r);
        cv.stroke(pb, style.sheet_edge, style.edge_px);
    }
    let anchors: Vec<Option<(P2, f64)>> = scene.parts.iter().map(label_anchor).collect();
    for p in scene.placed {
        let Some(g) = scene.parts.get(p.part) else {
            continue;
        };
        let Some(gw) = g.transform(&p.transform) else {
            continue;
        };
        cv.part(&gw, style);
    }
    for p in scene.placed {
        if let Some(Some((c, r))) = anchors.get(p.part) {
            let s = cv.s;
            let n = p.label.chars().count().max(1) as f64;
            // fit the label inside the inscribed circle: height limited by the diameter and the width
            let by_height = 1.2 * r * s;
            let by_width = 1.6 * r * s / (font::text_width(&p.label) / font::GLYPH_H).max(n * 0.5);
            cv.label(
                &p.label,
                p.transform.apply(*c),
                by_height.min(by_width),
                style,
            );
        }
    }
    Ok(cv.pm)
}

/// Renders a part thumbnail (`size_px` × `size_px`, part centred, no label).
pub fn render_thumbnail(
    g: &PartGeometry,
    size_px: u32,
    style: &Style,
) -> Result<Pixmap, RenderError> {
    let mut b = g.bbox();
    if b.is_empty() {
        b = BBox::EMPTY
            .include(P2::new(0.0, 0.0))
            .include(P2::new(1.0, 1.0));
    }
    let st = Style {
        margin_px: (size_px as f32 * 0.06).max(2.0),
        ..style.clone()
    };
    let mut cv = new_canvas(b, size_px, size_px, &st)?;
    cv.part(g, &st);
    Ok(cv.pm)
}

/// Encodes an image as PNG.
pub fn png(pm: &Pixmap) -> Result<Vec<u8>, RenderError> {
    pm.encode_png().map_err(|e| RenderError::Png(e.to_string()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use nest_geom::{Contour, Island};

    fn plate() -> PartGeometry {
        let mut isl = Island {
            outer: Contour::polygon(&[
                P2::new(0.0, 0.0),
                P2::new(200.0, 0.0),
                P2::new(200.0, 100.0),
                P2::new(0.0, 100.0),
            ]),
            holes: vec![Contour::circle(P2::new(50.0, 50.0), 20.0)],
        };
        isl.normalize();
        PartGeometry {
            islands: vec![isl],
            ..Default::default()
        }
    }

    fn pixel(pm: &Pixmap, x: u32, y: u32) -> (u8, u8, u8) {
        let p = pm.pixel(x, y).map(|p| p.demultiply());
        p.map(|c| (c.red(), c.green(), c.blue()))
            .unwrap_or((0, 0, 0))
    }

    #[test]
    fn version_is_set() {
        assert!(!VERSION.is_empty());
    }

    #[test]
    fn sheet_with_parts_and_labels() {
        let parts = vec![plate()];
        let placed = vec![
            PlacedPart {
                part: 0,
                transform: Affine2::translate(10.0, 10.0),
                label: "1".into(),
            },
            PlacedPart {
                part: 0,
                transform: Affine2::translate(400.0, 300.0).then_after(&Affine2::rotate_deg(90.0)),
                label: "12".into(),
            },
        ];
        let scene = SheetScene {
            width: 1000.0,
            height: 500.0,
            parts: &parts,
            placed: &placed,
        };
        let pm = render_sheet(&scene, 2000, &Style::default()).unwrap();
        assert_eq!(pm.width(), 2000);
        assert_eq!(pm.height(), 1020); // (2000 − 40) / 2 + 40
        // the hole centre (60, 60 mm) shows the sheet colour, the plate material shows the part colour
        let s = 1960.0 / 1000.0;
        let at = |x: f64, y: f64| pixel(&pm, (20.0 + x * s) as u32, (1000.0 - y * s) as u32);
        let sheet = Style::default().sheet;
        assert_eq!(at(60.0, 60.0), (sheet.0, sheet.1, sheet.2));
        assert_ne!(at(15.0, 15.0), (sheet.0, sheet.1, sheet.2));
        assert_eq!(at(800.0, 400.0), (sheet.0, sheet.1, sheet.2));
        let bytes = png(&pm).unwrap();
        assert_eq!(&bytes[1..4], b"PNG");
    }

    #[test]
    fn thumbnail_and_bad_sizes() {
        let pm = render_thumbnail(&plate(), 128, &Style::default()).unwrap();
        assert_eq!((pm.width(), pm.height()), (128, 128));
        assert!(render_thumbnail(&plate(), 0, &Style::default()).is_err());
        assert!(render_thumbnail(&PartGeometry::default(), 16, &Style::default()).is_ok());
        let (c, r) = label_anchor(&plate()).unwrap();
        assert!(c.x > 100.0 && r > 40.0, "{c:?} {r}");
    }
}
