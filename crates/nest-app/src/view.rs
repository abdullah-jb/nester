//! The main window (PLAN §11.1): toolbar, quick bar, parts panel, canvas with sheet strip, result panel,
//! status bar, toasts and dialogs.

use crate::app::{App, CanvasMode, Field, Grip, Message, Modal, SideTab, Tab, ToastKind};
use crate::dialogs;
use crate::filler_ui::FillerMsg;
use crate::icons;
use crate::sheet_canvas::{CanvasLabels, Display, SheetCanvas, Thumb};
use crate::shortcuts::Action;
use crate::table::TableMsg;
use crate::theme::{self, Btn};
use crate::widgets::{
    Ctx, body, field, icon, icon_button, ltr, metric, mini_button, muted, num_input, pill, section,
    segmented, strong, tip, tool_button,
};
use iced::widget::{
    Space, button, canvas, center, column, container, mouse_area, opaque, pick_list, progress_bar,
    row, scrollable, stack, text, text_input,
};
use iced::{Alignment, Element, Length, Padding};
use nest_core::library::{Quality, SheetSize, fmt_num};
use nest_core::project::GrainChoice;
use nest_core::settings::{ColorBy, ObjectiveChoice, Rotation, UiMode};
use nest_core::units::Units;
use nest_engine::validate::ViolationKind;

/// A pick-list entry with a translated label.
#[derive(Clone, Debug, PartialEq)]
pub struct Choice<T>(pub T, pub String);

impl<T> std::fmt::Display for Choice<T> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.1)
    }
}

pub fn rotation_label(c: Ctx, r: Rotation) -> String {
    c.tr(&format!("rot-{}", r.key())) // i18n-ok: key
}

pub fn quality_label(c: Ctx, q: Quality) -> String {
    c.tr(&format!("quality-{}", q.key())) // i18n-ok: key
}

pub fn objective_label(c: Ctx, o: ObjectiveChoice) -> String {
    c.tr(&format!("objective-{}", o.key())) // i18n-ok: key
}

fn rotation_choices(c: Ctx) -> Vec<Choice<Rotation>> {
    Rotation::ALL
        .iter()
        .map(|r| Choice(*r, rotation_label(c, *r)))
        .collect()
}

pub fn styled_pick<'a, T: Clone + PartialEq + std::fmt::Display + 'a>(
    c: Ctx,
    options: Vec<T>,
    selected: Option<T>,
    on: impl Fn(T) -> Message + 'a,
) -> pick_list::PickList<'a, T, Vec<T>, T, Message> {
    let style = theme::pick(c.t, selected.as_ref());
    pick_list(options, selected, on)
        .text_size(theme::FONT_M)
        .padding([5, 10])
        .style(style)
        .menu_style(theme::menu(c.t))
}

/// The problem found by the exact check, in words.
fn violation_key(k: ViolationKind) -> &'static str {
    match k {
        ViolationKind::OutsideSheet => "violation-outside-sheet",
        ViolationKind::EdgeMargin => "violation-edge-margin",
        ViolationKind::ForbiddenZone => "violation-forbidden-zone",
        ViolationKind::ZoneMargin => "violation-zone-margin",
        ViolationKind::Overlap => "violation-overlap",
        ViolationKind::Spacing => "violation-spacing",
        ViolationKind::GuestNotInHole => "violation-guest-not-in-hole",
        ViolationKind::BadPlacement => "violation-bad-placement",
    }
}

/// Window width (px) from which the less used toolbar buttons show their names.
const TOOLBAR_LABELS_FROM: f32 = 1320.0;
/// Width of the draggable strip beside a panel.
const HANDLE_WIDTH: f32 = 7.0;
/// Height of the status bar; the table's edge is measured from it.
pub(crate) const STATUS_H: f32 = 34.0;

/// The strip between a panel and its neighbour; dragging it sets the panel's size.
pub(crate) fn resize_handle<'a>(c: Ctx<'a>, grip: Grip) -> Element<'a, Message> {
    let t = c.t;
    let flat = grip == Grip::Table;
    let line = container(Space::new()).style(move |_| container::Style {
        background: Some(iced::Background::Color(t.border)),
        ..container::Style::default()
    });
    let strip = if flat {
        container(line.width(Length::Fill).height(1))
            .center_y(HANDLE_WIDTH)
            .width(Length::Fill)
    } else {
        container(line.width(1).height(Length::Fill))
            .center_x(HANDLE_WIDTH)
            .height(Length::Fill)
    };
    mouse_area(strip.style(theme::app_bg(t)))
        .on_press(Message::ResizeStart(grip))
        .interaction(if flat {
            iced::mouse::Interaction::ResizingVertically
        } else {
            iced::mouse::Interaction::ResizingHorizontally
        })
        .into()
}

