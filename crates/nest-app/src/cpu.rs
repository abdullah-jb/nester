//! CPU fallback canvas (`view.gpu = off`, or the tiny-skia renderer): viewport culling and level of
//! detail (parts smaller than 3 px are drawn as boxes).

use crate::scene::{Scene, View};
use iced::mouse;
use iced::widget::canvas::{self, Frame, Geometry, Path};
use iced::{Color, Rectangle, Renderer, Size, Theme};
use std::sync::Arc;

pub struct CpuCanvas<'a, M> {
    pub scene: &'a Arc<Scene>,
    pub view: View,
    pub on_event: &'a dyn Fn(crate::CanvasEvent) -> M,
}

#[derive(Default)]
pub struct DragState {
    last: Option<iced::Point>,
}

impl<M> canvas::Program<M> for CpuCanvas<'_, M> {
    type State = DragState;

    fn update(
        &self,
        state: &mut DragState,
        event: &iced::Event,
        bounds: Rectangle,
        cursor: mouse::Cursor,
    ) -> Option<canvas::Action<M>> {
        crate::canvas_input(&mut state.last, event, bounds, cursor)
            .map(|e| canvas::Action::publish((self.on_event)(e)).and_capture())
    }

    fn draw(
        &self,
        _state: &DragState,
        renderer: &Renderer,
        _theme: &Theme,
        bounds: Rectangle,
        _cursor: mouse::Cursor,
    ) -> Vec<Geometry> {
        let size = bounds.size();
        let mut frame = Frame::new(renderer, size);
        let v = self.view;
        let visible = |p: [f32; 2], r: f32, size: Size| {
            let s = v.to_screen(p, size);
            let rr = r * v.zoom;
            s.x + rr >= 0.0 && s.y + rr >= 0.0 && s.x - rr <= size.width && s.y - rr <= size.height
        };
        for sh in &self.scene.sheets {
            let a = v.to_screen(sh.pos, size);
            let b = v.to_screen([sh.pos[0] + sh.scale[0], sh.pos[1] + sh.scale[1]], size);
            let r = Rectangle::new(
                iced::Point::new(a.x.min(b.x), a.y.min(b.y)),
                Size::new((b.x - a.x).abs(), (b.y - a.y).abs()),
            );
            frame.fill_rectangle(r.position(), r.size(), Color::from_rgb(0.86, 0.87, 0.89));
        }
        for p in &self.scene.parts {
            let Some(t) = self.scene.types.get(p.kind as usize) else {
                continue;
            };
            if !visible(p.pos, t.radius, size) {
                continue;
            }
            let color = Color::from_rgba(t.color[0], t.color[1], t.color[2], t.color[3]);
            let rpx = t.radius * v.zoom;
            if rpx < 3.0 {
                let c = v.to_screen(p.pos, size);
                let d = (rpx * 2.0).max(1.0);
                frame.fill_rectangle(
                    iced::Point::new(c.x - d / 2.0, c.y - d / 2.0),
                    Size::new(d, d),
                    color,
                );
                continue;
            }
            let (s, c) = p.angle.sin_cos();
            let path = Path::new(|b| {
                for (i, q) in t.outline.iter().enumerate() {
                    let w = [
                        p.pos[0] + c * q[0] - s * q[1],
                        p.pos[1] + s * q[0] + c * q[1],
                    ];
                    let sp = v.to_screen(w, size);
                    if i == 0 {
                        b.move_to(sp);
                    } else {
                        b.line_to(sp);
                    }
                }
                b.close();
            });
            frame.fill(&path, color);
        }
        vec![frame.into_geometry()]
    }

    fn mouse_interaction(
        &self,
        state: &DragState,
        _bounds: Rectangle,
        _cursor: mouse::Cursor,
    ) -> mouse::Interaction {
        if state.last.is_some() {
            mouse::Interaction::Grabbing
        } else {
            mouse::Interaction::Grab
        }
    }
}
