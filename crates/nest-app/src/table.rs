//! Virtual job table: only the visible rows are built; every row has an editable quantity.

use crate::i18n::{Lang, t};
use crate::theme;
use iced::widget::{column, row, scrollable, space, text, text_input};
use iced::{Element, Length};

#[derive(Debug, Clone)]
pub enum Msg {
    Scrolled(scrollable::Viewport),
    Qty(usize, String),
    Name(usize, String),
}

pub struct Row {
    code: String,
    name: String,
    qty: String,
    material: &'static str,
}

pub struct Table {
    rows: Vec<Row>,
    offset: f32,
    height: f32,
}

impl Table {
    pub fn new(n: usize) -> Self {
        let mats = ["S235 3 mm", "S235 5 mm", "Inox 2 mm", "Alu 4 mm"];
        let rows = (0..n)
            .map(|i| Row {
                code: format!("P-{:04}", i + 1),
                name: format!("Bracket {}", i + 1),
                qty: ((i * 7) % 40 + 1).to_string(),
                material: mats[i % mats.len()],
            })
            .collect();
        Table {
            rows,
            offset: 0.0,
            height: 240.0,
        }
    }

    pub fn update(&mut self, m: Msg) {
        match m {
            Msg::Scrolled(v) => {
                self.offset = v.absolute_offset().y;
                self.height = v.bounds().height;
            }
            Msg::Qty(i, s) => {
                if let Some(r) = self
                    .rows
                    .get_mut(i)
                    .filter(|_| s.chars().all(|c| c.is_ascii_digit()) && s.len() <= 6)
                {
                    r.qty = s;
                }
            }
            Msg::Name(i, s) => {
                if let Some(r) = self.rows.get_mut(i) {
                    r.name = s;
                }
            }
        }
    }

    pub fn view(&self, l: Lang) -> Element<'_, Msg> {
        let h = theme::ROW_HEIGHT;
        let first = ((self.offset / h).floor() as usize).min(self.rows.len());
        let count = ((self.height / h).ceil() as usize + 2).min(self.rows.len() - first);
        let header = row![
            text(t(l, "table.code")).width(90),
            text(t(l, "table.name")).width(Length::Fill),
            text(t(l, "table.qty")).width(90),
            text(t(l, "table.material")).width(140),
            text(format!("{} {}", self.rows.len(), t(l, "table.rows"))).width(90),
        ]
        .spacing(theme::SPACE_M)
        .padding(theme::SPACE_S);
        let mut body = column![space().height(first as f32 * h)];
        for (i, r) in self.rows.iter().enumerate().skip(first).take(count) {
            body = body.push(
                row![
                    text(&r.code).width(90),
                    text_input("", &r.name)
                        .on_input(move |s| Msg::Name(i, s))
                        .width(Length::Fill),
                    text_input("0", &r.qty)
                        .on_input(move |s| Msg::Qty(i, s))
                        .width(90),
                    text(r.material).width(140),
                    space().width(90),
                ]
                .spacing(theme::SPACE_M)
                .height(h),
            );
        }
        body = body.push(space().height((self.rows.len() - first - count) as f32 * h));
        column![
            header,
            scrollable(body.padding(theme::SPACE_S))
                .on_scroll(Msg::Scrolled)
                .height(Length::Fill)
        ]
        .into()
    }
}
