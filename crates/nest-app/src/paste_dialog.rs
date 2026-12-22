//! Pasting job-table values from a spreadsheet: the column-mapping step (PLAN §11.5, T4.4).

use crate::app::{App, Field, Message, Modal, ToastKind};
use crate::icons;
use crate::theme::{self, Btn};
use crate::view::{Choice, styled_pick};
use crate::widgets::{Ctx, body, icon, mini_button, muted, strong, text_button};
use iced::widget::{Space, checkbox, column, container, row, scrollable, text};
use iced::{Alignment, Element, Length};
use nest_core::commands::{Command, ItemEdit};
use nest_core::paste::{self, Mapping, Role};

/// Rows shown in the preview.
const PREVIEW: usize = 6;

/// An open paste waiting for its columns to be confirmed.
pub struct PasteState {
    table: Vec<Vec<String>>,
    mapping: Mapping,
    remember: bool,
}

/// Messages of the dialog.
#[derive(Debug, Clone)]
pub enum PasteMsg {
    /// Read the clipboard.
    Start,
    /// The clipboard content.
    Text(Option<String>),
    Column(usize, Role),
    Header(bool),
    Remember(bool),
    Apply,
}

/// What applying a mapping would do.
struct Plan {
    commands: Vec<Command>,
    /// Item uids whose values change.
    touched: Vec<u64>,
    /// Rows that found a part.
    matched: usize,
    /// Rows that found none, had no usable value or named an unknown material.
    missed: usize,
}

fn plan(app: &App, table: &[Vec<String>], mapping: &Mapping) -> Plan {
    let (rows, mut missed) = paste::rows(table, mapping);
    // later rows win, so work on one edited copy per item
    let mut after = app.doc.job.items.clone();
    let mut matched = 0;
    for r in &rows {
        let material = r.material.as_ref().and_then(|m| {
            app.settings
                .materials
                .iter()
                .map(|x| x.label())
                .find(|l| l.to_lowercase() == m.to_lowercase())
        });
        if r.material.is_some() && material.is_none() {
            missed += 1;
        }
        let mut found = false;
        for it in after.iter_mut() {
            if paste::name_key(&it.name) != r.key {
                continue;
            }
            found = true;
            it.qty = r.qty.unwrap_or(it.qty);
            it.priority = r.priority.unwrap_or(it.priority);
            if material.is_some() {
                it.material.clone_from(&material);
            }
        }
        if found {
            matched += 1;
        } else {
            missed += 1;
        }
    }
    let mut commands = Vec::new();
    let mut touched = Vec::new();
    for (old, new) in app.doc.job.items.iter().zip(&after) {
        let edits = [
            ItemEdit::Qty(new.qty),
            ItemEdit::Priority(new.priority),
            ItemEdit::Material(new.material.clone()),
        ];
        for edit in edits {
            if edit.changes(old) {
                touched.push(old.uid);
                commands.push(Command::SetItem {
                    uid: old.uid,
                    edit,
                    old: None,
                });
            }
        }
    }
    touched.dedup();
    Plan {
        commands,
        touched,
        matched,
        missed,
    }
}

impl App {
    pub(crate) fn update_paste(&mut self, m: PasteMsg) -> iced::Task<Message> {
        match m {
            PasteMsg::Start => {
                return iced::clipboard::read().map(|t| Message::Paste(PasteMsg::Text(t)));
            }
            PasteMsg::Text(text) => self.pasted(text.as_deref().unwrap_or("")),
            PasteMsg::Column(i, role) => {
                if let Some(p) = &mut self.paste {
                    p.mapping.assign(i, role);
                }
            }
            PasteMsg::Header(on) => {
                if let Some(p) = &mut self.paste {
                    p.mapping.header = on;
                }
            }
            PasteMsg::Remember(on) => {
                if let Some(p) = &mut self.paste {
                    p.remember = on;
                }
            }
            PasteMsg::Apply => {
                if let Some(p) = self.paste.take() {
                    self.modal = None;
                    let saved = p.remember.then(|| p.mapping.clone());
                    if saved.is_some() {
                        self.settings.paste_mapping = saved;
                        self.save_settings();
                    }
                    self.apply_paste(&p.table, &p.mapping);
                }
            }
        }
        iced::Task::none()
    }

