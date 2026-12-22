//! The wide parts table under the canvas (PLAN §11.1, §11.5): one row per part of the job, edited in
//! place, with chosen columns, multi-selection and a right-click menu. Only the rows on screen are
//! built, so a job with thousands of parts stays quick.

use crate::app::{App, CanvasMode, Field, Grip, Message};
use crate::batch::BatchMsg;
use crate::icons;
use crate::library_ui::{LibMsg, Reply};
use crate::scene::Camera;
use crate::sheet_canvas::Thumb;
use crate::theme::{self, Btn};
use crate::view::{Choice, resize_handle, rotation_label};
use crate::widgets::{Ctx, icon, icon_button, muted, num_input, strong, tip};
use iced::widget::{
    Space, button, canvas, checkbox, column, container, mouse_area, opaque, pick_list, row,
    scrollable, stack, text, text_input,
};
use iced::{Alignment, Element, Length, Padding};
use nest_core::model::Id;
use nest_core::project::{GrainChoice, JobItem};
use nest_core::settings::Rotation;
use std::collections::{HashMap, HashSet};

/// Row height.
const ROW: f32 = 30.0;
/// The bar above the columns: title, search and buttons.
const TITLE_H: f32 = 40.0;
/// The column names.
const HEAD_H: f32 = 22.0;
/// The panel beside the rows (selection, one part, or the column list).
const SIDE_W: f32 = 340.0;
/// The right-click menu.
const MENU_W: f32 = 240.0;
const MENU_ITEM_H: f32 = 28.0;
/// Rows built above and below the visible ones.
const OVERSCAN: usize = 4;

/// A column of the table, in display order.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Col {
    Status,
    Picture,
    Code,
    Name,
    Material,
    Qty,
    Placed,
    Left,
    Priority,
    Rotation,
    Grain,
    Notes,
}

impl Col {
    pub const ALL: [Col; 12] = [
        Col::Status,
        Col::Picture,
        Col::Code,
        Col::Name,
        Col::Material,
        Col::Qty,
        Col::Placed,
        Col::Left,
        Col::Priority,
        Col::Rotation,
        Col::Grain,
        Col::Notes,
    ];

    /// Stable name kept in `settings.json`.
    pub fn id(self) -> &'static str {
        match self {
            Col::Status => "status",
            Col::Picture => "picture",
            Col::Code => "code",
            Col::Name => "name",
            Col::Material => "material",
            Col::Qty => "qty",
            Col::Placed => "placed",
            Col::Left => "left",
            Col::Priority => "priority",
            Col::Rotation => "rotation",
            Col::Grain => "grain",
            Col::Notes => "notes",
        }
    }

    fn label(self, c: Ctx) -> String {
        match self {
            Col::Status => c.tr("tcol-status"),
            Col::Picture => c.tr("tcol-picture"),
            Col::Code => c.tr("tcol-code"),
            Col::Name => c.tr("item-name"),
            Col::Material => c.tr("item-material"),
            Col::Qty => c.tr("qty"),
            Col::Placed => c.tr("tcol-placed"),
            Col::Left => c.tr("tcol-left"),
            Col::Priority => c.tr("item-priority"),
            Col::Rotation => c.tr("item-rotation"),
            Col::Grain => c.tr("item-grain"),
            Col::Notes => c.tr("tcol-notes"),
        }
    }

    fn width(self) -> Length {
        match self {
            Col::Status => Length::Fixed(24.0),
            Col::Picture => Length::Fixed(28.0),
            Col::Code => Length::Fixed(84.0),
            Col::Name => Length::FillPortion(3),
            Col::Material => Length::Fixed(196.0),
            Col::Qty => Length::Fixed(64.0),
            Col::Placed => Length::Fixed(52.0),
            Col::Left => Length::Fixed(52.0),
            Col::Priority => Length::Fixed(60.0),
            Col::Rotation => Length::Fixed(172.0),
            Col::Grain => Length::Fixed(110.0),
            Col::Notes => Length::FillPortion(2),
        }
    }
}

