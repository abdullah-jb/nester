//! Nest desktop application — T0.6 UI spike (Iced 0.14), see ADR-004.
//!
//! Prototype only: panels, a canvas with 50,000 instanced polygons (GPU) plus a CPU fallback,
//! an Arabic label rendered with shaping, and a virtual table with 1,000 editable rows.
//! The real application starts in Phase 4; this code is replaced, not extended.

#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

mod cpu;
mod gpu;
mod i18n;
mod scene;
mod table;
mod theme;

use i18n::{Lang, t};
use iced::widget::{button, canvas, column, container, row, scrollable, shader, text};
use iced::{Element, Font, Length, Point, Size, Subscription, Vector, mouse, window};
use scene::{Scene, View};
use std::sync::Arc;
use std::time::Instant;

const ARABIC: Font = Font::with_name("Noto Sans Arabic");
const N_PARTS: usize = 50_000;
const N_ROWS: usize = 1_000;

fn main() -> iced::Result {
    let _ = (nest_core::VERSION, nest_store::VERSION);
    iced::application(App::new, App::update, App::view)
        .title(|_: &App| String::from("Nest — UI prototype (T0.6)")) // i18n-ok: T0.6 prototype text, replaced by the Phase 4 GUI
        .font(include_bytes!("../assets/fonts/NotoSansArabic-Regular.ttf").as_slice())
        .subscription(App::subscription)
        .window_size(Size::new(1400.0, 900.0))
        .run()
}

/// Input from either canvas implementation.
#[derive(Debug, Clone, Copy)]
pub enum CanvasEvent {
    Pan(Vector, Size),
    Zoom(f32, Point, Size),
}

/// Shared mouse handling for both canvases: drag = pan, wheel = zoom about the cursor.
pub fn canvas_input(
    last: &mut Option<Point>,
    event: &iced::Event,
    bounds: iced::Rectangle,
    cursor: mouse::Cursor,
) -> Option<CanvasEvent> {
    match event {
        iced::Event::Mouse(mouse::Event::ButtonPressed(
            mouse::Button::Left | mouse::Button::Middle,
        )) => {
            *last = cursor.position_in(bounds);
            None
        }
        iced::Event::Mouse(mouse::Event::ButtonReleased(_)) => {
            *last = None;
            None
        }
        iced::Event::Mouse(mouse::Event::CursorMoved { .. }) => {
            let (Some(prev), Some(now)) = (*last, cursor.position_in(bounds)) else {
                return None;
            };
            *last = Some(now);
            Some(CanvasEvent::Pan(now - prev, bounds.size()))
        }
        iced::Event::Mouse(mouse::Event::WheelScrolled { delta }) => {
            let p = cursor.position_in(bounds)?;
            let dy = match delta {
                mouse::ScrollDelta::Lines { y, .. } => *y,
                mouse::ScrollDelta::Pixels { y, .. } => *y / 40.0,
            };
            Some(CanvasEvent::Zoom(1.2f32.powf(dy), p, bounds.size()))
        }
        _ => None,
    }
}

#[derive(Debug, Clone)]
enum Message {
    Canvas(CanvasEvent),
    Fit,
    ToggleGpu,
    ToggleLang,
    Bench,
    Frame(Instant),
    Table(table::Msg),
}

struct App {
    scene: Arc<Scene>,
    generation: u64,
    view: View,
    canvas_size: Size,
    gpu: bool,
    lang: Lang,
    table: table::Table,
    bench: Option<Bench>,
    last_bench: Option<(f32, f32, bool)>,
}

struct Bench {
    start: Instant,
    frames: u32,
    base: View,
    worst_ms: f32,
    prev: Option<Instant>,
}

impl App {
    fn new() -> Self {
        let scene = Scene::generate(N_PARTS);
        let size = Size::new(1000.0, 560.0);
        let view = View::fit(scene.bounds, size);
        App {
            scene: Arc::new(scene),
            generation: 1,
            view,
            canvas_size: size,
            gpu: std::env::var("NEST_GPU")
                .map(|v| v != "off")
                .unwrap_or(true),
            lang: Lang::En,
            table: table::Table::new(N_ROWS),
            bench: None,
            last_bench: None,
        }
    }

    fn update(&mut self, message: Message) {
        match message {
            Message::Canvas(CanvasEvent::Pan(d, size)) => {
                self.canvas_size = size;
                self.view.pan(d);
            }
            Message::Canvas(CanvasEvent::Zoom(f, p, size)) => {
                self.canvas_size = size;
                self.view.zoom_at(f, p, size);
            }
            Message::Fit => self.view = View::fit(self.scene.bounds, self.canvas_size),
            Message::ToggleGpu => self.gpu = !self.gpu,
            Message::ToggleLang => self.lang = self.lang.other(),
            Message::Bench => {
                self.bench = Some(Bench {
                    start: Instant::now(),
                    frames: 0,
                    base: self.view,
                    worst_ms: 0.0,
                    prev: None,
                });
            }
            Message::Frame(now) => {
                if let Some(b) = &mut self.bench {
                    b.frames += 1;
                    if let Some(p) = b.prev {
                        b.worst_ms = b.worst_ms.max((now - p).as_secs_f32() * 1000.0);
                    }
                    b.prev = Some(now);
                    let t = (now - b.start).as_secs_f32();
                    // Zoom in and out and pan across all sheets while measuring.
                    let mut v = b.base;
                    v.zoom *= 1.0 + 3.0 * (t * 1.3).sin().abs();
                    v.center[0] +=
                        (t * 0.7).sin() * (self.scene.bounds.2 - self.scene.bounds.0) * 0.4;
                    self.view = v;
                    if t >= 5.0 {
                        let fps = b.frames as f32 / t;
                        self.last_bench = Some((fps, b.worst_ms, self.gpu));
                        self.view = b.base;
                        self.bench = None;
                    }
                }
            }
            Message::Table(m) => self.table.update(m),
        }
    }