    /// Applies at once when the user asked not to be asked and the columns still fit, else asks.
    fn pasted(&mut self, text: &str) {
        let table = paste::table(text);
        if table.is_empty() {
            let m = self
                .i18n
                .ta("toast-paste-none", &[("missed", 0usize.into())]);
            self.toast(ToastKind::Warning, m, None);
            return;
        }
        let saved = self
            .settings
            .paste_mapping
            .clone()
            .filter(|m| m.usable() && m.columns.len() == paste::width(&table));
        if let Some(mapping) = &saved
            && plan(self, &table, mapping).matched > 0
        {
            self.apply_paste(&table, mapping);
            return;
        }
        let mapping = saved.unwrap_or_else(|| paste::guess(&table));
        self.paste = Some(PasteState {
            table,
            mapping,
            remember: false,
        });
        self.modal = Some(Modal::Paste);
    }

    fn apply_paste(&mut self, table: &[Vec<String>], mapping: &Mapping) {
        let p = plan(self, table, mapping);
        if p.matched == 0 {
            let m = self
                .i18n
                .ta("toast-paste-none", &[("missed", p.missed.into())]);
            self.toast(ToastKind::Warning, m, None);
            return;
        }
        for uid in &p.touched {
            self.bufs.remove(&Field::ItemQty(*uid));
            self.bufs.remove(&Field::ItemPriority(*uid));
        }
        // one undo step for the whole paste
        if !p.commands.is_empty() {
            self.exec(Command::Batch {
                commands: p.commands,
            });
        }
        let m = self.i18n.ta(
            "toast-paste-qty",
            &[("n", p.touched.len().into()), ("missed", p.missed.into())],
        );
        let kind = if p.missed > 0 {
            ToastKind::Warning
        } else {
            ToastKind::Success
        };
        self.toast(kind, m, None);
    }
}

/// The mapping dialog.
pub fn view<'a>(app: &'a App, c: Ctx<'a>) -> Element<'a, Message> {
    let t = c.t;
    let Some(p) = &app.paste else {
        return Space::new().into();
    };
    let roles: Vec<Choice<Role>> = Role::ALL
        .iter()
        .map(|r| Choice(*r, c.tr(&format!("col-{}", r.key())))) // i18n-ok: key
        .collect();
    let mut head = row![].spacing(theme::S2);
    for (i, role) in p.mapping.columns.iter().enumerate() {
        let selected = roles.iter().find(|r| r.0 == *role).cloned();
        head = head.push(
            styled_pick(c, roles.clone(), selected, move |r: Choice<Role>| {
                Message::Paste(PasteMsg::Column(i, r.0))
            })
            .width(140),
        );
    }
    let mut preview = column![head].spacing(4);
    for (k, cells) in p.table.iter().take(PREVIEW).enumerate() {
        let header = k == 0 && p.mapping.header;
        let mut line = row![].spacing(theme::S2);
        for i in 0..p.mapping.columns.len() {
            let cell = cells.get(i).cloned().unwrap_or_default();
            line = line.push(
                container(
                    text(cell)
                        .size(theme::FONT_M)
                        .color(if header { t.muted } else { t.text })
                        .wrapping(iced::widget::text::Wrapping::None),
                )
                .width(140)
                .padding([2, 6])
                .clip(true),
            );
        }
        preview = preview.push(line);
    }
    let result = plan(app, &p.table, &p.mapping);
    let ready = p.mapping.usable() && result.matched > 0;
    let col = column![
        row![
            icon(icons::LIST, 20.0, t.accent),
            strong(c.tr("paste-title"), theme::FONT_XL),
            Space::new().width(Length::Fill),
            mini_button(c, icons::X, Message::CloseModal, t.muted, c.tr("close"))
        ]
        .spacing(theme::S3)
        .align_y(Alignment::Center),
        muted(c, c.tr("paste-help")),
        scrollable(preview)
            .direction(scrollable::Direction::Horizontal(
                scrollable::Scrollbar::new()
            ))
            .width(Length::Fill),
        checkbox(p.mapping.header)
            .label(c.tr("paste-header"))
            .on_toggle(|v| Message::Paste(PasteMsg::Header(v)))
            .size(16)
            .text_size(theme::FONT_M),
        checkbox(p.remember)
            .label(c.tr("paste-remember"))
            .on_toggle(|v| Message::Paste(PasteMsg::Remember(v)))
            .size(16)
            .text_size(theme::FONT_M),
        body(c.i.ta(
            "paste-matches",
            &[
                ("n", result.matched.into()),
                ("missed", result.missed.into())
            ]
        )),
        Space::new().height(Length::Fill),
        row![
            Space::new().width(Length::Fill),
            text_button(c, c.tr("cancel"), Some(Message::CloseModal), Btn::Secondary),
            text_button(
                c,
                c.tr("paste-apply"),
                ready.then_some(Message::Paste(PasteMsg::Apply)),
                Btn::Primary
            ),
        ]
        .spacing(theme::S2),
    ]
    .spacing(theme::S3);
    container(col).padding(theme::S6).into()
}