#[derive(Debug, Clone)]
pub enum TableMsg {
    /// `true`: show the parts as a table instead of the side list; `false`: go back to the list.
    Show(bool),
    /// Table on or off, leaving the side list as it is.
    Toggle,
    /// Scroll offset and visible height of the rows.
    Scrolled(f32, f32),
    /// The right-click menu of one part.
    Menu(Option<u64>),
    /// The list of columns.
    Columns(bool),
    Column(Col, bool),
    /// All settings of one part, beside the table.
    Details(Option<u64>),
    /// Show the part on the canvas.
    Open(u64),
}

#[derive(Default)]
pub struct TableState {
    scroll: f32,
    view_h: f32,
    menu: Option<u64>,
    choosing: bool,
    details: Option<u64>,
    /// Code and notes of the library parts in the job.
    info: HashMap<Id, (String, String)>,
    asked: HashSet<Id>,
}

impl TableState {
    /// The library changed: read codes and notes again.
    pub fn forget_parts(&mut self) {
        self.asked.clear();
    }

    /// Closes the menu or the column list; `true` if one was open.
    pub fn close_popups(&mut self) -> bool {
        let open = self.menu.is_some() || self.choosing;
        self.menu = None;
        self.choosing = false;
        open
    }

    pub fn set_info(&mut self, rows: Vec<(Id, String, String)>) {
        for (id, code, notes) in rows {
            self.info.insert(id, (code, notes));
        }
    }
}

/// The rows to build: from the scroll offset and height, with a few spare on both sides.
fn rows_in_view(scroll: f32, view_h: f32, n: usize) -> (usize, usize) {
    let max = (n as f32 * ROW - view_h).max(0.0);
    let top = scroll.clamp(0.0, max);
    let first = ((top / ROW) as usize).saturating_sub(OVERSCAN);
    let last = ((top + view_h) / ROW).ceil() as usize + OVERSCAN;
    (first.min(n), last.min(n))
}

fn table(m: TableMsg) -> Message {
    Message::Table(m)
}

impl App {
    /// Columns that can be shown with the current settings.
    fn offered_columns(&self) -> Vec<Col> {
        Col::ALL
            .into_iter()
            .filter(|col| match col {
                Col::Picture => self.settings.perf.thumbnails,
                Col::Priority => self.advanced(),
                Col::Grain => self.settings.features.grain,
                _ => true,
            })
            .collect()
    }

    fn shown_columns(&self) -> Vec<Col> {
        let hidden = &self.settings.layout.table_hidden;
        self.offered_columns()
            .into_iter()
            .filter(|col| *col == Col::Name || !hidden.iter().any(|h| h == col.id()))
            .collect()
    }

    pub(crate) fn update_table(&mut self, m: TableMsg) {
        match m {
            TableMsg::Show(on) => {
                self.settings.layout.parts_table = on;
                self.settings.layout.parts_panel = !on;
                self.table.close_popups();
                self.save_settings();
            }
            TableMsg::Toggle => {
                self.settings.layout.parts_table = !self.settings.layout.parts_table;
                self.table.close_popups();
                self.save_settings();
            }
            TableMsg::Scrolled(y, h) => {
                self.table.scroll = y;
                self.table.view_h = h;
                self.table.menu = None;
            }
            TableMsg::Menu(uid) => {
                self.table.choosing = false;
                self.table.menu = uid;
            }
            TableMsg::Columns(on) => {
                self.table.menu = None;
                self.table.choosing = on;
            }
            TableMsg::Column(col, on) => {
                let hidden = &mut self.settings.layout.table_hidden;
                hidden.retain(|h| h != col.id());
                if !on {
                    hidden.push(col.id().to_string());
                }
                self.save_settings();
            }
            TableMsg::Details(uid) => {
                self.table.menu = None;
                self.table.choosing = false;
                self.table.details = uid;
                if uid.is_some() {
                    self.clear_multi();
                    self.selected = uid;
                }
            }
            TableMsg::Open(uid) => {
                self.table.menu = None;
                self.open_part(uid);
            }
        }
    }

