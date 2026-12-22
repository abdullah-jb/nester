//! The main canvas (PLAN §11.3): sheets and parts, smooth pan and zoom, hover details, selection.
//! Drawn with Iced's canvas, which runs on the GPU (wgpu) and on the CPU fallback (tiny-skia) alike.

use crate::editing::Measure;
use crate::scene::{Camera, ItemGeo, Scene, ScenePart};
use crate::theme::{self, Tokens};
use iced::alignment::Vertical;
use iced::keyboard;
use iced::mouse::{self, Cursor};
use iced::widget::canvas::{self, Action, Cache, Event, Frame, Geometry, Path, Stroke, Text};
use iced::widget::text::{Alignment as TextAlign, Shaping};
use iced::{Color, Pixels, Point, Rectangle, Renderer, Size, Theme};
use nest_core::settings::RenderQuality;
use nest_core::units::{Units, fmt_number};
use nest_geom::orig::BBox;
use nest_geom::{Affine2, P2};
use std::cell::Cell;
use std::collections::BTreeSet;
use std::sync::Arc;

/// Finite layout width for canvas text (an infinite width breaks right-to-left text in cosmic-text).
const TEXT_MAX_W: f32 = 4096.0;

/// Canvas text starts with a left-to-right mark so mixed Arabic / number labels keep a left anchor
/// (a right-to-left paragraph in canvas text is laid out off-screen by cosmic-text).
fn ltr(s: impl std::fmt::Display) -> String {
    format!("\u{200E}{s}")
}

/// What the canvas asks the app to do.
#[derive(Debug, Clone)]
pub enum CanvasMsg {
    Pan(f32, f32),
    Zoom(f64, Point),
    Resized(Size),
    /// A click on a part (scene part index) or on nothing.
    Click(Option<usize>),
    /// Editing: the left button went down on a part or on empty space.
    Press {
        at: P2,
        hit: Option<usize>,
        extend: bool,
    },
    /// Editing: the pressed parts follow the pointer (`free` = Alt).
    DragTo {
        at: P2,
        free: bool,
    },
    DragEnd {
        free: bool,
    },
    /// Editing: a box was drawn over empty space.
    BoxSelect {
        a: P2,
        b: P2,
        extend: bool,
    },
    /// Editing: the rotation handle was released (degrees CCW).
    Rotated {
        deg: f64,
        free: bool,
    },
    /// Measure tool: pointer position, or a click that fixes a point.
    Measure {
        at: P2,
        click: bool,
        free: bool,
    },
}

/// What editing adds on top of the scene.
#[derive(Clone, Debug, Default)]
pub struct EditView {
    /// Selected scene parts.
    pub selected: BTreeSet<usize>,
    /// Locked scene parts.
    pub locked: BTreeSet<usize>,
    /// Dragged parts that collide where they are now.
    pub colliding: BTreeSet<usize>,
    /// Drag offset of the selected parts, mm.
    pub offset: P2,
    /// The measure tool, when it is on.
    pub measure: Option<Measure>,
}

/// Cached geometry plus the key it was drawn for.
#[derive(Default)]
pub struct CanvasCache {
    cache: Cache,
    key: Cell<u64>,
}

/// Display switches.
#[derive(Clone, Copy, Debug, PartialEq, Hash)]
pub struct Display {
    pub show_ids: bool,
    pub show_origin: bool,
    pub show_margins: bool,
    /// Half the spacing around every part, so touching halos mean minimum distance.
    pub show_halo: bool,
    /// Colour the dead zones and the useful remnant.
    pub show_dead_zones: bool,
    pub mono: bool,
    /// Colour by the cut state of the sheet.
    pub status: bool,
    pub quality: RenderQuality,
}

/// What is left out to keep drawing fast: (smallest part drawn as an outline, smallest part with
/// its marking, outlines around parts), in pixels.
fn detail(q: RenderQuality, parts: usize) -> (f64, f64, bool) {
    match q {
        RenderQuality::High => (1.0, 10.0, true),
        RenderQuality::Low => (12.0, f64::INFINITY, false),
        // large layouts: coarser boxes and no marking until zoomed well in
        RenderQuality::Auto if parts > 3000 => (8.0, 80.0, true),
        RenderQuality::Auto => (4.0, 40.0, true),
    }
}

/// The canvas program.
pub struct SheetCanvas<'a> {
    pub scene: &'a Scene,
    pub geo: &'a [Arc<ItemGeo>],
    pub names: Vec<String>,
    pub camera: Camera,
    pub cache: &'a CanvasCache,
    pub generation: u64,
    pub tokens: Tokens,
    pub display: Display,
    pub selected: Option<usize>,
    pub labels: CanvasLabels,
    /// Which sheets are cut (by sheet number).
    pub cut: Vec<bool>,
    /// Set when the sheets can be edited.
    pub edit: Option<EditView>,
}

/// Translated strings the canvas draws.
#[derive(Clone, Debug, Default)]
pub struct CanvasLabels {
    pub sheet: String,
    pub used: String,
    pub remnant: String,
    /// The length unit's name.
    pub unit: String,
    pub units: Units,
    pub decimals: u8,
    pub angle: String,
    pub mirrored: String,
    pub size: String,
}

