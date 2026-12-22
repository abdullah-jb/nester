//! Multi-selection in the parts panel and batch edit (PLAN §11.5, T4.4).

use crate::app::{App, Field, Message};
use crate::icons;
use crate::theme::{self, Btn};
use crate::view::{Choice, rotation_label};
use crate::widgets::{Ctx, field, mini_button, muted, strong, text_button};
use iced::widget::{column, container, pick_list, row, text_input};
use iced::{Alignment, Element, Length};
use nest_core::commands::{Command, ItemEdit};
use nest_core::project::{GrainChoice, JobItem};
use nest_core::settings::Rotation;

/// Messages of the selection and the batch bar.
#[derive(Debug, Clone)]
pub enum BatchMsg {
    ApplyQty,
    ApplyPriority,
    Rotation(Option<Rotation>),
    Material(Option<String>),
    Grain(GrainChoice),
    Skip(bool),
    Remove,
    SelectAll,
    Clear,
}

impl App {
    /// Whether the search box shows this item.
    pub(crate) fn matches_filter(&self, it: &JobItem) -> bool {
        let f = self
            .bufs
            .get(&Field::Filter)
            .map(|f| f.to_lowercase())
            .unwrap_or_default();
        f.is_empty() || it.name.to_lowercase().contains(&f) || it.source.to_lowercase().contains(&f)
    }

    /// A click on a row: Ctrl adds or removes it, Shift selects the range from the current row,
    /// a plain click selects only it.
    pub(crate) fn click_item(&mut self, uid: u64) {
        if self.mods.command() {
            if self.multi.is_empty() {
                self.multi.extend(self.selected);
            }
            if !self.multi.remove(&uid) {
                self.multi.insert(uid);
            }
            self.selected = self.multi.contains(&uid).then_some(uid).or(self.selected);
        } else if self.mods.shift() && self.selected.is_some() {
            let shown: Vec<u64> = self
                .doc
                .job
                .items
                .iter()
                .filter(|i| self.matches_filter(i))
                .map(|i| i.uid)
                .collect();
            let at = |u| shown.iter().position(|x| *x == u);
            if let (Some(a), Some(b)) = (self.selected.and_then(at), at(uid)) {
                self.multi = shown[a.min(b)..=a.max(b)].iter().copied().collect();
            }
        } else {
            self.multi.clear();
            self.selected = (self.selected != Some(uid)).then_some(uid);
        }
    }

    /// Selected uids that still exist, in table order.
    fn batch_uids(&self) -> Vec<u64> {
        self.doc
            .job
            .items
            .iter()
            .map(|i| i.uid)
            .filter(|u| self.multi.contains(u))
            .collect()
    }

    /// One edit on every selected part, as one undo step.
    fn batch_edit(&mut self, edit: ItemEdit) {
        let uids = self.batch_uids();
        let commands: Vec<Command> = self
            .doc
            .job
            .items
            .iter()
            .filter(|i| uids.contains(&i.uid) && edit.changes(i))
            .map(|i| Command::SetItem {
                uid: i.uid,
                edit: edit.clone(),
                old: None,
            })
            .collect();
        for u in uids {
            self.bufs.remove(&Field::ItemQty(u));
            self.bufs.remove(&Field::ItemPriority(u));
        }
        if !commands.is_empty() {
            self.exec(Command::Batch { commands });
        }
    }

    fn batch_number(&self, f: Field) -> Option<f64> {
        self.bufs
            .get(&f)
            .and_then(|s| s.trim().replace(',', ".").parse::<f64>().ok())
    }

    pub(crate) fn update_batch(&mut self, m: BatchMsg) {
        match m {
            BatchMsg::ApplyQty => {
                if let Some(q) = self
                    .batch_number(Field::BatchQty)
                    .filter(|q| (1.0..=1e6).contains(q))
                {
                    self.batch_edit(ItemEdit::Qty(q as u32));
                }
            }
            BatchMsg::ApplyPriority => {
                if let Some(p) = self
                    .batch_number(Field::BatchPriority)
                    .filter(|p| p.abs() <= 1000.0)
                {
                    self.batch_edit(ItemEdit::Priority(p as i32));
                }
            }
            BatchMsg::Rotation(r) => self.batch_edit(ItemEdit::Rotation(r)),
            BatchMsg::Material(m) => self.batch_edit(ItemEdit::Material(m)),
            BatchMsg::Grain(g) => self.batch_edit(ItemEdit::Grain(g)),
            BatchMsg::Skip(s) => self.batch_edit(ItemEdit::Skip(s)),
            BatchMsg::Remove => {
                let uids = self.batch_uids();
                if !uids.is_empty() {
                    self.exec(Command::RemoveItems {
                        uids,
                        old_items: Vec::new(),
                        old_solution: None,
                    });
                }
                self.clear_multi();
            }
            BatchMsg::SelectAll => {
                self.multi = self
                    .doc
                    .job
                    .items
                    .iter()
                    .filter(|i| self.matches_filter(i))
                    .map(|i| i.uid)
                    .collect();
            }
            BatchMsg::Clear => self.clear_multi(),
        }
    }

