//! The main canvas (PLAN §11.3): sheets and parts, smooth pan and zoom, hover details, selection.
//! Drawn with Iced's canvas, which runs on the GPU (wgpu) and on the CPU fallback (tiny-skia) alike.

use crate::scene::{Camera, ItemGeo, Scene};
use crate::theme::{self, Tokens};
use iced::alignment::Vertical;
use iced::mouse::{self, Cursor};
use iced::widget::canvas::{self, Action, Cache, Event, Frame, Geometry, Path, Stroke, Text};
use iced::widget::text::{Alignment as TextAlign, Shaping};
use iced::{Color, Pixels, Point, Rectangle, Renderer, Size, Theme};
use nest_core::units::{Units, fmt_number};
use nest_geom::P2;
use std::cell::Cell;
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
    pub mono: bool,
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
}

struct Drag {
    last: Point,
    start: Point,
    moved: bool,
}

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
        h.finish()
    }

    fn color(&self, item: usize) -> Color {
        if self.display.mono {
            if self.tokens.dark {
                Color::from_rgb8(0x8F, 0xA3, 0xBF)
            } else {
                Color::from_rgb8(0x6B, 0x7F, 0x99)
            }
        } else {
            theme::part_color(item)
        }
    }

    fn part_path(&self, idx: usize, size: Size) -> Option<Path> {
        let sp = self.scene.parts.get(idx)?;
        let g = self.geo.get(sp.item)?;
        let cam = self.camera;
        Some(Path::new(|b| {
            for r in &g.rings {
                let mut first = true;
                for p in r {
                    let s = cam.to_screen(sp.transform.apply(*p), size.width, size.height);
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
            // used length marker
            if sh.used_length > 0.0 && sh.used_length < sh.size.0 - 1.0 {
                let x = cam
                    .to_screen(P2::new(sh.origin.x + sh.used_length, 0.0), w, h)
                    .x;
                // clean remnant: tinted strip right of the used length
                if let Some((rl, rw)) = sh.remnant {
                    frame.fill_rectangle(
                        Point::new(x, tl.y),
                        Size::new(br.x - x, rs.height),
                        theme::with_alpha(t.success, 0.06),
                    );
                    if br.x - x > 90.0 && rs.height > 40.0 {
                        frame.fill_text(Text {
                            content: ltr(format!(
                                "{} {} × {}",
                                self.labels.remnant,
                                self.labels.len(rl),
                                self.labels.len(rw)
                            )),
                            position: Point::new((x + br.x) / 2.0, (tl.y + br.y) / 2.0),
                            color: theme::with_alpha(t.success, 0.85),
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
                frame.stroke(
                    &Path::line(Point::new(x, tl.y), Point::new(x, br.y)),
                    Stroke {
                        line_dash: canvas::LineDash {
                            segments: &[6.0, 4.0],
                            offset: 0,
                        },
                        ..Stroke::default()
                            .with_color(theme::with_alpha(t.success, 0.8))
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
                        position: Point::new(x + 6.0, br.y - 8.0),
                        color: t.success,
                        size: Pixels(theme::FONT_S),
                        font: theme::INTER,
                        align_y: Vertical::Bottom,
                        shaping: Shaping::Advanced,
                        align_x: TextAlign::Left,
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
        // parts
        for (idx, sp) in self.scene.parts.iter().enumerate() {
            if !sp.bbox.intersects(&view) {
                continue;
            }
            let base = self.color(sp.item);
            let fill = theme::with_alpha(base, if t.dark { 0.78 } else { 0.85 });
            let edge = theme::mix(base, Color::BLACK, if t.dark { 0.45 } else { 0.35 });
            let px = sp.bbox.width().max(sp.bbox.height()) * cam.zoom;
            if px < 4.0 {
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
                frame.stroke(&path, Stroke::default().with_color(edge).with_width(1.0));
            }
            // marking paths
            if px > 40.0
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
        if let Some(sel) = self.selected {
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
        // hover
        if let Some(hv) = state.hover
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
            Event::Mouse(mouse::Event::ButtonPressed(
                mouse::Button::Left | mouse::Button::Middle,
            )) => {
                let p = cursor.position_in(bounds)?;
                state.drag = Some(Drag {
                    last: p,
                    start: p,
                    moved: false,
                });
                Some(Action::capture())
            }
            Event::Mouse(mouse::Event::ButtonReleased(
                mouse::Button::Left | mouse::Button::Middle,
            )) => {
                let d = state.drag.take()?;
                if !d.moved {
                    return Some(Action::publish(CanvasMsg::Click(state.hover)).and_capture());
                }
                None
            }
            Event::Mouse(mouse::Event::CursorMoved { .. }) => {
                let Some(p) = cursor.position_in(bounds) else {
                    let had = state.hover.take().is_some();
                    return had.then(Action::request_redraw);
                };
                if let Some(d) = &mut state.drag {
                    let (dx, dy) = (p.x - d.last.x, p.y - d.last.y);
                    if !d.moved && (p.x - d.start.x).hypot(p.y - d.start.y) < 3.0 {
                        return None;
                    }
                    d.moved = true;
                    d.last = p;
                    state.hover = None;
                    return Some(Action::publish(CanvasMsg::Pan(dx, dy)).and_capture());
                }
                let w = self.camera.to_world(p, bounds.width, bounds.height);
                let hv = self.scene.hit(w, self.geo);
                state.hover = hv;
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
                state.drag = None;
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
        if state.drag.as_ref().is_some_and(|d| d.moved) {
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