impl CanvasLabels {
    /// A length in mm as shown on the canvas.
    fn len(&self, mm: f64) -> String {
        let d = self.units.length_decimals(self.decimals.min(2));
        fmt_number(self.units.from_mm(mm), d)
    }
}

#[derive(Default)]
pub struct State {
    drag: Option<Drag>,
    hover: Option<usize>,
    size: Size,
    mods: keyboard::Modifiers,
    space: bool,
}

struct Drag {
    last: Point,
    start: Point,
    moved: bool,
    kind: DragKind,
}

#[derive(Clone, Copy)]
enum DragKind {
    Pan,
    /// Moving the selection (editing).
    Parts,
    /// Box selection from this world point.
    Box {
        extend: bool,
    },
    /// Turning the selection about `centre` (world); `deg` is the angle so far.
    Rotate {
        centre: P2,
        from: f64,
        deg: f64,
    },
}

/// Distance of the rotation handle above the selection, px.
const HANDLE_GAP: f32 = 26.0;
/// Grab radius of the rotation handle, px.
const HANDLE_RADIUS: f32 = 7.0;

impl SheetCanvas<'_> {
    fn key(&self, size: Size) -> u64 {
        use std::hash::{Hash, Hasher};
        let mut h = std::collections::hash_map::DefaultHasher::new();
        self.generation.hash(&mut h);
        self.camera.center.x.to_bits().hash(&mut h);
        self.camera.center.y.to_bits().hash(&mut h);
        self.camera.zoom.to_bits().hash(&mut h);
        size.width.to_bits().hash(&mut h);
        size.height.to_bits().hash(&mut h);
        self.tokens.dark.hash(&mut h);
        self.display.hash(&mut h);
        self.selected.hash(&mut h);
        self.cut.hash(&mut h);
        h.finish()
    }

    fn color(&self, part: &ScenePart) -> Color {
        if self.display.status && part.sheet.is_some() {
            let cut = part.sheet.and_then(|s| self.cut.get(s)) == Some(&true);
            return if cut {
                self.tokens.success
            } else {
                self.tokens.accent
            };
        }
        if self.display.mono {
            if self.tokens.dark {
                Color::from_rgb8(0x8F, 0xA3, 0xBF)
            } else {
                Color::from_rgb8(0x6B, 0x7F, 0x99)
            }
        } else {
            theme::part_color(part.item)
        }
    }

    fn part_path(&self, idx: usize, size: Size) -> Option<Path> {
        self.moved_path(idx, size, &Affine2::IDENTITY)
    }

    /// The outline of a part after an extra world transform.
    fn moved_path(&self, idx: usize, size: Size, extra: &Affine2) -> Option<Path> {
        let sp = self.scene.parts.get(idx)?;
        let g = self.geo.get(sp.item)?;
        let cam = self.camera;
        let t = extra.then_after(&sp.transform);
        Some(Path::new(|b| {
            for r in &g.rings {
                let mut first = true;
                for p in r {
                    let s = cam.to_screen(t.apply(*p), size.width, size.height);
                    if first {
                        b.move_to(s);
                        first = false;
                    } else {
                        b.line_to(s);
                    }
                }
                b.close();
            }
        }))
    }

    /// A band as wide as the spacing, centred on the outline: it reaches half the spacing out.
    fn draw_halo(&self, frame: &mut Frame, idx: usize, path: &Path) {
        let Some(sheet) = self
            .scene
            .parts
            .get(idx)
            .and_then(|p| p.sheet)
            .and_then(|s| self.scene.sheets.get(s))
        else {
            return;
        };
        let width = (sheet.spacing * self.camera.zoom) as f32;
        if width < 1.0 {
            return;
        }
        frame.stroke(
            path,
            Stroke {
                line_join: canvas::LineJoin::Round,
                ..Stroke::default()
                    .with_color(theme::with_alpha(self.tokens.accent, 0.28))
                    .with_width(width)
            },
        );
    }

    fn selection_box(&self) -> Option<BBox> {
        let e = self.edit.as_ref()?;
        let b = e
            .selected
            .iter()
            .filter_map(|&i| self.scene.parts.get(i))
            .fold(BBox::EMPTY, |b, p| b.union(p.bbox));
        (!b.is_empty()).then_some(b)
    }

    /// Screen position of the rotation handle.
    fn handle(&self, size: Size) -> Option<Point> {
        let b = self.selection_box()?;
        let top = self.camera.to_screen(
            P2::new((b.min.x + b.max.x) / 2.0, b.max.y),
            size.width,
            size.height,
        );
        Some(Point::new(top.x, top.y - HANDLE_GAP))
    }

    fn draw_edit(
        &self,
        state: &State,
        frame: &mut Frame,
        size: Size,
        cursor: Cursor,
        bounds: Rectangle,
    ) {
        let Some(e) = &self.edit else {
            return;
        };
        let t = self.tokens;
        let cam = self.camera;
        let (w, h) = (size.width, size.height);
        for &i in &e.locked {
            if let Some(path) = self.part_path(i, size) {
                frame.stroke(
                    &path,
                    Stroke {
                        line_dash: canvas::LineDash {
                            segments: &[5.0, 3.0],
                            offset: 0,
                        },
                        ..Stroke::default().with_color(Color::WHITE).with_width(2.0)
                    },
                );
            }
        }
        // the transform of the running gesture
        let turning = match state.drag.as_ref().map(|d| d.kind) {
            Some(DragKind::Rotate { centre, deg, .. }) => Some((centre, deg)),
            _ => None,
        };
        let extra = match turning {
            Some((c, deg)) => Affine2::translate(c.x, c.y)
                .then_after(&Affine2::rotate_deg(deg).then_after(&Affine2::translate(-c.x, -c.y))),
            None => Affine2::translate(e.offset.x, e.offset.y),
        };
        let moving = turning.is_some() || e.offset.x != 0.0 || e.offset.y != 0.0;
        for &i in &e.selected {
            let Some(path) = self.moved_path(i, size, &extra) else {
                continue;
            };
            let bad = e.colliding.contains(&i);
            if moving {
                if self.display.show_halo {
                    self.draw_halo(frame, i, &path);
                }
                let base = self.scene.parts.get(i).map_or(t.accent, |p| self.color(p));
                let fill = if bad { t.danger } else { base };
                frame.fill(
                    &path,
                    canvas::Fill {
                        style: canvas::Style::Solid(theme::with_alpha(fill, 0.6)),
                        rule: canvas::fill::Rule::EvenOdd,
                    },
                );
            }
            frame.stroke(&path, Stroke::default().with_color(t.text).with_width(4.5));
            frame.stroke(
                &path,
                Stroke::default()
                    .with_color(if bad { t.danger } else { t.accent })
                    .with_width(2.5),
            );
        }
        if !moving
            && e.measure.is_none()
            && let Some(p) = self.handle(size)
        {
            frame.stroke(
                &Path::line(p, Point::new(p.x, p.y + HANDLE_GAP)),
                Stroke::default().with_color(t.accent).with_width(1.0),
            );
            frame.fill(&Path::circle(p, HANDLE_RADIUS - 1.0), t.accent);
        }
        if let Some((_, deg)) = turning
            && let Some(pos) = cursor.position_in(bounds)
        {
            frame.fill_text(Text {
                content: ltr(format!("{deg:.1}°")),
                position: Point::new(pos.x + 14.0, pos.y - 14.0),
                color: t.accent,
                size: Pixels(theme::FONT_M),
                font: theme::INTER_SEMIBOLD,
                max_width: TEXT_MAX_W,
                ..Text::default()
            });
        }
        if let Some(d) = &state.drag
            && matches!(d.kind, DragKind::Box { .. })
            && d.moved
        {
            let tl = Point::new(d.start.x.min(d.last.x), d.start.y.min(d.last.y));
            let sz = Size::new((d.last.x - d.start.x).abs(), (d.last.y - d.start.y).abs());
            frame.fill_rectangle(tl, sz, theme::with_alpha(t.accent, 0.12));
            frame.stroke_rectangle(
                tl,
                sz,
                Stroke::default().with_color(t.accent).with_width(1.0),
            );
        }
        if let Some(Measure { a: Some(a), b, .. }) = e.measure {
            let pa = cam.to_screen(a, w, h);
            frame.fill(&Path::circle(pa, 3.5), t.warning);
            if let Some(b) = b {
                let pb = cam.to_screen(b, w, h);
                frame.fill(&Path::circle(pb, 3.5), t.warning);
                frame.stroke(
                    &Path::line(pa, pb),
                    Stroke::default().with_color(t.warning).with_width(1.5),
                );
                let (dx, dy) = (b.x - a.x, b.y - a.y);
                frame.fill_text(Text {
                    content: ltr(format!(
                        "{} {}   (Δx {}, Δy {})", // i18n-ok: numbers and symbols only
                        self.labels.len(dx.hypot(dy)),
                        self.labels.unit,
                        self.labels.len(dx.abs()),
                        self.labels.len(dy.abs())
                    )),
                    position: Point::new((pa.x + pb.x) / 2.0, (pa.y + pb.y) / 2.0 - 6.0),
                    color: t.warning,
                    size: Pixels(theme::FONT_M),
                    font: theme::INTER_SEMIBOLD,
                    align_x: TextAlign::Center,
                    align_y: Vertical::Bottom,
                    max_width: TEXT_MAX_W,
                    ..Text::default()
                });
            }
        }
    }

    fn draw_scene(&self, frame: &mut Frame, size: Size) {
        let t = self.tokens;
        let cam = self.camera;
        let (w, h) = (size.width, size.height);
        let view = {
            let a = cam.to_world(Point::ORIGIN, w, h);
            let b = cam.to_world(Point::new(w, h), w, h);
            nest_geom::orig::BBox::EMPTY.include(a).include(b)
        };
        // sheets
        for (i, sh) in self.scene.sheets.iter().enumerate() {
            let r = sh.rect();
            if !r.intersects(&view) {
                continue;
            }
            let tl = cam.to_screen(P2::new(r.min.x, r.max.y), w, h);
            let br = cam.to_screen(P2::new(r.max.x, r.min.y), w, h);
            let rs = Size::new(br.x - tl.x, br.y - tl.y);
            frame.fill_rectangle(tl, rs, t.sheet);
            frame.stroke_rectangle(
                tl,
                rs,
                Stroke::default().with_color(t.sheet_edge).with_width(1.0),
            );
            if self.display.show_margins && sh.edge > 0.0 {
                let m = sh.edge * cam.zoom;
                if m > 2.0 {
                    let m = m as f32;
                    frame.stroke(
                        &Path::rectangle(
                            Point::new(tl.x + m, tl.y + m),
                            Size::new(rs.width - 2.0 * m, rs.height - 2.0 * m),
                        ),
                        Stroke {
                            line_dash: canvas::LineDash {
                                segments: &[4.0, 4.0],
                                offset: 0,
                            },
                            ..Stroke::default().with_color(t.margin).with_width(1.0)
                        },
                    );
                }
            }
            let split = sh.used_split();
            let to_screen = |r: &nest_geom::orig::BBox| {
                let a = cam.to_screen(P2::new(r.min.x, r.max.y), w, h);
                let b = cam.to_screen(P2::new(r.max.x, r.min.y), w, h);
                (a, Size::new(b.x - a.x, b.y - a.y))
            };
            // free area inside the used part is a dead zone; parts are drawn on top of the tint
            if self.display.show_dead_zones && sh.used_length > 0.0 {
                let dead = match (&split, sh.remnant) {
                    (Some((used, _)), Some(_)) => *used,
                    _ => r,
                };
                let (p, s) = to_screen(&dead);
                frame.fill_rectangle(p, s, theme::with_alpha(t.warning, 0.14));
            }
            // used length marker
            if let Some((used, rest)) = split {
                let (rp, rsize) = to_screen(&rest);
                // clean remnant: tinted strip beyond the used length
                if let Some((rl, rw)) = sh.remnant {
                    let alpha = if self.display.show_dead_zones {
                        0.18
                    } else {
                        0.06
                    };
                    frame.fill_rectangle(rp, rsize, theme::with_alpha(t.secondary, alpha));
                    if rsize.width > 90.0 && rsize.height > 40.0 {
                        frame.fill_text(Text {
                            content: ltr(format!(
                                "{} {} × {}",
                                self.labels.remnant,
                                self.labels.len(rl),
                                self.labels.len(rw)
                            )),
                            position: Point::new(
                                rp.x + rsize.width / 2.0,
                                rp.y + rsize.height / 2.0,
                            ),
                            color: t.secondary,
                            size: Pixels(theme::FONT_S),
                            font: theme::INTER,
                            align_x: TextAlign::Center,
                            max_width: TEXT_MAX_W,
                            align_y: Vertical::Center,
                            shaping: Shaping::Advanced,
                            ..Text::default()
                        });
                    }
                }
                // the line between the used part and the rest, and its label beside it
                let (up, usize_) = to_screen(&used);
                let (from, to, label_at, align_x) = match (sh.fill_y, sh.from_max) {
                    (false, false) => {
                        let x = up.x + usize_.width;
                        (
                            Point::new(x, tl.y),
                            Point::new(x, br.y),
                            Point::new(x + 6.0, br.y - 8.0),
                            TextAlign::Left,
                        )
                    }
                    (false, true) => (
                        Point::new(up.x, tl.y),
                        Point::new(up.x, br.y),
                        Point::new(up.x + 6.0, br.y - 8.0),
                        TextAlign::Left,
                    ),
                    (true, false) => (
                        Point::new(tl.x, up.y),
                        Point::new(br.x, up.y),
                        Point::new(br.x - 8.0, up.y - 6.0),
                        TextAlign::Right,
                    ),
                    (true, true) => {
                        let y = up.y + usize_.height;
                        (
                            Point::new(tl.x, y),
                            Point::new(br.x, y),
                            Point::new(br.x - 8.0, y + 18.0),
                            TextAlign::Right,
                        )
                    }
                };
                frame.stroke(
                    &Path::line(from, to),
                    Stroke {
                        line_dash: canvas::LineDash {
                            segments: &[6.0, 4.0],
                            offset: 0,
                        },
                        ..Stroke::default()
                            .with_color(theme::with_alpha(t.secondary, 0.9))
                            .with_width(1.5)
                    },
                );
                if rs.height > 60.0 {
                    frame.fill_text(Text {
                        content: ltr(format!(
                            "{} {} {}",
                            self.labels.used,
                            self.labels.len(sh.used_length),
                            self.labels.unit
                        )),
                        position: label_at,
                        color: t.secondary,
                        size: Pixels(theme::FONT_S),
                        font: theme::INTER,
                        align_y: Vertical::Bottom,
                        shaping: Shaping::Advanced,
                        align_x,
                        max_width: TEXT_MAX_W,
                        ..Text::default()
                    });
                }
            }
            // title above the sheet
            let title = format!(
                "{} {}  ·  {}  ·  {:.1} %{}",
                self.labels.sheet,
                i + 1,
                sh.material,
                sh.utilization * 100.0,
                if sh.repeat > 1 {
                    format!("  ·  ×{}", sh.repeat)
                } else {
                    String::new()
                }
            );
            if rs.width > 120.0 {
                frame.fill_text(Text {
                    content: ltr(title),
                    position: Point::new(tl.x, tl.y - 6.0),
                    color: t.muted,
                    size: Pixels(theme::FONT_M),
                    font: theme::INTER_SEMIBOLD,
                    align_y: Vertical::Bottom,
                    shaping: Shaping::Advanced,
                    align_x: TextAlign::Left,
                    max_width: TEXT_MAX_W,
                    ..Text::default()
                });
            }
            if self.display.show_origin && rs.width > 80.0 {
                let o = cam.to_screen(sh.origin, w, h);
                let l = 18.0;
                frame.stroke(
                    &Path::line(o, Point::new(o.x + l, o.y)),
                    Stroke::default().with_color(t.danger).with_width(2.0),
                );
                frame.stroke(
                    &Path::line(o, Point::new(o.x, o.y - l)),
                    Stroke::default().with_color(t.success).with_width(2.0),
                );
            }
        }
        // halos go under every part, so a halo never tints a neighbour
        if self.display.show_halo {
            for (idx, sp) in self.scene.parts.iter().enumerate() {
                if sp.bbox.intersects(&view)
                    && let Some(path) = self.part_path(idx, size)
                {
                    self.draw_halo(frame, idx, &path);
                }
            }
        }
        // parts
        let (box_px, marks_px, outlines) = detail(self.display.quality, self.scene.parts.len());
        for (idx, sp) in self.scene.parts.iter().enumerate() {
            if !sp.bbox.intersects(&view) {
                continue;
            }
            let base = self.color(sp);
            // filler pieces are paler and outlined with dashes
            let fill = if sp.filler {
                theme::with_alpha(base, theme::FILLER_ALPHA)
            } else {
                theme::with_alpha(base, if t.dark { 0.78 } else { 0.85 })
            };
            let edge = theme::mix(base, Color::BLACK, if t.dark { 0.45 } else { 0.35 });
            let px = sp.bbox.width().max(sp.bbox.height()) * cam.zoom;
            if px < box_px {
                // level of detail: tiny parts as boxes
                let tl = cam.to_screen(P2::new(sp.bbox.min.x, sp.bbox.max.y), w, h);
                let br = cam.to_screen(P2::new(sp.bbox.max.x, sp.bbox.min.y), w, h);
                frame.fill_rectangle(
                    tl,
                    Size::new((br.x - tl.x).max(1.0), (br.y - tl.y).max(1.0)),
                    fill,
                );
                continue;
            }
            if let Some(path) = self.part_path(idx, size) {
                frame.fill(
                    &path,
                    canvas::Fill {
                        style: canvas::Style::Solid(fill),
                        rule: canvas::fill::Rule::EvenOdd,
                    },
                );
                if outlines {
                    let mut stroke = Stroke::default().with_color(edge).with_width(1.0);
                    if sp.filler {
                        stroke.line_dash = canvas::LineDash {
                            segments: &theme::FILLER_DASH,
                            offset: 0,
                        };
                    }
                    frame.stroke(&path, stroke);
                }
            }
            // marking paths
            if px > marks_px
                && let Some(g) = self.geo.get(sp.item)
            {
                for m in &g.marks {
                    let path = Path::new(|b| {
                        for (k, p) in m.iter().enumerate() {
                            let s = cam.to_screen(sp.transform.apply(*p), w, h);
                            if k == 0 {
                                b.move_to(s);
                            } else {
                                b.line_to(s);
                            }
                        }
                    });
                    frame.stroke(
                        &path,
                        Stroke::default()
                            .with_color(theme::mix(edge, Color::WHITE, 0.2))
                            .with_width(1.0),
                    );
                }
            }
            // id label in the largest inscribed circle
            if self.display.show_ids
                && let Some(Some((c, r))) = self.geo.get(sp.item).map(|g| g.anchor)
            {
                let rpx = r * cam.zoom;
                if rpx > 7.0 {
                    let label = (sp.item + 1).to_string();
                    let size_px = (rpx * 1.1)
                        .min(rpx * 2.2 / label.len().max(1) as f64)
                        .clamp(8.0, 28.0) as f32;
                    frame.fill_text(Text {
                        content: ltr(label),
                        position: cam.to_screen(sp.transform.apply(c), w, h),
                        color: if t.dark {
                            Color::from_rgba(0.0, 0.0, 0.0, 0.82)
                        } else {
                            Color::from_rgba(0.0, 0.0, 0.0, 0.78)
                        },
                        size: Pixels(size_px),
                        font: theme::INTER_SEMIBOLD,
                        align_x: TextAlign::Center,
                        max_width: TEXT_MAX_W,
                        align_y: Vertical::Center,
                        ..Text::default()
                    });
                }
            }
        }
        // preview labels (name × qty under each part)
        for (item, pos, qty) in &self.scene.preview_labels {
            let s = cam.to_screen(*pos, w, h);
            if s.x < -200.0 || s.x > w + 200.0 || s.y < -50.0 || s.y > h + 50.0 {
                continue;
            }
            let name = self.names.get(*item).map_or("", String::as_str);
            frame.fill_text(Text {
                content: ltr(format!("{}. {}  ×{}", item + 1, name, qty)),
                position: s,
                color: t.muted,
                size: Pixels(theme::FONT_S),
                font: theme::INTER,
                align_x: TextAlign::Center,
                max_width: TEXT_MAX_W,
                align_y: Vertical::Top,
                shaping: Shaping::Advanced,
                ..Text::default()
            });
        }
    }

    fn draw_overlay(
        &self,
        state: &State,
        frame: &mut Frame,
        size: Size,
        cursor: Cursor,
        bounds: Rectangle,
    ) {
        let t = self.tokens;
        // selection: every instance of the selected item
        if self.edit.is_none()
            && let Some(sel) = self.selected
        {
            for (idx, sp) in self.scene.parts.iter().enumerate() {
                if sp.item == sel
                    && let Some(path) = self.part_path(idx, size)
                {
                    frame.stroke(
                        &path,
                        Stroke::default().with_color(t.accent).with_width(2.5),
                    );
                }
            }
        }
        self.draw_edit(state, frame, size, cursor, bounds);
        // hover
        if state.drag.is_none()
            && let Some(hv) = state.hover
            && let Some(sp) = self.scene.parts.get(hv)
        {
            if let Some(path) = self.part_path(hv, size) {
                frame.fill(&path, theme::with_alpha(Color::WHITE, 0.18));
                frame.stroke(
                    &path,
                    Stroke::default().with_color(Color::WHITE).with_width(1.5),
                );
            }
            if let Some(pos) = cursor.position_in(bounds) {
                let name = self.names.get(sp.item).map_or("", String::as_str);
                let g = self.geo.get(sp.item);
                let dims = g.map_or(String::new(), |g| {
                    format!(
                        "{} {} × {} {}",
                        self.labels.size,
                        self.labels.len(g.bbox.width()),
                        self.labels.len(g.bbox.height()),
                        self.labels.unit
                    )
                });
                let mut lines = vec![format!("#{}  {}", sp.item + 1, name), dims];
                if sp.sheet.is_some() {
                    lines.push(format!(
                        "{} {:.1}°{}",
                        self.labels.angle,
                        sp.angle,
                        if sp.mirrored {
                            format!("  ·  {}", self.labels.mirrored)
                        } else {
                            String::new()
                        }
                    ));
                }
                let bw = 240.0;
                let bh = 12.0 + lines.len() as f32 * 18.0;
                let mut x = pos.x + 16.0;
                let mut y = pos.y + 16.0;
                if x + bw > size.width {
                    x = pos.x - bw - 12.0;
                }
                if y + bh > size.height {
                    y = pos.y - bh - 12.0;
                }
                let r = Path::rounded_rectangle(Point::new(x, y), Size::new(bw, bh), 6.0.into());
                frame.fill(&r, theme::with_alpha(t.surface3, 0.96));
                frame.stroke(&r, Stroke::default().with_color(t.border).with_width(1.0));
                for (k, l) in lines.into_iter().enumerate() {
                    frame.fill_text(Text {
                        content: ltr(l),
                        position: Point::new(x + 10.0, y + 8.0 + k as f32 * 18.0),
                        color: if k == 0 { t.text } else { t.muted },
                        size: Pixels(theme::FONT_M),
                        font: if k == 0 {
                            theme::INTER_SEMIBOLD
                        } else {
                            theme::INTER
                        },
                        shaping: Shaping::Advanced,
                        align_x: TextAlign::Left,
                        max_width: TEXT_MAX_W,
                        ..Text::default()
                    });
                }
            }
        }
        // cursor position (mm) and scale bar, bottom right (the sheet strip sits bottom left)
        let mut info = String::new();
        if let Some(pos) = cursor.position_in(bounds) {
            let wpt = self.camera.to_world(pos, size.width, size.height);
            let (x, y) = match self
                .scene
                .sheet_at(wpt)
                .and_then(|i| self.scene.sheets.get(i))
            {
                Some(sh) => (wpt.x - sh.origin.x, wpt.y - sh.origin.y),
                None => (wpt.x, wpt.y),
            };
            let (x, y) = (self.labels.len(x), self.labels.len(y));
            info = format!("X {x}   Y {y} {}", self.labels.unit); // i18n-ok: axis names
        }
        // a round number in the display unit
        let units = self.labels.units;
        let bar = nice_length(units.from_mm(120.0 / self.camera.zoom));
        let bar_mm = units.to_mm(bar);
        let bar_px = (bar_mm * self.camera.zoom) as f32;
        let by = size.height - 14.0;
        let bx = size.width - 14.0 - 64.0 - bar_px;
        frame.stroke(
            &Path::new(|b| {
                b.move_to(Point::new(bx, by - 5.0));
                b.line_to(Point::new(bx, by));
                b.line_to(Point::new(bx + bar_px, by));
                b.line_to(Point::new(bx + bar_px, by - 5.0));
            }),
            Stroke::default().with_color(t.muted).with_width(1.5),
        );
        frame.fill_text(Text {
            content: ltr(format!(
                "{} {}",
                nest_core::library::fmt_num(bar),
                self.labels.unit
            )),
            position: Point::new(bx + bar_px + 8.0, by),
            color: t.muted,
            size: Pixels(theme::FONT_S),
            font: theme::INTER,
            align_y: Vertical::Center,
            align_x: TextAlign::Left,
            max_width: TEXT_MAX_W,
            ..Text::default()
        });
        if !info.is_empty() {
            frame.fill_text(Text {
                content: ltr(info),
                position: Point::new(bx - 16.0, by),
                color: t.muted,
                size: Pixels(theme::FONT_S),
                font: theme::INTER,
                align_x: TextAlign::Right,
                max_width: TEXT_MAX_W,
                align_y: Vertical::Center,
                ..Text::default()
            });
        }
    }
}