    pub(crate) fn clear_multi(&mut self) {
        self.multi.clear();
        self.bufs.remove(&Field::BatchQty);
        self.bufs.remove(&Field::BatchPriority);
    }

    /// The bar shown over the list while several parts are selected.
    pub(crate) fn batch_bar<'a>(&'a self, c: Ctx<'a>) -> Element<'a, Message> {
        let t = c.t;
        let number = |f: Field, msg: BatchMsg| {
            let value = self.bufs.get(&f).cloned().unwrap_or_default();
            text_input("", &value)
                .on_input(move |s| Message::Edit(f.clone(), s))
                .on_submit(Message::Batch(msg))
                .size(theme::FONT_M)
                .padding([5, 8])
                .width(64)
                .style(theme::input(t))
        };
        let apply = |msg: BatchMsg| {
            mini_button(
                c,
                icons::CHECK,
                Message::Batch(msg),
                t.accent,
                c.tr("batch-apply"),
            )
        };
        let mut rots: Vec<Choice<Option<Rotation>>> = vec![Choice(None, c.tr("from-job"))];
        rots.extend(
            Rotation::ALL
                .iter()
                .map(|r| Choice(Some(*r), rotation_label(c, *r))),
        );
        let mut mats: Vec<Choice<Option<String>>> = vec![Choice(None, c.tr("from-job"))];
        mats.extend(
            self.settings
                .materials
                .iter()
                .map(|m| Choice(Some(m.label()), m.label())),
        );
        let mut numbers = row![field(
            c,
            c.tr("qty"),
            row![
                number(Field::BatchQty, BatchMsg::ApplyQty),
                apply(BatchMsg::ApplyQty)
            ]
            .spacing(2)
            .align_y(Alignment::Center)
        )]
        .spacing(theme::S3);
        if c.advanced {
            numbers = numbers.push(field(
                c,
                c.tr("item-priority"),
                row![
                    number(Field::BatchPriority, BatchMsg::ApplyPriority),
                    apply(BatchMsg::ApplyPriority)
                ]
                .spacing(2)
                .align_y(Alignment::Center),
            ));
        }
        let mut picks = row![
            field(
                c,
                c.tr("item-rotation"),
                pick_list(rots, None::<Choice<Option<Rotation>>>, |r| {
                    Message::Batch(BatchMsg::Rotation(r.0))
                })
                .placeholder("…") // i18n-ok: symbol
                .text_size(theme::FONT_S)
                .padding([4, 8])
                .style(theme::pick(t, None::<&String>))
                .menu_style(theme::menu(t))
                .width(Length::Fill)
            ),
            field(
                c,
                c.tr("item-material"),
                pick_list(mats, None::<Choice<Option<String>>>, |m| {
                    Message::Batch(BatchMsg::Material(m.0))
                })
                .placeholder("…") // i18n-ok: symbol
                .text_size(theme::FONT_S)
                .padding([4, 8])
                .style(theme::pick(t, None::<&String>))
                .menu_style(theme::menu(t))
                .width(Length::Fill)
            ),
        ]
        .spacing(theme::S2);
        if self.settings.features.grain {
            let grains: Vec<Choice<GrainChoice>> = GrainChoice::ALL
                .iter()
                .map(|g| {
                    let key = match g {
                        GrainChoice::None => "grain-none",
                        GrainChoice::ZeroOr180 => "grain-0-180",
                        GrainChoice::Fixed => "grain-fixed",
                    };
                    Choice(*g, c.tr(key))
                })
                .collect();
            picks = picks.push(field(
                c,
                c.tr("item-grain"),
                pick_list(grains, None::<Choice<GrainChoice>>, |g| {
                    Message::Batch(BatchMsg::Grain(g.0))
                })
                .placeholder("…") // i18n-ok: symbol
                .text_size(theme::FONT_S)
                .padding([4, 8])
                .style(theme::pick(t, None::<&String>))
                .menu_style(theme::menu(t)),
            ));
        }
        let button = |key: &str, msg: BatchMsg, kind: Btn| {
            text_button(c, c.tr(key), Some(Message::Batch(msg)), kind)
        };
        let col = column![
            row![
                strong(
                    c.i.ta("batch-selected", &[("n", self.batch_uids().len().into())]),
                    theme::FONT_M
                )
                .width(Length::Fill),
                button("batch-all", BatchMsg::SelectAll, Btn::Ghost),
                button("batch-clear", BatchMsg::Clear, Btn::Ghost),
            ]
            .align_y(Alignment::Center),
            numbers,
            picks,
            row![
                button("item-include", BatchMsg::Skip(false), Btn::Secondary),
                button("item-skip", BatchMsg::Skip(true), Btn::Secondary),
                button("tip-remove", BatchMsg::Remove, Btn::Danger),
            ]
            .spacing(theme::S2),
            muted(c, c.tr("batch-help")),
        ]
        .spacing(theme::S2);
        container(col)
            .padding(theme::S2)
            .width(Length::Fill)
            .style(theme::card(t))
            .into()
    }
}