impl App {
    pub fn ctx(&self) -> Ctx<'_> {
        Ctx {
            t: self.tokens,
            i: &self.i18n,
            advanced: self.advanced(),
            tooltips: self.settings.general.tooltips,
            units: self.settings.general.units,
            decimals: self.settings.general.decimals,
            keys: &self.settings.shortcuts,
        }
    }

    pub(crate) fn buf(&self, f: &Field, current: String) -> String {
        self.bufs.get(f).cloned().unwrap_or(current)
    }

    pub fn view(&self) -> Element<'_, Message> {
        let c = self.ctx();
        let t = c.t;
        let mut middle = row![].height(Length::Fill);
        if self.settings.layout.parts_panel {
            middle = middle.push(
                container(self.parts_panel(c))
                    .width(self.settings.layout.parts_width)
                    .height(Length::Fill)
                    .style(theme::panel(t)),
            );
            middle = middle.push(resize_handle(c, Grip::Parts));
        }
        middle = middle.push(self.center(c));
        if self.settings.layout.properties_panel {
            middle = middle.push(resize_handle(c, Grip::Properties));
            middle = middle.push(
                container(self.result_panel(c))
                    .width(self.settings.layout.properties_width)
                    .height(Length::Fill)
                    .style(theme::panel(t)),
            );
        }
        let mut window = column![self.menu_bar(c), self.toolbar(c), self.quick_bar(c), middle];
        if let Some(table) = self.parts_table(c) {
            window = window.push(table);
        }
        let base = container(window.push(self.status_bar(c)))
            .width(Length::Fill)
            .height(Length::Fill)
            .style(theme::app_bg(t));

        let base: Element<'_, Message> = if self.lib.open {
            crate::library_view::layered(self.library_screen(c), self.library_dialog(c))
        } else {
            base.into()
        };
        let mut layers: Vec<Element<'_, Message>> = vec![base];
        if !self.lib.open
            && let Some(list) = self.menu_list(c)
        {
            layers.push(list);
        }
        if let Some(q) = self.quick_box(c) {
            layers.push(q);
        }
        if let Some(q) = self.restore_question(c) {
            layers.push(modal(c, q, 520.0, 210.0, None));
        } else if let Some(s) = &self.import {
            layers.push(modal(
                c,
                s.view(c).map(Message::Import),
                1080.0,
                720.0,
                None,
            ));
        } else if let Some(w) = &self.comfort.wizard {
            let content = crate::wizard::view(w, c, &self.settings)
                .map(|m| Message::Comfort(crate::comfort_ui::Msg::Wizard(m)));
            layers.push(modal(c, content, 620.0, 560.0, None));
        } else if let Some(m) = &self.modal {
            let (content, w, h) = match m {
                Modal::Settings(tab) => (dialogs::settings(self, c, *tab), 920.0, 640.0),
                Modal::Export => (dialogs::export(self, c), 620.0, 600.0),
                Modal::Shortcuts => (dialogs::shortcuts(c), 560.0, 560.0),
                Modal::Paste => (crate::paste_dialog::view(self, c), 660.0, 520.0),
                Modal::About => (dialogs::about(c), 520.0, 460.0),
                Modal::FillerJob => (self.filler_dialog(c), 640.0, 560.0),
            };
            layers.push(modal(c, content, w, h, Some(Message::CloseModal)));
        }
        if !self.toasts.is_empty() {
            layers.push(self.toasts_view(c));
        }
        stack(layers).into()
    }

    fn toolbar<'a>(&'a self, c: Ctx<'a>) -> Element<'a, Message> {
        let t = c.t;
        let running = self.run.is_some();
        let has_items = !self.doc.job.items.is_empty();
        let logo = row![
            iced::widget::image(crate::icon::logo())
                .width(28)
                .height(28),
            strong("Nester", theme::FONT_XL), // i18n-ok: product name
        ]
        .spacing(theme::S2)
        .align_y(Alignment::Center);
        let nest_btn: Element<'_, Message> = if running {
            tool_button(
                c,
                icons::CIRCLE_STOP,
                c.tr("tb-stop"),
                Some(Message::Stop),
                Btn::Danger,
                c.tr("tip-stop"),
            )
        } else {
            tool_button(
                c,
                icons::PLAY,
                c.tr("tb-nest"),
                has_items.then_some(Message::Nest),
                Btn::Primary,
                c.hint("tip-nest", Action::Nest),
            )
        };
        let can_export = self.result.as_ref().is_some_and(|r| r.finished) && !running;
        let can_improve =
            self.result.as_ref().is_some_and(|r| r.finished) && !running && !self.stale;
        let left = row![
            logo,
            Space::new().width(theme::S4),
            tool_button(
                c,
                icons::FILE_PLUS,
                c.tr("tb-import"),
                Some(Message::PickFiles),
                Btn::Secondary,
                c.hint("tip-import", Action::Import)
            ),
            icon_button(
                c,
                icons::FOLDER_OPEN,
                Some(Message::PickFolder),
                c.hint("tip-import-folder", Action::ImportFolder)
            ),
            self.toolbar_button(
                c,
                icons::PACKAGE,
                "tb-library",
                Some(Message::Library(crate::library_ui::LibMsg::Open(
                    crate::library_ui::LibTab::Parts
                ))),
                c.hint("lib-tip-open", Action::QuickAdd)
            ),
            self.toolbar_button(
                c,
                icons::SAVE,
                "tb-save",
                can_export.then_some(Message::Save),
                c.hint("lib-tip-save", Action::Save)
            ),
            Space::new().width(theme::S2),
            nest_btn,
            self.toolbar_button(
                c,
                icons::SPARKLES,
                "tb-improve",
                can_improve.then_some(Message::Improve),
                c.tr("tip-improve")
            ),
            tool_button(
                c,
                icons::DOWNLOAD,
                c.tr("tb-export"),
                can_export.then_some(Message::Open(Modal::Export)),
                Btn::Secondary,
                c.hint("tip-export", Action::Export)
            ),
            Space::new().width(theme::S2),
            icon_button(
                c,
                icons::UNDO_2,
                self.can_undo().then_some(Message::Undo),
                c.hint("tip-undo", Action::Undo)
            ),
            icon_button(
                c,
                icons::REDO_2,
                self.can_redo().then_some(Message::Redo),
                c.hint("tip-redo", Action::Redo)
            ),
        ]
        .spacing(theme::S1)
        .align_y(Alignment::Center);
        // gap filling has its own button while the feature is on
        let left = if self.settings.features.filler {
            left.push(self.toolbar_button(
                c,
                icons::GRID_3X3,
                "tb-fill",
                self.can_fill().then_some(Message::Filler(FillerMsg::Fill)),
                c.tr("tip-fill"),
            ))
        } else {
            left
        };
        let mode = segmented(
            c,
            &[
                (UiMode::Simple, c.tr("mode-simple")),
                (UiMode::Advanced, c.tr("mode-advanced")),
            ],
            self.settings.general.ui_mode,
            Message::SetUiMode,
        );
        let lang_label = if self.i18n.rtl() {
            "English"
        } else {
            "العربية"
        };
        let right = row![
            mode,
            tip(
                c,
                button(
                    row![
                        icon(icons::LANGUAGES, 15.0, t.muted),
                        text(lang_label).size(theme::FONT_M)
                    ]
                    .spacing(6)
                    .align_y(Alignment::Center)
                )
                .padding([6, 10])
                .style(theme::button(t, Btn::Ghost))
                .on_press(Message::ToggleLang),
                c.tr("tip-language")
            ),
            icon_button(
                c,
                if t.dark { icons::SUN } else { icons::MOON },
                Some(Message::ToggleTheme),
                c.tr("tip-theme")
            ),
            icon_button(
                c,
                icons::KEYBOARD,
                Some(Message::Open(Modal::Shortcuts)),
                c.hint("tip-shortcuts", Action::Help)
            ),
            icon_button(
                c,
                icons::INFO,
                Some(Message::Open(Modal::About)),
                c.tr("tip-about")
            ),
            icon_button(
                c,
                icons::SETTINGS,
                Some(Message::Open(Modal::Settings(Tab::General))),
                c.hint("tip-settings", Action::Settings)
            ),
        ]
        .spacing(theme::S1)
        .align_y(Alignment::Center);
        container(row![left, Space::new().width(Length::Fill), right].align_y(Alignment::Center))
            .padding([6, 12])
            .width(Length::Fill)
            .style(theme::bar(t))
            .into()
    }

    /// A toolbar button with its label; only the icon when the window is narrow.
    fn toolbar_button<'a>(
        &self,
        c: Ctx<'a>,
        ic: char,
        key: &str,
        msg: Option<Message>,
        help: String,
    ) -> Element<'a, Message> {
        if self.settings.layout.window.0 < TOOLBAR_LABELS_FROM {
            icon_button(c, ic, msg, help)
        } else {
            tool_button(c, ic, c.tr(key), msg, Btn::Secondary, help)
        }
    }

    fn quick_bar<'a>(&'a self, c: Ctx<'a>) -> Element<'a, Message> {
        let t = c.t;
        let adv = c.advanced;
        let pinned = |k: &str| adv || self.settings.quick_bar.iter().any(|x| x == k);
        let mut r = row![].spacing(theme::S4).align_y(Alignment::End);
        let mat = self.settings.material(&self.doc.job.material);
        if pinned("preset") {
            r = r.push(field(c, c.tr("qb-preset"), self.preset_picker(c)));
        }
        if pinned("material") {
            let labels: Vec<String> = self.settings.materials.iter().map(|m| m.label()).collect();
            r = r.push(field(
                c,
                c.tr("qb-material"),
                styled_pick(c, labels, Some(mat.label()), Message::Material).width(170),
            ));
        }
        if pinned("sheet") {
            let mut sizes: Vec<Choice<SheetSize>> = self
                .settings
                .sheet_sizes
                .iter()
                .map(|s| Choice(*s, c.size(s.length_mm, s.width_mm)))
                .collect();
            let sheet = self.doc.job.sheet;
            let own = c.size(sheet.length_mm, sheet.width_mm);
            let cur = Choice(sheet, own.clone());
            if !sizes.contains(&cur) {
                sizes.push(Choice(
                    self.doc.job.sheet,
                    format!("{own} ({})", c.tr("custom")),
                ));
            }
            let sel = sizes.iter().find(|s| s.0 == self.doc.job.sheet).cloned();
            let mut sheet_row = row![
                styled_pick(c, sizes, sel, |s: Choice<SheetSize>| Message::Sheet(s.0)).width(150)
            ]
            .spacing(4)
            .align_y(Alignment::Center);
            if adv {
                sheet_row = sheet_row
                    .push(num_input(
                        c,
                        &self.buf(&Field::SheetLen, c.num(self.doc.job.sheet.length_mm)),
                        64.0,
                        |s| Message::Edit(Field::SheetLen, s),
                    ))
                    .push(muted(c, "×"))
                    .push(num_input(
                        c,
                        &self.buf(&Field::SheetWid, c.num(self.doc.job.sheet.width_mm)),
                        64.0,
                        |s| Message::Edit(Field::SheetWid, s),
                    ));
            }
            r = r.push(field(c, c.tr("qb-sheet"), sheet_row));
            if adv {
                r = r.push(field(
                    c,
                    c.tr("qb-sheet-qty"),
                    text_input(
                        &c.tr("unlimited"),
                        &self.buf(
                            &Field::SheetQty,
                            self.doc
                                .job
                                .sheet_qty
                                .map(|q| q.to_string())
                                .unwrap_or_default(),
                        ),
                    )
                    .on_input(|s| Message::Edit(Field::SheetQty, s))
                    .size(theme::FONT_M)
                    .padding([5, 8])
                    .width(84)
                    .style(theme::input(t)),
                ));
            }
        }
        if pinned("rotation") {
            let mut rr = row![
                styled_pick(
                    c,
                    rotation_choices(c),
                    Some(Choice(
                        self.doc.job.rotation,
                        rotation_label(c, self.doc.job.rotation)
                    )),
                    |r: Choice<Rotation>| Message::Rotation(r.0)
                )
                .width(150)
            ]
            .spacing(4)
            .align_y(Alignment::Center);
            if self.doc.job.rotation == Rotation::Custom {
                rr = rr.push(num_input(
                    c,
                    &self.buf(&Field::CustomDeg, fmt_num(self.doc.job.rotation_custom_deg)),
                    56.0,
                    |s| Message::Edit(Field::CustomDeg, s),
                ));
                rr = rr.push(muted(c, "°"));
            }
            let own = self.doc.job.rotation != self.settings.nest.rotation;
            r = r.push(self.run_field(c, "qb-rotation", "rotation", own, rr));
        }
        if pinned("quality") {
            let qs: Vec<Choice<Quality>> = Quality::ALL
                .iter()
                .map(|q| Choice(*q, quality_label(c, *q)))
                .collect();
            let own = self.doc.job.quality != self.settings.nest.quality;
            let pick = styled_pick(
                c,
                qs,
                Some(Choice(
                    self.doc.job.quality,
                    quality_label(c, self.doc.job.quality),
                )),
                |q: Choice<Quality>| Message::Quality(q.0),
            )
            .width(150);
            r = r.push(self.run_field(c, "qb-quality", "quality", own, pick));
        }
        if pinned("spacing") {
            let (sp, _) = self.doc.job.margins_for(&mat);
            let mut fr = row![
                num_input(c, &self.buf(&Field::Spacing, c.num(sp)), 68.0, |s| {
                    Message::Edit(Field::Spacing, s)
                }),
                muted(c, c.tr("unit-now"))
            ]
            .spacing(4)
            .align_y(Alignment::Center);
            if self.doc.job.spacing.is_some() {
                fr = fr.push(mini_button(
                    c,
                    icons::REFRESH_CW,
                    Message::ResetSpacing,
                    t.accent,
                    c.tr("tip-reset-material"),
                ));
            }
            r = r.push(field(
                c,
                self.provenance(c, "qb-spacing", self.doc.job.spacing.is_some()),
                fr,
            ));
        }
        if pinned("edge") {
            let (_, ed) = self.doc.job.margins_for(&mat);
            let mut fr = row![
                num_input(c, &self.buf(&Field::Edge, c.num(ed)), 68.0, |s| {
                    Message::Edit(Field::Edge, s)
                }),
                muted(c, c.tr("unit-now"))
            ]
            .spacing(4)
            .align_y(Alignment::Center);
            if self.doc.job.edge.is_some() {
                fr = fr.push(mini_button(
                    c,
                    icons::REFRESH_CW,
                    Message::ResetEdge,
                    t.accent,
                    c.tr("tip-reset-material"),
                ));
            }
            r = r.push(field(
                c,
                self.provenance(c, "qb-edge", self.doc.job.edge.is_some()),
                fr,
            ));
        }
        if pinned("objective") && adv {
            let os: Vec<Choice<ObjectiveChoice>> = ObjectiveChoice::ALL
                .iter()
                .map(|o| Choice(*o, objective_label(c, *o)))
                .collect();
            let own = self.doc.job.objective != self.settings.nest.objective;
            let pick = styled_pick(
                c,
                os,
                Some(Choice(
                    self.doc.job.objective,
                    objective_label(c, self.doc.job.objective),
                )),
                |o: Choice<ObjectiveChoice>| Message::Objective(o.0),
            )
            .width(170);
            r = r.push(self.run_field(c, "qb-objective", "objective", own, pick));
        }
        if adv {
            let toggles = row![
                chip(c, c.tr("qb-smart"), self.doc.job.smart_angles, |j| &mut j
                    .smart_angles),
                chip(
                    c,
                    c.tr("qb-compact"),
                    self.doc.job.compact_last_sheet,
                    |j| { &mut j.compact_last_sheet }
                ),
                chip(c, c.tr("qb-pairs"), self.doc.job.pair_clustering, |j| {
                    &mut j.pair_clustering
                }),
            ]
            .spacing(4);
            let toggles = if self.settings.features.mirror {
                toggles.push(chip(c, c.tr("qb-mirror"), self.doc.job.mirror, |j| {
                    &mut j.mirror
                }))
            } else {
                toggles
            };
            r = r.push(field(c, c.tr("qb-options"), toggles));
        }
        // wraps onto a second line rather than hiding choices off to the side
        container(r.wrap().vertical_spacing(theme::S2))
            .padding(Padding {
                top: 6.0,
                bottom: 8.0,
                left: 12.0,
                right: 12.0,
            })
            .width(Length::Fill)
            .style(theme::bar(t))
            .into()
    }

    /// A quick-bar run setting: when the job differs from the App default, the label says so and a
    /// button puts it back.
    fn run_field<'a>(
        &'a self,
        c: Ctx<'a>,
        label: &str,
        key: &'static str,
        own: bool,
        control: impl Into<Element<'a, Message>>,
    ) -> Element<'a, Message> {
        if !own {
            return field(c, c.tr(label), control);
        }
        let reset = mini_button(
            c,
            icons::REFRESH_CW,
            Message::Comfort(crate::comfort_ui::Msg::ResetJob(key)),
            c.t.accent,
            c.tr("tip-reset-default"),
        );
        field(
            c,
            format!("{} · {}", c.tr(label), c.tr("prov-job")),
            row![control.into(), reset]
                .spacing(4)
                .align_y(Alignment::Center),
        )
    }

    /// Label with the provenance of a material value ("from material" / "set for this job").
    fn provenance(&self, c: Ctx, key: &str, overridden: bool) -> String {
        format!(
            "{} · {}",
            c.tr(key),
            if overridden {
                c.tr("prov-job")
            } else {
                c.tr("prov-material")
            }
        )
    }

    fn parts_panel<'a>(&'a self, c: Ctx<'a>) -> Element<'a, Message> {
        let t = c.t;
        let filter = self.bufs.get(&Field::Filter).cloned().unwrap_or_default();
        let pieces = self.doc.job.pieces();
        let header = row![
            column![
                strong(c.tr("parts-title"), theme::FONT_L),
                muted(
                    c,
                    c.i.ta(
                        "parts-count",
                        &[
                            ("parts", self.doc.job.items.len().into()),
                            ("pieces", pieces.into())
                        ]
                    )
                ),
            ]
            .spacing(2)
            .width(Length::Fill),
            icon_button(
                c,
                icons::FILE_PLUS,
                Some(Message::PickFiles),
                c.hint("tip-import", Action::Import)
            ),
            icon_button(
                c,
                icons::LIST,
                (!self.doc.job.items.is_empty())
                    .then_some(Message::Paste(crate::paste_dialog::PasteMsg::Start)),
                c.tr("tip-paste-qty")
            ),
            icon_button(
                c,
                icons::TRASH_2,
                (!self.doc.job.items.is_empty()).then_some(Message::ClearJob),
                c.tr("tip-clear")
            ),
            icon_button(
                c,
                icons::ROWS_3,
                Some(Message::Table(TableMsg::Show(true))),
                c.tr("tip-table")
            ),
        ]
        .align_y(Alignment::Center);
        let mut col = column![header].spacing(theme::S2).padding(theme::S3);
        if self.doc.job.items.is_empty() {
            col = col.push(
                container(
                    column![
                        icon(icons::UPLOAD, 28.0, t.faint),
                        text(c.tr("parts-empty"))
                            .size(theme::FONT_M)
                            .color(t.muted)
                            .align_x(iced::alignment::Horizontal::Center),
                    ]
                    .spacing(theme::S2)
                    .align_x(Alignment::Center),
                )
                .padding(theme::S6)
                .width(Length::Fill)
                .center_x(Length::Fill)
                .style(theme::drop_zone(t, self.drop_hover)),
            );
            return col.into();
        }
        col = col.push(
            text_input(&c.tr("parts-search"), &filter)
                .on_input(|s| Message::Edit(Field::Filter, s))
                .icon(text_input::Icon {
                    font: theme::ICONS,
                    code_point: icons::SEARCH,
                    size: Some(13.0.into()),
                    spacing: 8.0,
                    side: text_input::Side::Left,
                })
                .size(theme::FONT_M)
                .padding([6, 8])
                .style(theme::input(t)),
        );
        if self.multi.len() > 1 {
            col = col.push(self.batch_bar(c));
        }
        let mut list = column![].spacing(4);
        for (idx, it) in self.doc.job.items.iter().enumerate() {
            if !self.matches_filter(it) {
                continue;
            }
            list = list.push(self.item_row(c, idx, it));
        }
        // room for the scrollbar beside the quantity buttons
        let list = list.padding(Padding {
            right: theme::S3,
            ..Padding::ZERO
        });
        col.push(scrollable(list).height(Length::Fill)).into()
    }

    fn item_row<'a>(
        &'a self,
        c: Ctx<'a>,
        idx: usize,
        it: &'a nest_core::project::JobItem,
    ) -> Element<'a, Message> {
        let t = c.t;
        let uid = it.uid;
        let many = self.multi.len() > 1;
        let selected = if many {
            self.multi.contains(&uid)
        } else {
            self.selected == Some(uid)
        };
        let thumbs = self.settings.perf.thumbnails;
        let thumb: Element<'a, Message> = match self.geo.get(idx).filter(|_| thumbs) {
            Some(g) => canvas(Thumb {
                geo: g.clone(),
                color: if it.skip {
                    t.faint
                } else {
                    theme::part_color(idx)
                },
                bg: t.bg,
            })
            .width(44)
            .height(44)
            .into(),
            None => Space::new().width(44).height(44).into(),
        };
        let m = &it.metrics;
        let mut info = format!("{} {}", c.size(m.width, m.height), c.tr("unit-now"));
        if m.holes > 0 {
            info.push_str(&format!(" · {}", c.i.ta("holes", &[("n", m.holes.into())])));
        }
        if let Some(mat) = &it.material {
            info.push_str(&format!(" · {mat}"));
        }
        let placed_badge: Element<'a, Message> = match (&self.result, self.stale) {
            (Some(r), false) => {
                let placed = r
                    .ctx
                    .uids
                    .iter()
                    .position(|u| *u == uid)
                    .and_then(|i| r.placed.get(i))
                    .copied()
                    .unwrap_or(0);
                let need = u64::from(it.qty);
                let (bg, fg) = if placed >= need {
                    (theme::with_alpha(t.success, 0.18), t.success)
                } else {
                    (theme::with_alpha(t.danger, 0.18), t.danger)
                };
                tip(
                    c,
                    pill(format!("{placed}/{need}"), bg, fg),
                    c.tr("tip-placed"),
                )
            }
            _ => Space::new().into(),
        };
        let qty = row![
            mini_button(
                c,
                icons::MINUS,
                Message::QtyStep(uid, -1),
                t.muted,
                String::new()
            ),
            num_input(
                c,
                &self.buf(&Field::ItemQty(uid), it.qty.to_string()),
                52.0,
                move |s| Message::Edit(Field::ItemQty(uid), s)
            ),
            mini_button(
                c,
                icons::PLUS,
                Message::QtyStep(uid, 1),
                t.muted,
                String::new()
            ),
        ]
        .spacing(2)
        .align_y(Alignment::Center);
        let name_color = if it.skip { t.muted } else { t.text };
        let top = row![
            thumb,
            column![
                row![
                    text(format!("{}.", idx + 1))
                        .size(theme::FONT_S)
                        .color(t.muted),
                    text(&it.name)
                        .size(theme::FONT_M)
                        .font(theme::INTER_SEMIBOLD)
                        .color(name_color)
                        .width(Length::Fill)
                        .wrapping(iced::widget::text::Wrapping::WordOrGlyph),
                ]
                .spacing(4),
                row![muted(c, info).width(Length::Fill), placed_badge]
                    .spacing(4)
                    .align_y(Alignment::Center),
            ]
            .spacing(3)
            .width(Length::Fill)
            .clip(true),
            qty,
        ]
        .spacing(theme::S2)
        .align_y(Alignment::Center);
        let mut body_col = column![top].spacing(theme::S2);
        if selected && !many {
            body_col = body_col.push(self.item_details(c, it));
        }
        button(body_col)
            .width(Length::Fill)
            .padding([6, 8])
            .style(theme::row_button(t, selected))
            .on_press(Message::SelectItem(Some(uid)))
            .into()
    }

    /// Per-item overrides, shown under the selected row.
    pub(crate) fn item_details<'a>(
        &'a self,
        c: Ctx<'a>,
        it: &'a nest_core::project::JobItem,
    ) -> Element<'a, Message> {
        let t = c.t;
        let uid = it.uid;
        let job_rot = Choice(
            None,
            format!(
                "{} ({})",
                c.tr("from-job"),
                rotation_label(c, self.doc.job.rotation)
            ),
        );
        let mut rots: Vec<Choice<Option<Rotation>>> = vec![job_rot.clone()];
        rots.extend(
            Rotation::ALL
                .iter()
                .map(|r| Choice(Some(*r), rotation_label(c, *r))),
        );
        let cur_rot = rots.iter().find(|x| x.0 == it.rotation).cloned();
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
        let cur_mat = mats.iter().find(|x| x.0 == it.material).cloned();
        let mut grid = column![
            field(
                c,
                c.tr("item-name"),
                text_input("", &self.buf(&Field::ItemName(uid), it.name.clone()))
                    .on_input(move |s| Message::Edit(Field::ItemName(uid), s))
                    .size(theme::FONT_M)
                    .padding([5, 8])
                    .style(theme::input(t))
            ),
            field(
                c,
                c.tr("item-rotation"),
                pick_list(rots, cur_rot.clone(), move |r: Choice<Option<Rotation>>| {
                    Message::ItemRotation(uid, r.0)
                })
                .text_size(theme::FONT_S)
                .padding([4, 8])
                .style(theme::pick(t, cur_rot.as_ref()))
                .menu_style(theme::menu(t))
                .width(Length::Fill)
            ),
            field(
                c,
                c.tr("item-material"),
                pick_list(mats, cur_mat.clone(), move |m: Choice<Option<String>>| {
                    Message::ItemMaterial(uid, m.0)
                })
                .text_size(theme::FONT_S)
                .padding([4, 8])
                .style(theme::pick(t, cur_mat.as_ref()))
                .menu_style(theme::menu(t))
                .width(Length::Fill)
            ),
        ]
        .spacing(theme::S2);
        let mut second = row![].spacing(theme::S2).align_y(Alignment::End);
        if c.advanced {
            second = second.push(field(
                c,
                c.tr("item-priority"),
                num_input(
                    c,
                    &self.buf(&Field::ItemPriority(uid), it.priority.to_string()),
                    64.0,
                    move |s| Message::Edit(Field::ItemPriority(uid), s),
                ),
            ));
        }
        if self.settings.features.grain {
            let gs: Vec<Choice<GrainChoice>> = GrainChoice::ALL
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
            let cur = gs.iter().find(|g| g.0 == it.grain).cloned();
            second = second.push(field(
                c,
                c.tr("item-grain"),
                pick_list(gs, cur.clone(), move |g: Choice<GrainChoice>| {
                    Message::ItemGrain(uid, g.0)
                })
                .text_size(theme::FONT_S)
                .padding([4, 8])
                .style(theme::pick(t, cur.as_ref()))
                .menu_style(theme::menu(t)),
            ));
        }
        second = second.push(Space::new().width(Length::Fill));
        if let Some(part) = &it.part {
            second = second.push(mini_button(
                c,
                icons::PACKAGE,
                Message::Library(crate::library_ui::LibMsg::Reveal(
                    part.part_id.clone(),
                    it.name.clone(),
                )),
                t.muted,
                c.tr("tip-show-in-library"),
            ));
        }
        second = second
            .push(tool_button(
                c,
                if it.skip { icons::EYE } else { icons::EYE_OFF },
                if it.skip {
                    c.tr("item-include")
                } else {
                    c.tr("item-skip")
                },
                Some(Message::SkipItem(uid, !it.skip)),
                Btn::Ghost,
                c.tr("tip-skip"),
            ))
            .push(mini_button(
                c,
                icons::COPY,
                Message::DuplicateItem(uid),
                t.muted,
                c.tr("tip-duplicate"),
            ))
            .push(mini_button(
                c,
                icons::TRASH_2,
                Message::RemoveItem(uid),
                t.danger,
                c.tr("tip-remove"),
            ));
        grid = grid.push(second);
        let m = &it.metrics;
        grid = grid.push(
            muted(
                c,
                c.i.ta(
                    "item-facts",
                    &[
                        ("area", c.len_area(m.net_area).into()),
                        ("cut", c.len(m.cut_length).into()),
                        ("pierces", m.pierces.into()),
                        ("file", it.source.clone().into()),
                    ],
                ),
            )
            .width(Length::Fill)
            .wrapping(iced::widget::text::Wrapping::WordOrGlyph),
        );
        container(grid)
            .padding(Padding {
                top: 4.0,
                bottom: 2.0,
                left: 52.0,
                right: 0.0,
            })
            .into()
    }

    fn center<'a>(&'a self, c: Ctx<'a>) -> Element<'a, Message> {
        let t = c.t;
        if self.doc.job.items.is_empty() && self.result.is_none() {
            return self.empty_state(c);
        }
        let labels = CanvasLabels {
            sheet: c.tr("cv-sheet"),
            used: c.tr("cv-used"),
            remnant: c.tr("cv-remnant"),
            unit: c.tr("unit-now"),
            units: c.units,
            decimals: c.decimals,
        };
        let names = self.canvas_names();
        let cv = canvas(SheetCanvas {
            scene: &self.scene,
            geo: self.canvas_geo(),
            names,
            camera: self.camera,
            cache: &self.canvas_cache,
            generation: self.scene_gen,
            tokens: t,
            display: Display {
                show_ids: self.settings.view.show_ids,
                show_origin: self.settings.view.show_machine_origin,
                show_margins: self.settings.view.show_margins,
                show_halo: self.settings.view.show_spacing_halo,
                show_dead_zones: self.settings.view.show_dead_zones,
                mono: self.settings.view.color_by == ColorBy::Mono,
                status: self.settings.view.color_by == ColorBy::Status,
                quality: self.settings.view.render_quality,
            },
            cut: self
                .lib
                .sheet_status
                .iter()
                .map(|s| *s == nest_core::model::SheetStatus::Cut)
                .collect(),
            selected: self.canvas_selected(),
            labels,
            edit: self.edit_view(),
        })
        .width(Length::Fill)
        .height(Length::Fill);
        let cv: Element<'_, Message> = Element::from(cv).map(Message::Canvas);

        // floating controls over the canvas
        let has_result = self.result.is_some();
        let mode = if has_result {
            segmented(
                c,
                &[
                    (CanvasMode::Parts, c.tr("cv-mode-parts")),
                    (CanvasMode::Sheets, c.tr("cv-mode-sheets")),
                ],
                self.canvas_mode,
                Message::CanvasMode,
            )
        } else {
            container(muted(c, c.tr("cv-preview")))
                .padding([6, 10])
                .style(theme::card(t))
                .into()
        };
        let zoom = container(
            row![
                icon_button(
                    c,
                    icons::ZOOM_OUT,
                    Some(Message::ZoomBy(0.8)),
                    c.hint("tip-zoom-out", Action::ZoomOut)
                ),
                icon_button(
                    c,
                    icons::MAXIMIZE,
                    Some(Message::FitAll),
                    c.hint("tip-fit", Action::Fit)
                ),
                icon_button(
                    c,
                    icons::ZOOM_IN,
                    Some(Message::ZoomBy(1.25)),
                    c.hint("tip-zoom-in", Action::ZoomIn)
                ),
            ]
            .spacing(2),
        )
        .padding(2)
        .style(theme::card(t));
        let mut top = row![mode, Space::new().width(Length::Fill)].align_y(Alignment::Center);
        if let Some(bar) = self.compact_question(c) {
            top = top.push(bar);
            top = top.push(Space::new().width(theme::S2));
        }
        if self.stale && has_result && self.canvas_mode == CanvasMode::Sheets {
            top = top.push(
                container(
                    row![
                        icon(icons::TRIANGLE_ALERT, 13.0, t.warning),
                        text(c.tr("cv-stale")).size(theme::FONT_S)
                    ]
                    .spacing(6)
                    .align_y(Alignment::Center),
                )
                .padding([6, 10])
                .style(theme::tinted(t, t.warning)),
            );
            top = top.push(Space::new().width(theme::S2));
        }
        top = top.push(zoom);
        let mut overlay = column![top]
            .padding(theme::S3)
            .spacing(theme::S2)
            .width(Length::Fill)
            .height(Length::Fill);
        if let Some(card) = self.hover_card(c) {
            overlay = overlay.push(card);
        }
        overlay = overlay.push(Space::new().height(Length::Fill));
        if self.canvas_mode == CanvasMode::Sheets && !self.scene.sheets.is_empty() {
            overlay = overlay.push(self.sheet_strip(c));
        }
        let mut layers = stack![
            container(cv).style(move |_| container::Style {
                background: Some(iced::Background::Color(t.canvas)),
                ..container::Style::default()
            }),
            overlay
        ];
        if self.drop_hover {
            layers = layers.push(
                container(center(
                    column![
                        icon(icons::UPLOAD, 36.0, t.accent),
                        strong(c.tr("drop-here"), theme::FONT_XL)
                    ]
                    .spacing(theme::S2)
                    .align_x(Alignment::Center),
                ))
                .width(Length::Fill)
                .height(Length::Fill)
                .padding(theme::S6)
                .style(theme::drop_zone(t, true)),
            );
        }
        layers.width(Length::Fill).height(Length::Fill).into()
    }

    /// Name, size and angle of the part under the pointer. A widget above the canvas, because text
    /// drawn by the canvas itself (part numbers) would show through a card drawn there.
    fn hover_card<'a>(&'a self, c: Ctx<'a>) -> Option<Element<'a, Message>> {
        let t = c.t;
        let part = self.scene.parts.get(self.hover_part?)?;
        let g = self.canvas_geo().get(part.item)?;
        let name = self
            .canvas_names()
            .into_iter()
            .nth(part.item)
            .unwrap_or_default();
        let mut col = column![
            text(format!("#{}  {name}", part.item + 1))
                .size(theme::FONT_M)
                .font(theme::INTER_SEMIBOLD),
            muted(
                c,
                format!(
                    "{} {} {}",
                    c.tr("cv-size"),
                    c.size(g.bbox.width(), g.bbox.height()),
                    c.tr("unit-now")
                )
            ),
        ]
        .spacing(2);
        if part.sheet.is_some() {
            let mirrored = if part.mirrored {
                format!("  ·  {}", c.tr("cv-mirrored"))
            } else {
                String::new()
            };
            col = col.push(muted(
                c,
                format!(
                    "{} {}{mirrored}",
                    c.tr("cv-angle"),
                    ltr(&format!("{:.1}°", part.angle))
                ),
            ));
        }
        Some(
            container(col)
                .padding([8, 10])
                .max_width(320)
                .style(theme::card(t))
                .into(),
        )
    }

    fn sheet_strip<'a>(&'a self, c: Ctx<'a>) -> Element<'a, Message> {
        let t = c.t;
        let mut r = row![].spacing(theme::S2).align_y(Alignment::Center);
        for (i, sh) in self.scene.sheets.iter().enumerate() {
            let util = sh.utilization;
            let col = if util >= 0.75 {
                t.success
            } else if util >= 0.5 {
                t.warning
            } else {
                t.danger
            };
            let mut content = column![
                row![
                    text(format!("S{}", i + 1))
                        .size(theme::FONT_M)
                        .font(theme::INTER_SEMIBOLD),
                    Space::new().width(Length::Fill),
                    if sh.repeat > 1 {
                        text(format!("×{}", sh.repeat))
                            .size(theme::FONT_S)
                            .color(t.accent)
                    } else {
                        text("")
                    },
                ]
                .spacing(6),
                progress_bar(0.0..=1.0, util as f32)
                    .girth(4)
                    .style(move |_| iced::widget::progress_bar::Style {
                        background: iced::Background::Color(t.surface3),
                        bar: iced::Background::Color(col),
                        border: iced::Border {
                            radius: 2.0.into(),
                            ..iced::Border::default()
                        },
                    }),
                text(format!(
                    "{}  ·  {}",
                    ltr(&format!("{:.1} %", util * 100.0)),
                    c.i.ta("n-parts", &[("n", sh.parts.into())])
                ))
                .size(theme::FONT_XS)
                .color(t.muted),
            ]
            .spacing(4)
            .width(120);
            if self.scene.sheets.len() > 1 && sh.material != self.scene.sheets[0].material {
                content = content.push(
                    text(sh.material.clone())
                        .size(theme::FONT_XS)
                        .color(t.muted),
                );
            }
            r = r.push(
                button(content)
                    .padding([6, 8])
                    .style(theme::button(t, Btn::Secondary))
                    .on_press(Message::ShowSheet(i)),
            );
        }
        container(scrollable(r).direction(scrollable::Direction::Horizontal(
            scrollable::Scrollbar::new().width(4).scroller_width(4),
        )))
        .padding(6)
        .style(theme::card(t))
        .into()
    }

    fn empty_state<'a>(&'a self, c: Ctx<'a>) -> Element<'a, Message> {
        let t = c.t;
        let mut col = column![
            container(icon(icons::LAYERS, 34.0, t.accent))
                .padding(14)
                .style(theme::badge(t.accent_soft, t.accent)),
            text(c.tr("empty-title"))
                .size(theme::FONT_HERO)
                .font(theme::INTER_SEMIBOLD),
            text(c.tr("empty-sub")).size(theme::FONT_L).color(t.muted),
            row![
                tool_button(
                    c,
                    icons::FILE_PLUS,
                    c.tr("empty-files"),
                    Some(Message::PickFiles),
                    Btn::Primary,
                    c.hint("tip-import", Action::Import)
                ),
                tool_button(
                    c,
                    icons::FOLDER_OPEN,
                    c.tr("empty-folder"),
                    Some(Message::PickFolder),
                    Btn::Secondary,
                    c.hint("tip-import-folder", Action::ImportFolder)
                ),
            ]
            .spacing(theme::S2),
            row![
                tool_button(
                    c,
                    icons::PACKAGE,
                    c.tr("empty-library"),
                    Some(Message::Library(crate::library_ui::LibMsg::Open(
                        crate::library_ui::LibTab::Parts
                    ))),
                    Btn::Ghost,
                    c.hint("lib-tip-open", Action::QuickAdd)
                ),
                tool_button(
                    c,
                    icons::LAYERS,
                    c.tr("empty-nests"),
                    Some(Message::Library(crate::library_ui::LibMsg::Open(
                        crate::library_ui::LibTab::Nests
                    ))),
                    Btn::Ghost,
                    String::new()
                ),
            ]
            .spacing(theme::S2),
            row![
                step(c, "1", c.tr("empty-step1")),
                step(c, "2", c.tr("empty-step2")),
                step(c, "3", c.tr("empty-step3")),
            ]
            .spacing(theme::S4),
        ]
        .spacing(theme::S4)
        .align_x(Alignment::Center)
        .max_width(640);
        if !self.settings.recent.is_empty() {
            let mut rec = column![section(c, c.tr("empty-recent"))].spacing(2);
            for p in self.settings.recent.iter().take(6) {
                rec = rec.push(
                    button(
                        row![
                            icon(icons::CLOCK, 13.0, t.faint),
                            text(p.clone()).size(theme::FONT_M)
                        ]
                        .spacing(theme::S2)
                        .align_y(Alignment::Center),
                    )
                    .width(Length::Fill)
                    .padding([5, 8])
                    .style(theme::row_button(t, false))
                    .on_press(Message::OpenRecent(p.clone())),
                );
            }
            col = col.push(container(rec).width(Length::Fill));
        }
        container(center(col))
            .padding(theme::S6)
            .width(Length::Fill)
            .height(Length::Fill)
            .style(theme::drop_zone(t, self.drop_hover))
            .into()
    }

    fn result_panel<'a>(&'a self, c: Ctx<'a>) -> Element<'a, Message> {
        let t = c.t;
        let mut col = column![].spacing(theme::S2).padding(Padding {
            top: theme::S3,
            bottom: theme::S3,
            left: theme::S3,
            // room for the scrollbar
            right: theme::S4,
        });
        if self.editable() {
            col = col.push(segmented(
                c,
                &[
                    (SideTab::Result, c.tr("rp-result")),
                    (SideTab::Edit, c.tr("ed-title")),
                ],
                self.side_tab,
                Message::SideTab,
            ));
            if self.side_tab == SideTab::Edit {
                col = col.push(self.edit_panel(c));
                return scrollable(col).height(Length::Fill).into();
            }
        }
        // job summary
        let mat = self.settings.material(&self.doc.job.material);
        let (sp, ed) = self.doc.job.margins_for(&mat);
        col = col.push(strong(c.tr("rp-job"), theme::FONT_L));
        col = col.push(field(
            c,
            c.tr("rp-job-name"),
            text_input("", &self.buf(&Field::JobName, self.doc.job.name.clone()))
                .on_input(|s| Message::Edit(Field::JobName, s))
                .size(theme::FONT_M)
                .padding([5, 8])
                .style(theme::input(t)),
        ));
        if c.advanced {
            col = col.push(field(
                c,
                c.tr("rp-customer"),
                text_input(
                    "",
                    &self.buf(&Field::Customer, self.doc.job.customer.clone()),
                )
                .on_input(|s| Message::Edit(Field::Customer, s))
                .size(theme::FONT_M)
                .padding([5, 8])
                .style(theme::input(t)),
            ));
        }
        col = col.push(muted(
            c,
            c.i.ta(
                "rp-job-line",
                &[
                    ("material", mat.label().into()),
                    (
                        "sheet",
                        c.size(self.doc.job.sheet.length_mm, self.doc.job.sheet.width_mm)
                            .into(),
                    ),
                    ("spacing", c.len(sp).into()),
                    ("edge", c.len(ed).into()),
                ],
            ),
        ));

        // run progress
        if let Some(run) = &self.run {
            let el = run.started.elapsed().as_secs_f64();
            col = col.push(section(
                c,
                c.tr(if run.improve {
                    "rp-improving"
                } else {
                    "rp-nesting"
                }),
            ));
            let frac = run.limit.map_or(((el / 30.0).fract()) as f32, |l| {
                (el / l.as_secs_f64()).min(1.0) as f32
            });
            col = col.push(progress_bar(0.0..=1.0, frac).girth(6).style(move |_| {
                iced::widget::progress_bar::Style {
                    background: iced::Background::Color(t.surface3),
                    bar: iced::Background::Color(t.accent),
                    border: iced::Border {
                        radius: 3.0.into(),
                        ..iced::Border::default()
                    },
                }
            }));
            let limit = run
                .limit
                .map_or_else(|| "∞".to_string(), |l| format!("{:.0}", l.as_secs_f64()));
            col = col.push(muted(
                c,
                c.i.ta(
                    "rp-progress",
                    &[
                        ("t", format!("{el:.1}").into()),
                        ("limit", limit.into()),
                        ("it", run.iterations.into()),
                    ],
                ),
            ));
        }

        match &self.result {
            None => {
                col = col.push(section(c, c.tr("rp-result")));
                col = col.push(muted(c, c.tr("rp-no-result")));
                col = col.push(self.filler_panel(c));
            }
            Some(r) => {
                let sum = nest_engine::engine::Summary::of(&r.solution);
                col = col.push(section(c, c.tr("rp-result")));
                // big utilization number
                let util = sum.utilization_net * 100.0;
                col = col.push(
                    container(
                        column![
                            row![
                                text(format!("{util:.1}"))
                                    .size(34)
                                    .font(theme::INTER_SEMIBOLD),
                                text("%").size(theme::FONT_XL).color(t.muted),
                                Space::new().width(Length::Fill),
                                column![
                                    text(sum.sheets.to_string())
                                        .size(theme::FONT_XXL)
                                        .font(theme::INTER_SEMIBOLD),
                                    muted(c, c.i.ta("rp-sheets", &[("n", sum.sheets.into())])),
                                ]
                                .align_x(Alignment::End),
                            ]
                            .align_y(Alignment::End)
                            .spacing(4),
                            muted(c, c.tr("rp-utilization")),
                        ]
                        .spacing(2),
                    )
                    .padding(theme::S3)
                    .style(theme::card(t)),
                );
                let stats = r
                    .solution
                    .groups
                    .iter()
                    .fold((0.0, 0.0, 0u64, 0u64), |a, g| {
                        (
                            a.0 + g.stats.cut_length,
                            a.1 + g.stats.last_sheet_used_length,
                            a.2 + g.stats.pierces,
                            a.3 + g.stats.placed,
                        )
                    });
                col = col.push(row![
                    metric(
                        c,
                        match c.units {
                            Units::Mm => format!("{:.1} {}", stats.0 / 1000.0, c.tr("unit-m")),
                            Units::Inch => format!("{:.1} {}", stats.0 / 304.8, c.tr("unit-ft")),
                        },
                        c.tr("rp-cut")
                    ),
                    metric(c, stats.2.to_string(), c.tr("rp-pierces")),
                ]);
                col = col.push(row![
                    metric(
                        c,
                        format!("{:.0} {}", r.weight, c.tr("unit-kg")),
                        c.tr("rp-weight")
                    ),
                    metric(
                        c,
                        format!("{} {}", c.len(stats.1), c.tr("unit-now")),
                        c.tr("rp-last-length")
                    ),
                ]);
                // validation
                col = col.push(section(c, c.tr("rp-validation")));
                let v: Element<'_, Message> = match (r.finished, r.valid()) {
                    (false, _) => muted(c, c.tr("rp-val-waiting")).into(),
                    (true, None) => muted(c, c.tr("rp-val-running")).into(),
                    (true, Some(true)) => container(
                        row![
                            icon(icons::SHIELD_CHECK, 16.0, t.success),
                            body(c.tr("rp-val-ok")).width(Length::Fill)
                        ]
                        .spacing(theme::S2)
                        .align_y(Alignment::Center),
                    )
                    .padding([8, 10])
                    .style(theme::tinted(t, t.success))
                    .into(),
                    (true, Some(false)) => {
                        let mut e = column![
                            row![
                                icon(icons::CIRCLE_X, 16.0, t.danger),
                                body(c.i.ta("rp-val-bad", &[("n", r.errors().into())]))
                            ]
                            .spacing(theme::S2)
                        ]
                        .spacing(4);
                        let mut flat = 0usize;
                        if let Some(reports) = &r.reports {
                            for (gi, rep) in reports.iter().enumerate() {
                                for (k, v) in rep.errors.iter().enumerate().take(8) {
                                    e = e.push(
                                        button(
                                            text(format!(
                                                "S{} · {}",
                                                flat + v.sheet + 1,
                                                c.tr(violation_key(v.kind))
                                            ))
                                            .size(theme::FONT_S),
                                        )
                                        .style(theme::button(t, Btn::Ghost))
                                        .on_press(Message::ShowProblem(flat + v.sheet, k)),
                                    );
                                }
                                flat += r.solution.groups.get(gi).map_or(0, |g| g.sheets.len());
                            }
                        }
                        container(e)
                            .padding([8, 10])
                            .style(theme::tinted(t, t.danger))
                            .into()
                    }
                };
                col = col.push(v);
                col = col.push(self.filler_panel(c));
                // unplaced
                let unplaced: Vec<_> = r
                    .solution
                    .groups
                    .iter()
                    .flat_map(|g| g.unplaced.iter())
                    .collect();
                if !unplaced.is_empty() {
                    col = col.push(section(c, c.tr("rp-unplaced")));
                    for u in unplaced {
                        let idx = u.item as usize;
                        let name = r.ctx.names.get(idx).cloned().unwrap_or_default();
                        let uid = r.ctx.uids.get(idx).copied();
                        let (why, fix) = self.reason(&u.reason, uid);
                        let mut card = column![
                            row![
                                icon(icons::TRIANGLE_ALERT, 14.0, t.warning),
                                text(format!("{name}  ×{}", u.count))
                                    .size(theme::FONT_M)
                                    .font(theme::INTER_SEMIBOLD)
                            ]
                            .spacing(theme::S2)
                            .align_y(Alignment::Center),
                            muted(c, why),
                        ]
                        .spacing(4);
                        if let Some((label, f)) = fix {
                            card = card.push(
                                button(text(label).size(theme::FONT_S))
                                    .padding([4, 10])
                                    .style(theme::button(t, Btn::Selected))
                                    .on_press_maybe(
                                        self.run.is_none().then_some(Message::ApplyFix(f)),
                                    ),
                            );
                        }
                        col = col.push(
                            container(card)
                                .padding([8, 10])
                                .width(Length::Fill)
                                .style(theme::tinted(t, t.warning)),
                        );
                    }
                }
                // sheets list
                if !self.scene.sheets.is_empty() && self.canvas_mode == CanvasMode::Sheets {
                    col = col.push(section(c, c.tr("rp-layouts")));
                    for (i, sh) in self.scene.sheets.iter().enumerate() {
                        let mut line = format!(
                            "S{}  ·  {}  ·  {}",
                            i + 1,
                            ltr(&format!("{:.1} %", sh.utilization * 100.0)),
                            c.i.ta("n-parts", &[("n", sh.parts.into())])
                        );
                        if sh.repeat > 1 {
                            line.push_str(&format!("  ·  ×{}", sh.repeat));
                        }
                        let mut content = column![text(line).size(theme::FONT_M)].spacing(2);
                        if let Some((l, w)) = sh.remnant {
                            content = content.push(muted(
                                c,
                                c.i.ta(
                                    "rp-remnant",
                                    &[("l", c.len(l).into()), ("w", c.len(w).into())],
                                ),
                            ));
                        }
                        col = col.push(
                            button(content)
                                .width(Length::Fill)
                                .padding([5, 8])
                                .style(theme::row_button(t, false))
                                .on_press(Message::ShowSheet(i)),
                        );
                        col = col.push(self.filler_sheet_actions(c, i));
                    }
                }
                col = col.push(muted(
                    c,
                    c.i.ta(
                        "rp-run-line",
                        &[
                            ("t", format!("{:.1}", r.seconds).into()),
                            ("it", r.iterations.into()),
                        ],
                    ),
                ));
                // the seed only matters to someone who wants to repeat a run exactly
                if c.advanced {
                    col = col.push(muted(
                        c,
                        c.i.ta(
                            "rp-seed-line",
                            &[("seed", r.solution.seed.to_string().into())],
                        ),
                    ));
                }
            }
        }
        scrollable(col).height(Length::Fill).into()
    }

    fn status_bar<'a>(&'a self, c: Ctx<'a>) -> Element<'a, Message> {
        let t = c.t;
        let mut left = row![].spacing(theme::S3).align_y(Alignment::Center);
        let status = if let Some(run) = &self.run {
            let best = run.best.map_or(String::new(), |b| {
                c.i.ta(
                    "status-best",
                    &[
                        ("sheets", b.sheets.into()),
                        ("util", format!("{:.1}", b.utilization_net * 100.0).into()),
                    ],
                )
            });
            format!(
                "{}  {best}",
                c.tr(if run.improve {
                    "rp-improving"
                } else {
                    "rp-nesting"
                })
            )
        } else if self.import.as_ref().is_some_and(|s| s.loading > 0) {
            c.tr("status-importing")
        } else if self.exporting {
            c.tr("status-exporting")
        } else if self.validating {
            c.tr("rp-val-running")
        } else {
            c.tr("status-ready")
        };
        let busy = self.run.is_some() || self.busy();
        left = left.push(icon(
            if busy {
                icons::LOADER
            } else {
                icons::CIRCLE_CHECK
            },
            13.0,
            if busy { t.accent } else { t.success },
        ));
        left = left.push(text(status).size(theme::FONT_S).color(t.muted));
        let mut right = row![].spacing(theme::S4).align_y(Alignment::Center);
        if self.settings.features.live_stats
            && let Some(r) = &self.result
        {
            let s = nest_engine::engine::Summary::of(&r.solution);
            right = right.push(
                text(c.i.ta("status-sheets", &[("n", s.sheets.into())]))
                    .size(theme::FONT_S)
                    .color(t.muted),
            );
            right = right.push(
                text(ltr(&format!("{:.1} %", s.utilization_net * 100.0)))
                    .size(theme::FONT_S)
                    .color(t.muted),
            );
            let (ic, col, label) = match r.valid() {
                Some(true) => (icons::SHIELD_CHECK, t.success, c.tr("status-valid")),
                Some(false) => (icons::CIRCLE_X, t.danger, c.tr("status-invalid")),
                None => (icons::CLOCK, t.muted, c.tr("status-unchecked")),
            };
            right = right.push(
                row![
                    icon(ic, 12.0, col),
                    text(label).size(theme::FONT_S).color(col)
                ]
                .spacing(4)
                .align_y(Alignment::Center),
            );
        }
        right = right.push(icon_button(
            c,
            icons::PANEL_LEFT,
            Some(Message::TogglePanel(true)),
            c.tr("tip-panel-left"),
        ));
        right = right.push(icon_button(
            c,
            icons::ROWS_3,
            Some(Message::Table(TableMsg::Toggle)),
            c.tr("tip-panel-table"),
        ));
        right = right.push(icon_button(
            c,
            icons::PANEL_RIGHT,
            Some(Message::TogglePanel(false)),
            c.tr("tip-panel-right"),
        ));
        right = right.push(
            text(format!("v{}", nest_core::VERSION))
                .size(theme::FONT_XS)
                .color(t.muted),
        );
        container(row![left, Space::new().width(Length::Fill), right].align_y(Alignment::Center))
            .padding([2, 12])
            .width(Length::Fill)
            .center_y(STATUS_H)
            .style(theme::bar(t))
            .into()
    }

    fn toasts_view<'a>(&'a self, c: Ctx<'a>) -> Element<'a, Message> {
        let t = c.t;
        let mut col = column![].spacing(theme::S2).align_x(Alignment::End);
        for ts in &self.toasts {
            let (ic, colr) = match ts.kind {
                ToastKind::Success => (icons::CIRCLE_CHECK, t.success),
                ToastKind::Warning => (icons::TRIANGLE_ALERT, t.warning),
                ToastKind::Error => (icons::CIRCLE_X, t.danger),
            };
            let mut r = row![
                icon(ic, 16.0, colr),
                text(ts.text.clone())
                    .size(theme::FONT_M)
                    .width(Length::Fill)
            ]
            .spacing(theme::S2)
            .align_y(Alignment::Center);
            if let Some(f) = &ts.folder {
                r = r.push(
                    button(text(c.tr("open-folder")).size(theme::FONT_S))
                        .padding([4, 8])
                        .style(theme::button(t, Btn::Secondary))
                        .on_press(Message::OpenFolder(f.clone())),
                );
            }
            r = r.push(mini_button(
                c,
                icons::X,
                Message::DismissToast(ts.id),
                t.muted,
                String::new(),
            ));
            col = col.push(
                container(r)
                    .padding([10, 12])
                    .width(380)
                    .style(theme::toast(t, colr)),
            );
        }
        container(col)
            .align_right(Length::Fill)
            .align_bottom(Length::Fill)
            .padding(Padding {
                top: 0.0,
                right: 16.0,
                bottom: 44.0,
                left: 0.0,
            })
            .into()
    }
}