/// 1, 2, 5 × 10ⁿ not above `v`.
fn nice_length(v: f64) -> f64 {
    if !(v.is_finite() && v > 0.0) {
        return 1.0;
    }
    let p = 10f64.powf(v.log10().floor());
    let m = v / p;
    let k = if m >= 5.0 {
        5.0
    } else if m >= 2.0 {
        2.0
    } else {
        1.0
    };
    k * p
}

impl canvas::Program<CanvasMsg> for SheetCanvas<'_> {
    type State = State;

    fn update(
        &self,
        state: &mut State,
        event: &Event,
        bounds: Rectangle,
        cursor: Cursor,
    ) -> Option<Action<CanvasMsg>> {
        if state.size != bounds.size() {
            state.size = bounds.size();
            return Some(Action::publish(CanvasMsg::Resized(bounds.size())));
        }
        match event {
            Event::Keyboard(keyboard::Event::ModifiersChanged(m)) => {
                state.mods = *m;
                None
            }
            Event::Keyboard(keyboard::Event::KeyPressed { key, .. })
                if *key == keyboard::Key::Named(keyboard::key::Named::Space) =>
            {
                state.space = true;
                None
            }
            Event::Keyboard(keyboard::Event::KeyReleased { key, .. })
                if *key == keyboard::Key::Named(keyboard::key::Named::Space) =>
            {
                state.space = false;
                None
            }
            Event::Mouse(mouse::Event::ButtonPressed(button)) => {
                let p = cursor.position_in(bounds)?;
                let world = self.camera.to_world(p, bounds.width, bounds.height);
                let mut drag = Drag {
                    last: p,
                    start: p,
                    moved: false,
                    kind: DragKind::Pan,
                };
                let msg = match (button, &self.edit) {
                    (mouse::Button::Left, Some(e)) if !state.space => {
                        if e.measure.is_some() {
                            state.drag = None;
                            return Some(
                                Action::publish(CanvasMsg::Measure {
                                    at: world,
                                    click: true,
                                    free: state.mods.alt(),
                                })
                                .and_capture(),
                            );
                        }
                        let on_handle = self
                            .handle(bounds.size())
                            .is_some_and(|hp| hp.distance(p) <= HANDLE_RADIUS + 2.0);
                        if on_handle && let Some(b) = self.selection_box() {
                            let centre =
                                P2::new((b.min.x + b.max.x) / 2.0, (b.min.y + b.max.y) / 2.0);
                            drag.kind = DragKind::Rotate {
                                centre,
                                from: (world.y - centre.y).atan2(world.x - centre.x),
                                deg: 0.0,
                            };
                            None
                        } else {
                            let hit = self.scene.hit(world, self.geo);
                            let extend = state.mods.shift();
                            drag.kind = match hit {
                                Some(_) => DragKind::Parts,
                                None => DragKind::Box { extend },
                            };
                            Some(CanvasMsg::Press {
                                at: world,
                                hit,
                                extend,
                            })
                        }
                    }
                    (mouse::Button::Left | mouse::Button::Middle, _) => None,
                    _ => return None,
                };
                state.drag = Some(drag);
                Some(match msg {
                    Some(m) => Action::publish(m).and_capture(),
                    None => Action::capture(),
                })
            }
            Event::Mouse(mouse::Event::ButtonReleased(
                mouse::Button::Left | mouse::Button::Middle,
            )) => {
                let d = state.drag.take()?;
                let msg = match d.kind {
                    DragKind::Pan if !d.moved && self.edit.is_none() => {
                        CanvasMsg::Click(state.hover)
                    }
                    DragKind::Pan => return None,
                    DragKind::Parts if d.moved => CanvasMsg::DragEnd {
                        free: state.mods.alt(),
                    },
                    DragKind::Parts => return Some(Action::request_redraw()),
                    DragKind::Box { extend } if d.moved => {
                        let at = |p| self.camera.to_world(p, bounds.width, bounds.height);
                        CanvasMsg::BoxSelect {
                            a: at(d.start),
                            b: at(d.last),
                            extend,
                        }
                    }
                    DragKind::Box { .. } => return Some(Action::request_redraw()),
                    DragKind::Rotate { deg, .. } => CanvasMsg::Rotated {
                        deg,
                        free: state.mods.alt(),
                    },
                };
                Some(Action::publish(msg).and_capture())
            }
            Event::Mouse(mouse::Event::CursorMoved { .. }) => {
                let Some(p) = cursor.position_in(bounds) else {
                    let had = state.hover.take().is_some();
                    return had.then(Action::request_redraw);
                };
                let world = self.camera.to_world(p, bounds.width, bounds.height);
                let free = state.mods.alt();
                if let Some(d) = &mut state.drag {
                    let (dx, dy) = (p.x - d.last.x, p.y - d.last.y);
                    if !d.moved && (p.x - d.start.x).hypot(p.y - d.start.y) < 3.0 {
                        return None;
                    }
                    d.moved = true;
                    d.last = p;
                    state.hover = None;
                    return Some(match &mut d.kind {
                        DragKind::Pan => Action::publish(CanvasMsg::Pan(dx, dy)).and_capture(),
                        DragKind::Parts => {
                            Action::publish(CanvasMsg::DragTo { at: world, free }).and_capture()
                        }
                        DragKind::Box { .. } => Action::request_redraw(),
                        DragKind::Rotate { centre, from, deg } => {
                            let now = (world.y - centre.y).atan2(world.x - centre.x);
                            let raw = (now - *from).to_degrees().rem_euclid(360.0);
                            // whole 15° steps unless Alt asks for any angle
                            *deg = if free {
                                raw
                            } else {
                                (raw / 15.0).round() * 15.0 % 360.0
                            };
                            Action::request_redraw()
                        }
                    });
                }
                state.hover = self.scene.hit(world, self.geo);
                if self.edit.as_ref().is_some_and(|e| e.measure.is_some()) {
                    return Some(Action::publish(CanvasMsg::Measure {
                        at: world,
                        click: false,
                        free,
                    }));
                }
                // the overlay follows the cursor (coordinates, tooltip)
                Some(Action::request_redraw())
            }
            Event::Mouse(mouse::Event::WheelScrolled { delta }) => {
                let p = cursor.position_in(bounds)?;
                let dy = match delta {
                    mouse::ScrollDelta::Lines { y, .. } => *y,
                    mouse::ScrollDelta::Pixels { y, .. } => *y / 60.0,
                };
                Some(Action::publish(CanvasMsg::Zoom(1.18f64.powf(f64::from(dy)), p)).and_capture())
            }
            Event::Mouse(mouse::Event::CursorLeft) => {
                state.hover = None;
                // a gesture in progress survives leaving the canvas; it ends on release
                state.space = false;
                Some(Action::request_redraw())
            }
            _ => None,
        }
    }

    fn draw(
        &self,
        state: &State,
        renderer: &Renderer,
        _theme: &Theme,
        bounds: Rectangle,
        cursor: Cursor,
    ) -> Vec<Geometry> {
        let size = bounds.size();
        let key = self.key(size);
        if self.cache.key.get() != key {
            self.cache.cache.clear();
            self.cache.key.set(key);
        }
        let scene = self.cache.cache.draw(renderer, size, |frame| {
            frame.fill_rectangle(Point::ORIGIN, size, self.tokens.canvas);
            self.draw_scene(frame, size);
        });
        let mut overlay = Frame::new(renderer, size);
        self.draw_overlay(state, &mut overlay, size, cursor, bounds);
        vec![scene, overlay.into_geometry()]
    }

    fn mouse_interaction(
        &self,
        state: &State,
        bounds: Rectangle,
        cursor: Cursor,
    ) -> mouse::Interaction {
        if self.edit.as_ref().is_some_and(|e| e.measure.is_some()) && cursor.is_over(bounds) {
            mouse::Interaction::Crosshair
        } else if state.drag.as_ref().is_some_and(|d| d.moved) {
            mouse::Interaction::Grabbing
        } else if state.hover.is_some() {
            mouse::Interaction::Pointer
        } else if cursor.is_over(bounds) {
            mouse::Interaction::Crosshair
        } else {
            mouse::Interaction::default()
        }
    }
}