    fn subscription(&self) -> Subscription<Message> {
        if self.bench.is_some() {
            window::frames().map(Message::Frame)
        } else {
            Subscription::none()
        }
    }

    fn view(&self) -> Element<'_, Message> {
        let l = self.lang;
        let toolbar = row![
            text(t(l, "app.title")).size(theme::FONT_L),
            button(text(t(l, "canvas.fit"))).on_press(Message::Fit),
            button(text(if self.gpu {
                t(l, "canvas.gpu_on")
            } else {
                t(l, "canvas.gpu_off")
            }))
            .on_press(Message::ToggleGpu),
            button(
                text(t(l, "app.language"))
                    .font(ARABIC)
                    .shaping(text::Shaping::Advanced)
            )
            .on_press(Message::ToggleLang),
            button(text(t(l, "canvas.benchmark")))
                .on_press_maybe(self.bench.is_none().then_some(Message::Bench)),
        ]
        .spacing(theme::SPACE_M)
        .padding(theme::SPACE_M)
        .align_y(iced::Alignment::Center);

        let on_event: &dyn Fn(CanvasEvent) -> Message = &Message::Canvas;
        let canvas_el: Element<'_, Message> = if self.gpu {
            shader(gpu::GpuCanvas {
                scene: &self.scene,
                generation: self.generation,
                view: self.view,
                on_event,
            })
            .width(Length::Fill)
            .height(Length::Fill)
            .into()
        } else {
            canvas(cpu::CpuCanvas {
                scene: &self.scene,
                view: self.view,
                on_event,
            })
            .width(Length::Fill)
            .height(Length::Fill)
            .into()
        };

        let arabic_sample = column![
            text("قطعة ١٢ — صفيحة ٣ من ٥") // i18n-ok: T0.6 prototype text, replaced by the Phase 4 GUI
                .font(ARABIC)
                .shaping(text::Shaping::Advanced)
                .size(theme::FONT_M),
            text("حديد S235، سماكة ٣ مم") // i18n-ok: T0.6 prototype text, replaced by the Phase 4 GUI
                .font(ARABIC)
                .shaping(text::Shaping::Advanced)
                .size(theme::FONT_M),
        ];
        let library = column![
            text(t(l, "panel.library"))
                .size(theme::FONT_L)
                .font(ARABIC)
                .shaping(text::Shaping::Advanced),
            arabic_sample,
            scrollable(
                column((0..self.scene.types.len()).map(|i| {
                    text(format!("{} {:02}", t(l, "panel.part_type"), i + 1))
                        .font(ARABIC)
                        .shaping(text::Shaping::Advanced)
                        .into()
                }))
                .spacing(theme::SPACE_S)
            ),
        ]
        .spacing(theme::SPACE_M)
        .padding(theme::SPACE_M)
        .width(220);

        let bench_line = match self.last_bench {
            Some((fps, worst, gpu)) => format!(
                "{}: {:.0} fps, {:.0} ms ({})",
                t(l, "canvas.benchmark"),
                fps,
                worst,
                if gpu { "GPU" } else { "CPU" }
            ),
            None => String::new(),
        };
        let props = column![
            text(t(l, "panel.properties"))
                .size(theme::FONT_L)
                .font(ARABIC)
                .shaping(text::Shaping::Advanced),
            text(format!(
                "{}: {}",
                t(l, "stat.placements"),
                self.scene.parts.len()
            )),
            text(format!(
                "{}: {}",
                t(l, "stat.sheets"),
                self.scene.sheets.len()
            )),
            text(format!(
                "{}: {:.3} px/mm", // i18n-ok: T0.6 prototype text, replaced by the Phase 4 GUI
                t(l, "stat.zoom"),
                self.view.zoom
            )),
            text(bench_line),
            text(t(l, "help.canvas"))
                .size(theme::FONT_S)
                .font(ARABIC)
                .shaping(text::Shaping::Advanced),
        ]
        .spacing(theme::SPACE_S)
        .padding(theme::SPACE_M)
        .width(240);

        let middle = row![
            library,
            container(canvas_el)
                .width(Length::Fill)
                .height(Length::Fill),
            props
        ]
        .height(Length::FillPortion(3));
        let table =
            container(self.table.view(l).map(Message::Table)).height(Length::FillPortion(1));
        let status = text(format!(
            "{} · {} · {}",
            t(l, "status.ready"),
            if self.gpu { "GPU" } else { "CPU" }, // i18n-ok: T0.6 prototype text, replaced by the Phase 4 GUI
            t(l, "status.prototype")
        ))
        .size(theme::FONT_S)
        .font(ARABIC)
        .shaping(text::Shaping::Advanced);
        column![
            toolbar,
            middle,
            table,
            container(status).padding(theme::SPACE_S)
        ]
        .into()
    }
}