    /// The part on the canvas, in the parts view, zoomed to it.
    fn open_part(&mut self, uid: u64) {
        let Some(idx) = self.doc.job.items.iter().position(|i| i.uid == uid) else {
            return;
        };
        self.clear_multi();
        self.selected = Some(uid);
        self.canvas_mode = CanvasMode::Parts;
        self.fit_pending = false;
        self.rebuild_scene();
        if let Some(p) = self.scene.parts.iter().find(|p| p.item == idx) {
            let b = p.bbox;
            let margin = (b.max.x - b.min.x).max(b.max.y - b.min.y) * 0.4;
            self.camera = Camera::fit(
                b.grow(margin),
                self.canvas_size.width,
                self.canvas_size.height,
            );
        }
    }

    /// Asks the library for the codes and notes the table is missing.
    pub(crate) fn load_part_info(&mut self) {
        if !self.settings.layout.parts_table || self.store.is_none() {
            return;
        }
        let mut ids: Vec<Id> = self
            .doc
            .job
            .items
            .iter()
            .filter_map(|i| i.part.as_ref().map(|p| p.part_id.clone()))
            .filter(|id| !self.table.asked.contains(id))
            .collect();
        ids.sort();
        ids.dedup();
        if ids.is_empty() {
            return;
        }
        self.table.asked.extend(ids.iter().cloned());
        self.request(move |s| {
            // a part that was deleted from the library simply has no code
            let rows = ids
                .iter()
                .filter_map(|id| s.part(id).ok())
                .map(|p| (p.id, p.code.unwrap_or_default(), p.notes))
                .collect();
            Ok(Reply::PartInfo(rows))
        });
    }