fn chip<'a>(
    c: Ctx<'a>,
    label: String,
    on: bool,
    f: fn(&mut nest_core::project::Job) -> &mut bool,
) -> Element<'a, Message> {
    button(
        row![
            icon(
                if on { icons::CHECK } else { icons::X },
                12.0,
                if on { c.t.accent } else { c.t.faint }
            ),
            text(label).size(theme::FONT_S)
        ]
        .spacing(4)
        .align_y(Alignment::Center),
    )
    .padding([5, 8])
    .style(theme::button(
        c.t,
        if on { Btn::Selected } else { Btn::Secondary },
    ))
    .on_press(Message::JobBool(f, !on))
    .into()
}

fn step<'a>(c: Ctx<'a>, n: &'a str, label: String) -> Element<'a, Message> {
    row![
        container(text(n).size(theme::FONT_S).font(theme::INTER_SEMIBOLD))
            .padding([2, 8])
            .style(theme::badge(c.t.accent_soft, c.t.accent)),
        text(label).size(theme::FONT_M).color(c.t.muted),
    ]
    .spacing(theme::S2)
    .align_y(Alignment::Center)
    .into()
}

/// A centred dialog over a dimmed background; clicking outside closes it when `close` is given.
fn modal<'a>(
    c: Ctx<'a>,
    content: Element<'a, Message>,
    w: f32,
    h: f32,
    close: Option<Message>,
) -> Element<'a, Message> {
    let t = c.t;
    let dialog = container(content)
        .width(Length::Fixed(w))
        .height(Length::Fixed(h))
        .style(theme::dialog(t));
    let bg = mouse_area(
        container(Space::new())
            .width(Length::Fill)
            .height(Length::Fill)
            .style(theme::overlay(t)),
    );
    let bg = match close {
        Some(m) => bg.on_press(m),
        None => bg,
    };
    opaque(stack![bg, center(opaque(dialog)).padding(theme::S6)])
}