/// A part thumbnail (job table, import dialog).
pub struct Thumb {
    pub geo: Arc<ItemGeo>,
    pub color: Color,
    pub bg: Color,
}

impl<M> canvas::Program<M> for Thumb {
    type State = ();

    fn draw(
        &self,
        _: &(),
        renderer: &Renderer,
        _: &Theme,
        bounds: Rectangle,
        _: Cursor,
    ) -> Vec<Geometry> {
        let mut f = Frame::new(renderer, bounds.size());
        let r = Path::rounded_rectangle(Point::ORIGIN, bounds.size(), 6.0.into());
        f.fill(&r, self.bg);
        let b = self.geo.bbox;
        if !b.is_empty() {
            let cam = Camera::fit(b, bounds.width, bounds.height);
            let cam = Camera {
                zoom: cam.zoom * 0.95,
                ..cam
            };
            let path = Path::new(|pb| {
                for ring in &self.geo.rings {
                    for (k, p) in ring.iter().enumerate() {
                        let s = cam.to_screen(*p, bounds.width, bounds.height);
                        if k == 0 {
                            pb.move_to(s);
                        } else {
                            pb.line_to(s);
                        }
                    }
                    pb.close();
                }
            });
            f.fill(
                &path,
                canvas::Fill {
                    style: canvas::Style::Solid(theme::with_alpha(self.color, 0.85)),
                    rule: canvas::fill::Rule::EvenOdd,
                },
            );
            f.stroke(
                &path,
                Stroke::default()
                    .with_color(theme::mix(self.color, Color::BLACK, 0.4))
                    .with_width(1.0),
            );
        }
        vec![f.into_geometry()]
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn nice_lengths() {
        assert_eq!(super::nice_length(130.0), 100.0);
        assert_eq!(super::nice_length(260.0), 200.0);
        assert_eq!(super::nice_length(7.0), 5.0);
    }
}