    /// The table with its handle, or nothing when it is hidden.
    pub(crate) fn parts_table<'a>(&'a self, c: Ctx<'a>) -> Option<Element<'a, Message>> {
        if !self.settings.layout.parts_table {
            return None;
        }
        let t = c.t;
        let height = self.settings.layout.table_height;
        let shown: Vec<usize> = (0..self.doc.job.items.len())
            .filter(|i| self.matches_filter(&self.doc.job.items[*i]))
            .collect();
        let columns = self.shown_columns();
        let mut body = column![self.table_title(c)];
        if self.doc.job.items.is_empty() {
            body = body.push(
                container(muted(c, c.tr("parts-empty")))
                    .center_x(Length::Fill)
                    .center_y(Length::Fill),
            );
        } else {
            let mut grid = column![self.table_head(c, &columns)].width(Length::Fill);
            grid = grid.push(if shown.is_empty() {
                container(muted(c, c.tr("table-no-match")))
                    .padding(theme::S3)
                    .height(Length::Fill)
                    .into()
            } else {
                self.table_rows(c, &columns, &shown)
            });
            let mut content = row![grid].height(Length::Fill);
            if let Some(side) = self.table_side(c) {
                content = content.push(
                    container(
                        scrollable(container(side).padding(theme::S2).width(Length::Fill))
                            .height(Length::Fill),
                    )
                    .width(SIDE_W)
                    .height(Length::Fill)
                    .style(theme::card(t)),
                );
            }
            body = body.push(content);
        }
        let panel = container(body)
            .width(Length::Fill)
            .height(height)
            .style(theme::panel(t));
        let panel: Element<'a, Message> = match self.table_menu(c, &shown, height) {
            Some(menu) => stack![panel, menu].into(),
            None => panel.into(),
        };
        Some(column![resize_handle(c, Grip::Table), panel].into())
    }

    fn table_title<'a>(&'a self, c: Ctx<'a>) -> Element<'a, Message> {
        let t = c.t;
        let filter = self.bufs.get(&Field::Filter).cloned().unwrap_or_default();
        let has = !self.doc.job.items.is_empty();
        let search = text_input(&c.tr("parts-search"), &filter)
            .on_input(|s| Message::Edit(Field::Filter, s))
            .icon(text_input::Icon {
                font: theme::ICONS,
                code_point: icons::SEARCH,
                size: Some(13.0.into()),
                spacing: 8.0,
                side: text_input::Side::Left,
            })
            .size(theme::FONT_M)
            .padding([4, 8])
            .width(240)
            .style(theme::input(t));
        row![
            strong(c.tr("parts-title"), theme::FONT_L),
            muted(
                c,
                c.i.ta(
                    "parts-count",
                    &[
                        ("parts", self.doc.job.items.len().into()),
                        ("pieces", self.doc.job.pieces().into())
                    ]
                )
            ),
            search,
            Space::new().width(Length::Fill),
            icon_button(
                c,
                icons::FILE_PLUS,
                Some(Message::PickFiles),
                c.tr("tip-import")
            ),
            icon_button(
                c,
                icons::LIST,
                has.then_some(Message::Paste(crate::paste_dialog::PasteMsg::Start)),
                c.tr("tip-paste-qty")
            ),
            icon_button(
                c,
                icons::TRASH_2,
                has.then_some(Message::ClearJob),
                c.tr("tip-clear")
            ),
            icon_button(
                c,
                icons::COLUMNS_3,
                Some(table(TableMsg::Columns(!self.table.choosing))),
                c.tr("tip-columns")
            ),
            icon_button(
                c,
                icons::PANEL_LEFT,
                Some(table(TableMsg::Show(false))),
                c.tr("tip-table-side")
            ),
            icon_button(c, icons::X, Some(table(TableMsg::Toggle)), c.tr("close")),
        ]
        .spacing(theme::S2)
        .padding([0.0, theme::S3])
        .height(TITLE_H)
        .align_y(Alignment::Center)
        .into()
    }

    fn table_head<'a>(&'a self, c: Ctx<'a>, columns: &[Col]) -> Element<'a, Message> {
        let mut r = row![].spacing(theme::S2).align_y(Alignment::Center);
        for col in columns {
            let label = match col {
                Col::Status | Col::Picture => String::new(),
                _ => col.label(c),
            };
            r = r.push(
                container(
                    text(label)
                        .size(theme::FONT_XS)
                        .font(theme::INTER_SEMIBOLD)
                        .color(c.t.muted)
                        .wrapping(iced::widget::text::Wrapping::None),
                )
                .width(col.width())
                .clip(true),
            );
        }
        // the same side padding as the rows, plus the room of the scrollbar
        container(r)
            .padding(Padding {
                left: theme::S3,
                right: theme::S3 + theme::S3,
                ..Padding::ZERO
            })
            .center_y(HEAD_H)
            .width(Length::Fill)
            .into()
    }

    fn table_rows<'a>(
        &'a self,
        c: Ctx<'a>,
        columns: &[Col],
        shown: &[usize],
    ) -> Element<'a, Message> {
        let view_h = if self.table.view_h > 0.0 {
            self.table.view_h
        } else {
            self.settings.layout.table_height
        };
        let (first, last) = rows_in_view(self.table.scroll, view_h, shown.len());
        // pieces placed, for the job as it is now
        let placed: Option<HashMap<u64, u64>> = match (&self.result, self.stale) {
            (Some(r), false) => Some(
                r.ctx
                    .uids
                    .iter()
                    .copied()
                    .zip(r.placed.iter().copied())
                    .collect(),
            ),
            _ => None,
        };
        let mut list = column![Space::new().height(first as f32 * ROW)];
        for &idx in &shown[first..last] {
            list = list.push(self.table_row(c, columns, idx, placed.as_ref()));
        }
        list = list.push(Space::new().height((shown.len() - last) as f32 * ROW));
        let list = list.padding(Padding {
            left: theme::S1,
            right: theme::S3,
            ..Padding::ZERO
        });
        scrollable(list)
            .on_scroll(|v| table(TableMsg::Scrolled(v.absolute_offset().y, v.bounds().height)))
            .width(Length::Fill)
            .height(Length::Fill)
            .into()
    }

    fn table_row<'a>(
        &'a self,
        c: Ctx<'a>,
        columns: &[Col],
        idx: usize,
        placed: Option<&HashMap<u64, u64>>,
    ) -> Element<'a, Message> {
        let t = c.t;
        let it = &self.doc.job.items[idx];
        let uid = it.uid;
        let selected = if self.multi.len() > 1 {
            self.multi.contains(&uid)
        } else {
            self.selected == Some(uid)
        };
        let done = placed.map(|p| p.get(&uid).copied().unwrap_or(0));
        let mut r = row![].spacing(theme::S2).align_y(Alignment::Center);
        for col in columns {
            r = r.push(
                container(self.table_cell(c, *col, idx, it, done))
                    .width(col.width())
                    .clip(true),
            );
        }
        let line = button(container(r).center_y(ROW))
            .padding([0.0, theme::S2])
            .width(Length::Fill)
            .height(ROW)
            .style(theme::row_button(t, selected))
            .on_press(Message::SelectItem(Some(uid)));
        mouse_area(line)
            .on_right_press(table(TableMsg::Menu(Some(uid))))
            .into()
    }

    fn table_cell<'a>(
        &'a self,
        c: Ctx<'a>,
        col: Col,
        idx: usize,
        it: &'a JobItem,
        done: Option<u64>,
    ) -> Element<'a, Message> {
        let t = c.t;
        let uid = it.uid;
        let need = u64::from(it.qty);
        let cell_text = |s: String| {
            text(s)
                .size(theme::FONT_M)
                .wrapping(iced::widget::text::Wrapping::None)
        };
        match col {
            Col::Status => {
                let (ic, color, help) = if it.skip {
                    (icons::EYE_OFF, t.muted, "table-left-out")
                } else {
                    match done {
                        None => (icons::MINUS, t.faint, "table-not-nested"),
                        Some(p) if p >= need => {
                            (icons::CIRCLE_CHECK, t.success, "table-all-placed")
                        }
                        Some(_) => (icons::TRIANGLE_ALERT, t.danger, "table-some-left"),
                    }
                };
                tip(c, icon(ic, 14.0, color), c.tr(help))
            }
            Col::Picture => match self.geo.get(idx) {
                Some(g) => canvas(Thumb {
                    geo: g.clone(),
                    color: if it.skip {
                        t.faint
                    } else {
                        theme::part_color(idx)
                    },
                    bg: t.bg,
                })
                .width(24)
                .height(24)
                .into(),
                None => Space::new().into(),
            },
            Col::Code => {
                let code = it
                    .part
                    .as_ref()
                    .and_then(|p| self.table.info.get(&p.part_id))
                    .map(|i| i.0.clone())
                    .unwrap_or_default();
                cell_text(code).color(t.muted).into()
            }
            Col::Name => text_input("", &self.buf(&Field::ItemName(uid), it.name.clone()))
                .on_input(move |s| Message::Edit(Field::ItemName(uid), s))
                .size(theme::FONT_M)
                .padding([3, 6])
                .width(Length::Fill)
                .style(theme::input(t))
                .into(),
            Col::Material => {
                let mut mats: Vec<Choice<Option<String>>> = vec![Choice(
                    None,
                    format!("{} ({})", c.tr("from-job"), self.doc.job.material),
                )];
                mats.extend(
                    self.settings
                        .materials
                        .iter()
                        .map(|m| Choice(Some(m.label()), m.label())),
                );
                let cur = mats.iter().find(|x| x.0 == it.material).cloned();
                pick_list(mats, cur.clone(), move |m: Choice<Option<String>>| {
                    Message::ItemMaterial(uid, m.0)
                })
                .text_size(theme::FONT_S)
                .padding([3, 6])
                .width(Length::Fill)
                .style(theme::pick(t, cur.as_ref()))
                .menu_style(theme::menu(t))
                .into()
            }
            Col::Qty => num_input(
                c,
                &self.buf(&Field::ItemQty(uid), it.qty.to_string()),
                60.0,
                move |s| Message::Edit(Field::ItemQty(uid), s),
            ),
            Col::Placed => {
                cell_text(done.map_or_else(|| "–".to_string(), |p| p.to_string())).into()
            }
            Col::Left => match done {
                Some(p) if !it.skip => {
                    let left = need.saturating_sub(p);
                    let label = cell_text(left.to_string());
                    if left > 0 {
                        label.color(t.danger).font(theme::INTER_SEMIBOLD).into()
                    } else {
                        label.color(t.muted).into()
                    }
                }
                _ => cell_text("–".to_string()).color(t.muted).into(),
            },
            Col::Priority => num_input(
                c,
                &self.buf(&Field::ItemPriority(uid), it.priority.to_string()),
                56.0,
                move |s| Message::Edit(Field::ItemPriority(uid), s),
            ),
            Col::Rotation => {
                let mut rots: Vec<Choice<Option<Rotation>>> = vec![Choice(
                    None,
                    format!(
                        "{} ({})",
                        c.tr("from-job"),
                        rotation_label(c, self.doc.job.rotation)
                    ),
                )];
                rots.extend(
                    Rotation::ALL
                        .iter()
                        .map(|r| Choice(Some(*r), rotation_label(c, *r))),
                );
                let cur = rots.iter().find(|x| x.0 == it.rotation).cloned();
                pick_list(rots, cur.clone(), move |r: Choice<Option<Rotation>>| {
                    Message::ItemRotation(uid, r.0)
                })
                .text_size(theme::FONT_S)
                .padding([3, 6])
                .width(Length::Fill)
                .style(theme::pick(t, cur.as_ref()))
                .menu_style(theme::menu(t))
                .into()
            }
            Col::Grain => {
                let grains: Vec<Choice<GrainChoice>> = GrainChoice::ALL
                    .iter()
                    .map(|g| {
                        Choice(
                            *g,
                            c.tr(match g {
                                GrainChoice::None => "grain-none",
                                GrainChoice::ZeroOr180 => "grain-0-180",
                                GrainChoice::Fixed => "grain-fixed",
                            }),
                        )
                    })
                    .collect();
                let cur = grains.iter().find(|g| g.0 == it.grain).cloned();
                pick_list(grains, cur.clone(), move |g: Choice<GrainChoice>| {
                    Message::ItemGrain(uid, g.0)
                })
                .text_size(theme::FONT_S)
                .padding([3, 6])
                .width(Length::Fill)
                .style(theme::pick(t, cur.as_ref()))
                .menu_style(theme::menu(t))
                .into()
            }
            Col::Notes => {
                let notes = it
                    .part
                    .as_ref()
                    .and_then(|p| self.table.info.get(&p.part_id))
                    .map(|i| i.1.replace('\n', " "))
                    .unwrap_or_default();
                cell_text(notes).color(t.muted).into()
            }
        }
    }

    /// The column list, the actions on several parts, or one part's settings.
    fn table_side<'a>(&'a self, c: Ctx<'a>) -> Option<Element<'a, Message>> {
        let header = |title: String, close: Message| {
            row![
                strong(title, theme::FONT_M).width(Length::Fill),
                icon_button(c, icons::X, Some(close), c.tr("close"))
            ]
            .align_y(Alignment::Center)
        };
        if self.table.choosing {
            let hidden = &self.settings.layout.table_hidden;
            let mut halves = [column![].spacing(6), column![].spacing(6)];
            let offered: Vec<Col> = self
                .offered_columns()
                .into_iter()
                .filter(|col| *col != Col::Name)
                .collect();
            let per = offered.len().div_ceil(2);
            for (i, col) in offered.into_iter().enumerate() {
                let on = !hidden.iter().any(|h| h == col.id());
                let half = usize::from(i >= per);
                let column = std::mem::replace(&mut halves[half], column![]);
                halves[half] = column.push(
                    checkbox(on)
                        .label(col.label(c))
                        .text_size(theme::FONT_M)
                        .on_toggle(move |on| table(TableMsg::Column(col, on))),
                );
            }
            let [a, b] = halves;
            return Some(
                column![
                    header(c.tr("table-columns"), table(TableMsg::Columns(false))),
                    row![a.width(Length::Fill), b.width(Length::Fill)].spacing(theme::S2),
                ]
                .spacing(theme::S2)
                .into(),
            );
        }
        if self.multi.len() > 1 {
            return Some(self.batch_bar(c));
        }
        let uid = self.table.details?;
        // the panel follows the selection, and goes away with the part
        let uid = self.selected.unwrap_or(uid);
        let it = self.doc.job.items.iter().find(|i| i.uid == uid)?;
        Some(
            column![
                header(it.name.clone(), table(TableMsg::Details(None))),
                self.item_details(c, it)
            ]
            .spacing(theme::S2)
            .into(),
        )
    }

    /// The right-click menu, beside the row it belongs to.
    fn table_menu<'a>(
        &'a self,
        c: Ctx<'a>,
        shown: &[usize],
        height: f32,
    ) -> Option<Element<'a, Message>> {
        let uid = self.table.menu?;
        let at = shown
            .iter()
            .position(|i| self.doc.job.items[*i].uid == uid)?;
        let it = &self.doc.job.items[shown[at]];
        let t = c.t;
        let many = self.multi.len() > 1 && self.multi.contains(&uid);
        let mut entries: Vec<(char, String, Message)> = Vec::new();
        if many {
            entries.push((
                icons::EYE,
                c.tr("item-include"),
                Message::Batch(BatchMsg::Skip(false)),
            ));
            entries.push((
                icons::EYE_OFF,
                c.tr("item-skip"),
                Message::Batch(BatchMsg::Skip(true)),
            ));
            entries.push((
                icons::TRASH_2,
                c.tr("tip-remove"),
                Message::Batch(BatchMsg::Remove),
            ));
        } else {
            entries.push((
                icons::MAXIMIZE,
                c.tr("table-open-part"),
                table(TableMsg::Open(uid)),
            ));
            if let Some(part) = &it.part {
                entries.push((
                    icons::PACKAGE,
                    c.tr("tip-show-in-library"),
                    Message::Library(LibMsg::Reveal(part.part_id.clone(), it.name.clone())),
                ));
            }
            entries.push((
                icons::SLIDERS_HORIZONTAL,
                c.tr("table-override"),
                table(TableMsg::Details(Some(uid))),
            ));
            entries.push((
                icons::COPY,
                c.tr("tip-duplicate"),
                Message::DuplicateItem(uid),
            ));
            entries.push((
                if it.skip { icons::EYE } else { icons::EYE_OFF },
                c.tr(if it.skip { "item-include" } else { "item-skip" }),
                Message::SkipItem(uid, !it.skip),
            ));
            entries.push((icons::TRASH_2, c.tr("tip-remove"), Message::RemoveItem(uid)));
        }
        let menu_h = entries.len() as f32 * MENU_ITEM_H + 8.0;
        let mut col = column![];
        for (ic, label, msg) in entries {
            col = col.push(
                button(
                    row![
                        icon(ic, 14.0, t.muted),
                        text(label).size(theme::FONT_M).width(Length::Fill)
                    ]
                    .spacing(theme::S2)
                    .align_y(Alignment::Center),
                )
                .width(Length::Fill)
                .height(MENU_ITEM_H)
                .padding([4, 8])
                .style(theme::button(t, Btn::Ghost))
                .on_press(Message::MenuPick(Box::new(msg))),
            );
        }
        // below the row when there is room, above it otherwise
        let row_top = TITLE_H + HEAD_H + at as f32 * ROW - self.table.scroll;
        let below = row_top + ROW;
        let top = if below + menu_h <= height {
            below
        } else {
            (row_top - menu_h).max(0.0)
        };
        let list = opaque(
            container(col)
                .width(MENU_W)
                .padding(4)
                .style(theme::popup(t)),
        );
        let outside = opaque(
            mouse_area(
                container(Space::new())
                    .width(Length::Fill)
                    .height(Length::Fill),
            )
            .on_press(table(TableMsg::Menu(None)))
            .on_right_press(table(TableMsg::Menu(None))),
        );
        let placed = column![
            Space::new().height(top),
            row![Space::new().width(150), list]
        ];
        Some(container(stack![outside, placed]).height(height).into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_rows_near_the_view_are_built() {
        // 1000 rows of 30 px in a 300 px view
        assert_eq!(rows_in_view(0.0, 300.0, 1000), (0, 10 + OVERSCAN));
        assert_eq!(
            rows_in_view(3000.0, 300.0, 1000),
            (100 - OVERSCAN, 110 + OVERSCAN)
        );
        // an offset left over from a longer list stays inside the short one
        assert_eq!(rows_in_view(3000.0, 300.0, 5), (0, 5));
        assert_eq!(rows_in_view(0.0, 300.0, 0), (0, 0));
    }
}
