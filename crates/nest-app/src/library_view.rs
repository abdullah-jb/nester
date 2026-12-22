//! Views of the library screen (PLAN §11.10): parts, nests, dialogs and the quick add box.

use crate::app::{App, Message};
use crate::icons;
use crate::library_ui::{
    DefaultEdit, Dialog, Drag, LibMsg, LibTab, PAGE, PartDetails, RenameMode, RenameTarget,
    category_paths,
};
use crate::scene::ItemGeo;
use crate::sheet_canvas::Thumb;
use crate::theme::{self, Btn};
use crate::view::{Choice, rotation_label, styled_pick};
use crate::widgets::{
    Ctx, body, field, icon, icon_button, ltr, mini_button, muted, num_input, section, segmented,
    strong, text_button,
};
use iced::widget::{
    Space, button, canvas, center, checkbox, column, container, mouse_area, opaque, row,
    scrollable, stack, text, text_input,
};
use iced::{Alignment, Element, Length};
use nest_core::library::fmt_num;
use nest_core::model::{Id, NestStatus, SheetStatus};
use nest_core::project::GrainChoice;
use nest_core::settings::{LibraryDoubleClick, LibrarySort, LibraryView, Rotation};
use nest_store::library::{PartRow, PartView};
use std::sync::Arc;

/// Id of the in-place rename field.
pub const RENAME_ID: &str = "library-rename";
/// Id of the quick add field.
pub const QUICK_ID: &str = "library-quick";

fn lib(m: LibMsg) -> Message {
    Message::Library(m)
}

fn input<'a>(
    c: Ctx<'a>,
    hint: String,
    value: &str,
    width: impl Into<Length>,
    on: impl Fn(String) -> LibMsg + 'a,
) -> text_input::TextInput<'a, Message> {
    text_input(&hint, value)
        .on_input(move |s| lib(on(s)))
        .size(theme::FONT_M)
        .padding([5, 8])
        .width(width)
        .style(theme::input(c.t))
}

fn small<'a>(c: Ctx<'a>, label: String, msg: LibMsg, kind: Btn) -> Element<'a, Message> {
    button(text(label).size(theme::FONT_S))
        .padding([4, 10])
        .style(theme::button(c.t, kind))
        .on_press(lib(msg))
        .into()
}

fn status_label(c: Ctx, s: NestStatus) -> String {
    c.tr(&format!("lib-status-{}", s.key().replace('_', "-"))) // i18n-ok: key
}

pub(crate) fn thumb<'a>(c: Ctx<'a>, geo: Option<&Arc<ItemGeo>>, size: f32) -> Element<'a, Message> {
    match geo {
        Some(g) => canvas(Thumb {
            geo: g.clone(),
            color: theme::part_color(0),
            bg: c.t.bg,
        })
        .width(size)
        .height(size)
        .into(),
        None => Space::new().width(size).height(size).into(),
    }
}

impl App {
    pub(crate) fn library_screen<'a>(&'a self, c: Ctx<'a>) -> Element<'a, Message> {
        let t = c.t;
        let l = &self.lib;
        let search = match l.tab {
            LibTab::Parts => input(c, c.tr("lib-search"), &l.text, 320, LibMsg::Search),
            LibTab::Nests => input(
                c,
                c.tr("lib-search-nests"),
                &l.nest_text,
                320,
                LibMsg::NestSearch,
            ),
        };
        let mut header = row![
            strong(c.tr("lib-title"), theme::FONT_XL),
            segmented(
                c,
                &[
                    (LibTab::Parts, c.tr("lib-tab-parts")),
                    (LibTab::Nests, c.tr("lib-tab-nests"))
                ],
                l.tab,
                |tab| lib(LibMsg::Open(tab)),
            ),
            search,
            Space::new().width(Length::Fill),
        ]
        .spacing(theme::S3)
        .align_y(Alignment::Center);
        if l.tab == LibTab::Parts {
            header = header
                .push(text_button(
                    c,
                    c.tr("lib-add-files"),
                    Some(lib(LibMsg::AddToLibrary)),
                    Btn::Primary,
                ))
                .push(text_button(
                    c,
                    c.tr("lib-add-folder"),
                    Some(lib(LibMsg::AddFolderToLibrary)),
                    Btn::Secondary,
                ));
        }
        header = header.push(icon_button(
            c,
            icons::X,
            Some(lib(LibMsg::Close)),
            c.tr("lib-close"),
        ));
        let data = row![
            muted(c, c.tr("lib-data")),
            small(c, c.tr("lib-backup"), LibMsg::Backup, Btn::Ghost),
            small(c, c.tr("lib-restore"), LibMsg::PickRestore, Btn::Ghost),
            small(
                c,
                c.tr("lib-package-export"),
                LibMsg::PickPackageExport,
                Btn::Ghost
            ),
            small(
                c,
                c.tr("lib-package-import"),
                LibMsg::PickPackageImport,
                Btn::Ghost
            ),
            small(
                c,
                c.tr("lib-settings-export"),
                LibMsg::PickSettingsExport,
                Btn::Ghost
            ),
            small(
                c,
                c.tr("lib-settings-import"),
                LibMsg::PickSettingsImport,
                Btn::Ghost
            ),
        ]
        .spacing(theme::S1)
        .align_y(Alignment::Center);
        let body_row = match l.tab {
            LibTab::Parts => row![
                container(self.lib_sidebar(c))
                    .width(240)
                    .height(Length::Fill)
                    .style(theme::panel(t)),
                container(self.lib_parts(c))
                    .width(Length::Fill)
                    .height(Length::Fill),
                container(self.lib_details(c))
                    .width(300)
                    .height(Length::Fill)
                    .style(theme::panel(t)),
            ],
            LibTab::Nests => row![
                container(self.lib_nests(c))
                    .width(Length::Fill)
                    .height(Length::Fill),
                container(self.lib_nest_details(c))
                    .width(320)
                    .height(Length::Fill)
                    .style(theme::panel(t)),
            ],
        };
        let screen = container(column![
            container(column![header, data].spacing(theme::S2))
                .padding([8, 12])
                .width(Length::Fill)
                .style(theme::bar(t)),
            body_row.height(Length::Fill),
        ])
        .width(Length::Fill)
        .height(Length::Fill)
        .style(theme::app_bg(t));
        // a drag released anywhere else is dropped
        mouse_area(screen).on_release(lib(LibMsg::Release)).into()
    }

    fn lib_sidebar<'a>(&'a self, c: Ctx<'a>) -> Element<'a, Message> {
        let t = c.t;
        let l = &self.lib;
        let entry = |label: String, selected: bool, indent: f32| {
            container(body(label))
                .padding(iced::Padding {
                    top: 4.0,
                    bottom: 4.0,
                    left: 8.0 + indent,
                    right: 8.0,
                })
                .width(Length::Fill)
                .style(move |th| {
                    if selected {
                        theme::tinted(t, t.accent)(th)
                    } else {
                        container::Style::default()
                    }
                })
        };
        let mut col = column![].spacing(1).padding(theme::S2);
        let mut views = vec![
            (PartView::All, "lib-view-all"),
            (PartView::Recent, "lib-view-recent"),
            (PartView::MostUsed, "lib-view-most-used"),
            (PartView::Archived, "lib-view-archived"),
        ];
        // the filler mark belongs to the gap filler (features.filler)
        if self.settings.features.filler {
            views.push((PartView::Filler, "lib-view-filler"));
        }
        for (v, key) in views {
            col = col.push(
                mouse_area(entry(c.tr(key), l.category.is_none() && l.view == v, 0.0))
                    .on_press(lib(LibMsg::View(v))),
            );
        }
        col = col.push(
            row![
                section(c, c.tr("lib-categories")),
                Space::new().width(Length::Fill),
                mini_button(
                    c,
                    icons::PLUS,
                    lib(LibMsg::Show(Box::new(Dialog::NewCategory {
                        parent: l.category.clone(),
                        name: String::new(),
                    }))),
                    t.accent,
                    c.tr("lib-new-category")
                ),
            ]
            .align_y(Alignment::End),
        );
        col = col.push(
            mouse_area(entry(
                c.tr("lib-uncategorized"),
                l.view == PartView::Uncategorized,
                0.0,
            ))
            .on_release(lib(LibMsg::DropOnCategory(None))),
        );
        for (id, path) in category_paths(&l.categories) {
            let depth = path.matches(" / ").count();
            let Some(cat) = l.categories.iter().find(|x| x.id == id) else {
                continue;
            };
            if let Some((RenameTarget::Category(r), value)) = &l.rename
                && *r == id
            {
                col = col.push(
                    input(c, String::new(), value, Length::Fill, LibMsg::RenameText)
                        .id(RENAME_ID)
                        .on_submit(lib(LibMsg::RenameDone)),
                );
                continue;
            }
            let count = l.counts.get(&id).copied().unwrap_or(0);
            let label = if count > 0 {
                format!("{}  ({count})", cat.name)
            } else {
                cat.name.clone()
            };
            col = col.push(
                mouse_area(entry(
                    label,
                    l.category.as_ref() == Some(&id),
                    depth as f32 * 14.0,
                ))
                .on_press(lib(LibMsg::DragCategory(id.clone())))
                .on_release(lib(LibMsg::DropOnCategory(Some(id.clone())))),
            );
        }
        // actions of the selected category
        if let Some(id) = &l.category
            && let Some(cat) = l.categories.iter().find(|x| &x.id == id)
        {
            col = col.push(
                row![
                    small(
                        c,
                        c.tr("lib-rename"),
                        LibMsg::Rename(RenameTarget::Category(id.clone()), cat.name.clone()),
                        Btn::Secondary
                    ),
                    small(
                        c,
                        c.tr("lib-delete"),
                        LibMsg::Show(Box::new(Dialog::ConfirmDeleteCategory(id.clone()))),
                        Btn::Danger
                    ),
                    mini_button(
                        c,
                        icons::CHEVRON_UP,
                        lib(LibMsg::Reorder(id.clone(), false)),
                        t.muted,
                        c.tr("lib-move-up")
                    ),
                    mini_button(
                        c,
                        icons::CHEVRON_DOWN,
                        lib(LibMsg::Reorder(id.clone(), true)),
                        t.muted,
                        c.tr("lib-move-down")
                    ),
                ]
                .spacing(theme::S1)
                .align_y(Alignment::Center),
            );
            let others: Vec<Choice<Id>> = category_paths(&l.categories)
                .into_iter()
                .filter(|(i, _)| i != id)
                .map(|(i, p)| Choice(i, p))
                .collect();
            if !others.is_empty() {
                let from = id.clone();
                col = col.push(field(
                    c,
                    c.tr("lib-merge-into"),
                    styled_pick(c, others, None, move |x: Choice<Id>| {
                        lib(LibMsg::MergeCategory(from.clone(), x.0))
                    })
                    .width(Length::Fill),
                ));
            }
        }
        if !l.tags.is_empty() {
            col = col.push(section(c, c.tr("lib-tags")));
            for (tag, n) in &l.tags {
                if let Some((RenameTarget::Tag(r), value)) = &l.rename
                    && r == tag
                {
                    col = col.push(
                        input(c, String::new(), value, Length::Fill, LibMsg::RenameText)
                            .id(RENAME_ID)
                            .on_submit(lib(LibMsg::RenameDone)),
                    );
                    continue;
                }
                let on = l.tag.as_ref() == Some(tag);
                col = col.push(
                    mouse_area(entry(format!("{tag}  ({n})"), on, 0.0))
                        .on_press(lib(LibMsg::Tag(tag.clone()))),
                );
                if on {
                    col = col.push(
                        row![
                            small(
                                c,
                                c.tr("lib-rename"),
                                LibMsg::Rename(RenameTarget::Tag(tag.clone()), tag.clone()),
                                Btn::Secondary
                            ),
                            small(
                                c,
                                c.tr("lib-remove-tag"),
                                LibMsg::RemoveTag(tag.clone()),
                                Btn::Danger
                            ),
                        ]
                        .spacing(theme::S1),
                    );
                }
            }
        }
        scrollable(col).height(Length::Fill).into()
    }

    fn lib_parts<'a>(&'a self, c: Ctx<'a>) -> Element<'a, Message> {
        let t = c.t;
        let l = &self.lib;
        let s = &self.settings.library;
        let sorts: Vec<Choice<LibrarySort>> = LibrarySort::ALL
            .iter()
            .map(|x| {
                let key = format!("lib-sort-{}", x.key().replace('_', "-")); // i18n-ok: key
                Choice(*x, c.tr(&key))
            })
            .collect();
        let sort = sorts.iter().find(|x| x.0 == s.sort).cloned();
        let used: Vec<Choice<Option<bool>>> = vec![
            Choice(None, c.tr("lib-used-any")),
            Choice(Some(true), c.tr("lib-used-yes")),
            Choice(Some(false), c.tr("lib-used-no")),
        ];
        let used_now = used.iter().find(|x| x.0 == l.used).cloned();
        let filters = row![
            styled_pick(c, sorts, sort, |x: Choice<LibrarySort>| lib(LibMsg::Sort(
                x.0
            ))),
            segmented(
                c,
                &[
                    (LibraryView::Grid, c.tr("lib-grid")),
                    (LibraryView::List, c.tr("lib-list"))
                ],
                s.view,
                |v| lib(LibMsg::Layout(v)),
            ),
            styled_pick(c, used, used_now, |x: Choice<Option<bool>>| lib(
                LibMsg::Used(x.0)
            )),
            muted(c, c.tr("lib-size")),
            input(c, c.tr("lib-min"), &l.min_size, 70, LibMsg::MinSize),
            input(c, c.tr("lib-max"), &l.max_size, 70, LibMsg::MaxSize),
            Space::new().width(Length::Fill),
            muted(c, c.i.ta("lib-count", &[("n", l.page.total.into())])),
        ]
        .spacing(theme::S2)
        .align_y(Alignment::Center);

        let mut col = column![filters].spacing(theme::S2).padding(theme::S3);
        if !l.selected.is_empty() {
            col = col.push(self.lib_selection_bar(c));
        }
        // the filler manager (§9.1.2) is the Filler view as a table
        if self.settings.features.filler && l.view == PartView::Filler {
            return col.push(self.filler_table(c)).into();
        }
        if l.page.rows.is_empty() {
            col = col.push(
                container(body(c.tr("lib-empty")))
                    .padding(theme::S6)
                    .width(Length::Fill)
                    .center_x(Length::Fill)
                    .style(theme::drop_zone(t, self.drop_hover)),
            );
        }
        let cards = l.page.rows.iter().map(|r| self.lib_card(c, r, s.view));
        let list: Element<'a, Message> = match s.view {
            LibraryView::Grid => row(cards).spacing(theme::S2).wrap().into(),
            LibraryView::List => column(cards).spacing(2).into(),
        };
        let mut inner = column![list].spacing(theme::S3);
        if l.page.total > l.page.rows.len() {
            inner = inner.push(text_button(
                c,
                c.i.ta("lib-more", &[("n", PAGE.into())]),
                Some(lib(LibMsg::More)),
                Btn::Secondary,
            ));
        }
        col.push(scrollable(inner).height(Length::Fill)).into()
    }

    fn lib_card<'a>(
        &'a self,
        c: Ctx<'a>,
        r: &'a PartRow,
        view: LibraryView,
    ) -> Element<'a, Message> {
        let t = c.t;
        let l = &self.lib;
        let id = r.part.id.clone();
        let selected = l.selected.contains(&id);
        let geo = l.shapes.get(&(id.clone(), r.part.current_rev));
        let size = size_text(r.width, r.height);
        let name: Element<'a, Message> = match &l.rename {
            Some((RenameTarget::Part(p), value)) if *p == id => {
                input(c, String::new(), value, Length::Fill, LibMsg::RenameText)
                    .id(RENAME_ID)
                    .on_submit(lib(LibMsg::RenameDone))
                    .into()
            }
            _ => text(&r.part.name)
                .size(theme::FONT_M)
                .font(theme::INTER_SEMIBOLD)
                // file names have no spaces: break them anywhere rather than cut them off
                .wrapping(text::Wrapping::WordOrGlyph)
                .into(),
        };
        let content: Element<'a, Message> = match view {
            LibraryView::Grid => column![
                thumb(c, geo, 130.0),
                name,
                muted(c, size),
                muted(c, r.part.tags.join(" · ")),
            ]
            .spacing(3)
            .width(150)
            .align_x(Alignment::Center)
            .clip(true)
            .into(),
            LibraryView::List => row![
                thumb(c, geo, 36.0),
                container(name).width(Length::FillPortion(3)),
                muted(c, r.part.code.clone().unwrap_or_default()).width(Length::FillPortion(1)),
                muted(c, size).width(Length::FillPortion(2)),
                muted(c, r.part.tags.join(" · ")).width(Length::FillPortion(2)),
                muted(c, c.i.ta("lib-jobs", &[("n", r.jobs.into())])),
            ]
            .spacing(theme::S3)
            .align_y(Alignment::Center)
            .into(),
        };
        let boxed = container(content).padding(6).style(move |th| {
            if selected {
                theme::tinted(t, t.accent)(th)
            } else {
                theme::card(t)(th)
            }
        });
        mouse_area(boxed)
            .on_press(lib(LibMsg::Press(id.clone())))
            .on_double_click(lib(LibMsg::Activate(id)))
            .into()
    }

    fn lib_selection_bar<'a>(&'a self, c: Ctx<'a>) -> Element<'a, Message> {
        let l = &self.lib;
        let mut cats = vec![Choice(None, c.tr("lib-uncategorized"))];
        cats.extend(
            category_paths(&l.categories)
                .into_iter()
                .map(|(i, p)| Choice(Some(i), p)),
        );
        let archived = l.view == PartView::Archived;
        let mut r = row![
            body(c.i.ta("lib-selected", &[("n", l.selected.len().into())])),
            small(c, c.tr("lib-add-to-job"), LibMsg::AddSelected, Btn::Primary),
            styled_pick(c, cats, None, |x: Choice<Option<Id>>| lib(
                LibMsg::MoveSelected(x.0)
            ))
            .placeholder(c.tr("lib-move-to")),
            small(
                c,
                c.tr("lib-add-tags"),
                LibMsg::Show(Box::new(Dialog::AddTags(String::new()))),
                Btn::Secondary
            ),
            small(
                c,
                c.tr("lib-rename-many"),
                LibMsg::Show(Box::new(Dialog::RenameMany {
                    mode: RenameMode::Replace,
                    a: String::new(),
                    b: String::new(),
                })),
                Btn::Secondary
            ),
            small(c, c.tr("lib-duplicate"), LibMsg::Duplicate, Btn::Secondary),
            small(
                c,
                c.tr("lib-export-dxf"),
                LibMsg::ExportParts,
                Btn::Secondary
            ),
        ]
        .spacing(theme::S2)
        .align_y(Alignment::Center);
        if !archived && l.selected.len() == 1 && self.doc.solution.is_some() {
            r = r.push(small(
                c,
                c.tr("lib-place"),
                LibMsg::PlaceOnSheet,
                Btn::Secondary,
            ));
        }

        r = r.push(self.filler_mark(c));
        if archived {
            r = r
                .push(small(
                    c,
                    c.tr("lib-restore-part"),
                    LibMsg::Archive(false),
                    Btn::Secondary,
                ))
                .push(small(
                    c,
                    c.tr("lib-delete-forever"),
                    LibMsg::Show(Box::new(Dialog::ConfirmDeleteParts)),
                    Btn::Danger,
                ));
        } else {
            r = r.push(small(
                c,
                c.tr("lib-archive"),
                LibMsg::Archive(true),
                Btn::Danger,
            ));
        }
        r.wrap().into()
    }

    fn lib_details<'a>(&'a self, c: Ctx<'a>) -> Element<'a, Message> {
        let t = c.t;
        let l = &self.lib;
        let s = &self.settings.library;
        let mut col = column![].spacing(theme::S2).padding(theme::S3);
        if let Some(r) = self.single_part() {
            let geo = l.shapes.get(&(r.part.id.clone(), r.part.current_rev));
            col = col
                .push(center(thumb(c, geo, 180.0)).height(190))
                .push(strong(r.part.name.clone(), theme::FONT_L))
                .push(muted(
                    c,
                    format!(
                        "{} {mm} · {:.0} {mm}²",
                        ltr(&format!(
                            "{} × {}",
                            fmt_num((r.width * 10.0).round() / 10.0),
                            fmt_num((r.height * 10.0).round() / 10.0)
                        )),
                        r.net_area,
                        mm = c.tr("unit-mm")
                    ),
                ))
                .push(muted(
                    c,
                    c.i.ta("lib-revision", &[("n", r.part.current_rev.into())]),
                ))
                .push(field(
                    c,
                    c.tr("lib-code"),
                    input(c, String::new(), &l.code, Length::Fill, LibMsg::CodeText)
                        .on_submit(lib(LibMsg::SaveDetails)),
                ))
                .push(field(
                    c,
                    c.tr("lib-notes"),
                    input(c, String::new(), &l.notes, Length::Fill, LibMsg::NotesText)
                        .on_submit(lib(LibMsg::SaveDetails)),
                ))
                .push(
                    row![
                        small(c, c.tr("lib-save"), LibMsg::SaveDetails, Btn::Primary),
                        small(
                            c,
                            c.tr("lib-rename"),
                            LibMsg::Rename(
                                RenameTarget::Part(r.part.id.clone()),
                                r.part.name.clone()
                            ),
                            Btn::Secondary
                        ),
                        small(
                            c,
                            c.tr("lib-replace"),
                            LibMsg::ReplaceDrawing,
                            Btn::Secondary
                        ),
                    ]
                    .spacing(theme::S1)
                    .wrap(),
                );
            if let Some(d) = &l.usage
                && d.id == r.part.id
            {
                let (jobs, nests) = (&d.jobs, &d.nests);
                col = col.push(muted(
                    c,
                    c.i.ta(
                        "lib-used-in",
                        &[("jobs", jobs.len().into()), ("nests", nests.len().into())],
                    ),
                ));
                let named = nests
                    .iter()
                    .map(|n| ("lib-use-nest", n))
                    .chain(jobs.iter().map(|n| ("lib-use-job", n)));
                for (key, name) in named.take(8) {
                    col = col.push(muted(c, c.i.ta(key, &[("name", name.clone().into())])));
                }
                col = col.push(self.lib_history(c, d, r.part.current_rev));
            }
        }
        if !l.selected.is_empty() {
            col = col.push(self.lib_defaults(c));
        }

        col = col.push(self.filler_details(c));

        // the open job: a place to drop parts
        let mut items = column![].spacing(2);
        for it in &self.doc.job.items {
            items = items.push(
                row![
                    text(&it.name).size(theme::FONT_S).width(Length::Fill),
                    muted(c, format!("× {}", it.qty)),
                ]
                .spacing(theme::S2),
            );
        }
        if self.doc.job.items.is_empty() {
            items = items.push(muted(c, c.tr("lib-drop-here")));
        }
        let job_box = container(column![section(c, c.tr("lib-in-job")), items].spacing(theme::S1))
            .padding(theme::S3)
            .width(Length::Fill)
            .style(theme::drop_zone(t, l.drag == Some(Drag::Parts)));
        col = col
            .push(mouse_area(job_box).on_release(lib(LibMsg::DropOnJob)))
            .push(field(
                c,
                c.tr("lib-default-qty"),
                num_input(c, &s.default_qty.to_string(), 80.0, |v| {
                    lib(LibMsg::DefaultQty(v))
                }),
            ))
            .push(field(
                c,
                c.tr("lib-double-click"),
                segmented(
                    c,
                    &[
                        (LibraryDoubleClick::AddToJob, c.tr("lib-add-to-job")),
                        (LibraryDoubleClick::OpenEditor, c.tr("lib-rename")),
                    ],
                    s.double_click,
                    |v| lib(LibMsg::DoubleClick(v)),
                ),
            ));
        scrollable(col).height(Length::Fill).into()
    }

    fn lib_nests<'a>(&'a self, c: Ctx<'a>) -> Element<'a, Message> {
        let t = c.t;
        let l = &self.lib;
        let mut statuses = vec![Choice(None, c.tr("lib-status-any"))];
        statuses.extend(
            [
                NestStatus::Draft,
                NestStatus::Sent,
                NestStatus::PartiallyCut,
                NestStatus::Cut,
            ]
            .map(|s| Choice(Some(s), status_label(c, s))),
        );
        let current = statuses.iter().find(|x| x.0 == l.nest_status).cloned();
        let filters = row![
            styled_pick(c, statuses, current, |x: Choice<Option<NestStatus>>| lib(
                LibMsg::NestStatus(x.0)
            )),
            checkbox(l.nest_archived)
                .label(c.tr("lib-view-archived"))
                .on_toggle(|a| lib(LibMsg::NestArchived(a)))
                .size(16)
                .text_size(theme::FONT_S),
        ]
        .spacing(theme::S3)
        .align_y(Alignment::Center);
        let mut list = column![].spacing(theme::S1);
        if l.nests.is_empty() {
            list = list.push(muted(c, c.tr("lib-no-nests")));
        }
        for n in &l.nests {
            let id = n.nest.id.clone();
            let selected = l.nest_selected.as_ref() == Some(&id);
            let picture: Element<'a, Message> = match &n.thumbnail {
                Some(png) => {
                    iced::widget::image(iced::widget::image::Handle::from_bytes(png.clone()))
                        .width(120)
                        .height(64)
                        .into()
                }
                None => Space::new().width(120).height(64).into(),
            };
            let line = row![
                picture,
                column![
                    strong(n.nest.name.clone(), theme::FONT_M),
                    muted(
                        c,
                        [
                            n.customer.clone(),
                            n.stats.materials.join(", "),
                            n.nest.updated_at.get(..10).unwrap_or_default().to_owned(),
                        ]
                        .into_iter()
                        .filter(|s| !s.is_empty())
                        .collect::<Vec<_>>()
                        .join(" · ")
                    ),
                ]
                .spacing(2)
                .width(Length::Fill),
                muted(
                    c,
                    c.i.ta(
                        "lib-nest-facts",
                        &[
                            ("sheets", n.stats.sheets.into()),
                            ("util", format!("{:.1}", n.stats.utilization * 100.0).into()),
                        ]
                    )
                ),
                muted(c, status_label(c, n.nest.status)),
            ]
            .spacing(theme::S3)
            .align_y(Alignment::Center);
            list = list.push(
                button(line)
                    .width(Length::Fill)
                    .padding(6)
                    .style(theme::row_button(t, selected))
                    .on_press(lib(LibMsg::SelectNest(id))),
            );
        }
        column![filters, scrollable(list).height(Length::Fill)]
            .spacing(theme::S2)
            .padding(theme::S3)
            .into()
    }

    /// Older drawings of the part (`features.revisions`).
    fn lib_history<'a>(
        &'a self,
        c: Ctx<'a>,
        d: &'a PartDetails,
        current: u32,
    ) -> Element<'a, Message> {
        let mut col = column![].spacing(theme::S1);
        if !self.settings.features.revisions || d.revisions.len() < 2 {
            return col.into();
        }
        col = col.push(section(c, c.tr("lib-history")));
        for r in &d.revisions {
            let text = c.i.ta(
                "lib-history-line",
                &[
                    ("n", r.rev.into()),
                    (
                        "date",
                        r.created_at.get(..10).unwrap_or_default().to_owned().into(),
                    ),
                    ("size", size_text(r.width, r.height).into()),
                ],
            );
            let mut line = row![muted(c, text)]
                .spacing(theme::S2)
                .align_y(Alignment::Center);
            if r.rev != current {
                line = line.push(small(
                    c,
                    c.tr("lib-use-this"),
                    LibMsg::RestoreRevision(d.id.clone(), r.rev),
                    Btn::Secondary,
                ));
            }
            col = col.push(line.wrap());
        }
        col.into()
    }

    /// What the selected parts ask for in every job they are added to.
    fn lib_defaults<'a>(&'a self, c: Ctx<'a>) -> Element<'a, Message> {
        let l = &self.lib;
        // with several parts selected nothing is pre-selected: a choice applies to all of them
        let d = self
            .single_part()
            .and_then(|r| l.usage.as_ref().filter(|d| d.id == r.part.id))
            .map(|d| d.defaults);
        let mut rots: Vec<Choice<Option<Rotation>>> = vec![Choice(None, c.tr("from-job"))];
        rots.extend(
            Rotation::ALL
                .iter()
                .map(|r| Choice(Some(*r), rotation_label(c, *r))),
        );
        let rot = d.and_then(|d| rots.iter().find(|x| x.0 == d.rotation).cloned());
        let mut col = column![
            section(c, c.tr("lib-defaults")),
            field(
                c,
                c.tr("item-rotation"),
                styled_pick(c, rots, rot, |r: Choice<Option<Rotation>>| lib(
                    LibMsg::Default(DefaultEdit::Rotation(r.0))
                )),
            ),
        ]
        .spacing(theme::S2);
        if self.settings.features.grain {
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
            let grain = d.and_then(|d| grains.iter().find(|x| x.0 == d.grain).cloned());
            col = col.push(field(
                c,
                c.tr("item-grain"),
                styled_pick(c, grains, grain, |g: Choice<GrainChoice>| {
                    lib(LibMsg::Default(DefaultEdit::Grain(g.0)))
                }),
            ));
        }
        if self.settings.features.mirror {
            col = col.push(
                checkbox(d.is_none_or(|d| !d.no_mirror))
                    .label(c.tr("lib-may-mirror"))
                    .on_toggle(|on| lib(LibMsg::Default(DefaultEdit::Mirror(on))))
                    .size(16)
                    .text_size(theme::FONT_S),
            );
        }
        let priority = d.map(|d| d.priority.to_string()).unwrap_or_default();
        col.push(field(
            c,
            c.tr("item-priority"),
            num_input(c, &priority, 64.0, |s| {
                lib(LibMsg::Default(DefaultEdit::Priority(
                    s.trim().parse().unwrap_or(0),
                )))
            }),
        ))
        .into()
    }

    fn lib_nest_details<'a>(&'a self, c: Ctx<'a>) -> Element<'a, Message> {
        let l = &self.lib;
        let mut col = column![].spacing(theme::S2).padding(theme::S3);
        let selected = l
            .nest_selected
            .as_ref()
            .and_then(|id| l.nests.iter().find(|n| &n.nest.id == id));
        if let Some(n) = selected {
            let id = n.nest.id.clone();
            let title: Element<'a, Message> = match &l.rename {
                Some((RenameTarget::Nest(r), value)) if *r == id => {
                    input(c, String::new(), value, Length::Fill, LibMsg::RenameText)
                        .id(RENAME_ID)
                        .on_submit(lib(LibMsg::RenameDone))
                        .into()
                }
                _ => strong(n.nest.name.clone(), theme::FONT_L).into(),
            };
            let add_parts = small(
                c,
                c.tr("lib-add-nest-parts"),
                LibMsg::AddNestParts(id.clone()),
                Btn::Secondary,
            );
            col = col
                .push(title)
                .push(muted(c, status_label(c, n.nest.status)))
                .push(
                    row![
                        small(
                            c,
                            c.tr("lib-open"),
                            LibMsg::OpenNest(id.clone()),
                            Btn::Primary
                        ),
                        muted(c, c.tr("lib-repeat")),
                        input(c, "1".into(), &l.repeat, 60, LibMsg::RepeatText), // i18n-ok: number
                    ]
                    .spacing(theme::S2)
                    .align_y(Alignment::Center),
                )
                .push(add_parts)
                .push(
                    row![
                        small(
                            c,
                            c.tr("lib-rename"),
                            LibMsg::Rename(RenameTarget::Nest(id.clone()), n.nest.name.clone()),
                            Btn::Secondary
                        ),
                        small(
                            c,
                            c.tr("lib-duplicate"),
                            LibMsg::DuplicateNest(id.clone()),
                            Btn::Secondary
                        ),
                        small(
                            c,
                            c.tr(if n.nest.archived {
                                "lib-restore-part"
                            } else {
                                "lib-archive"
                            }),
                            LibMsg::ArchiveNest(id.clone(), !n.nest.archived),
                            Btn::Secondary
                        ),
                    ]
                    .spacing(theme::S1)
                    .wrap(),
                );
            if matches!(n.nest.status, NestStatus::Draft | NestStatus::Sent) {
                let sent = n.nest.status == NestStatus::Sent;
                col = col.push(small(
                    c,
                    c.tr(if sent { "lib-unsend" } else { "lib-send" }),
                    LibMsg::SetSent(id.clone(), !sent),
                    Btn::Secondary,
                ));
            }
            if let Some((v_id, versions)) = &l.versions
                && *v_id == id
                && versions.len() > 1
            {
                col = col.push(section(c, c.tr("lib-versions")));
                for v in versions {
                    let text = c.i.ta(
                        "lib-version-line",
                        &[
                            ("n", v.version.into()),
                            (
                                "date",
                                v.created_at.get(..10).unwrap_or_default().to_owned().into(),
                            ),
                            ("sheets", v.stats.sheets.into()),
                        ],
                    );
                    col = col.push(
                        row![
                            muted(c, text),
                            small(
                                c,
                                c.tr("lib-open"),
                                LibMsg::OpenVersion(id.clone(), v.version),
                                Btn::Secondary
                            )
                        ]
                        .spacing(theme::S2)
                        .align_y(Alignment::Center),
                    );
                }
            }
        }
        // cut state of the nest that is open on the canvas
        if let (Some(o), Some(r)) = (&l.open_nest, &self.result) {
            let title = c.i.ta("lib-open-now", &[("name", o.name.clone().into())]);
            col = col
                .push(Space::new().height(theme::S3))
                // not a section header: those are upper-cased, and this holds a name
                .push(strong(title, theme::FONT_S))
                .push(muted(
                    c,
                    c.tr(if o.old {
                        "lib-old-version"
                    } else {
                        "lib-mark-cut"
                    }),
                ));
            if o.newer && self.settings.features.revisions {
                col = col.push(small(
                    c,
                    c.tr("lib-update"),
                    LibMsg::UpdateRevisions(o.nest_id.clone()),
                    Btn::Secondary,
                ));
            }
            let sheets = r.solution.groups.iter().flat_map(|g| g.sheets.iter());
            for (i, sh) in sheets.enumerate().filter(|_| !o.old) {
                let cut = l.sheet_status.get(i) == Some(&SheetStatus::Cut);
                col = col.push(
                    checkbox(cut)
                        .label(c.i.ta(
                            "lib-sheet",
                            &[
                                ("n", (i + 1).into()),
                                ("repeat", sh.repeat.into()),
                                ("parts", sh.placements.len().into()),
                            ],
                        ))
                        .on_toggle(move |on| lib(LibMsg::MarkSheet(i, on)))
                        .size(16)
                        .text_size(theme::FONT_S),
                );
            }
            col = col.push(
                row![
                    small(
                        c,
                        c.tr("lib-remaining"),
                        LibMsg::Remaining(o.nest_id.clone()),
                        Btn::Secondary
                    ),
                    small(c, c.tr("lib-save-new"), LibMsg::SaveNew, Btn::Secondary),
                ]
                .spacing(theme::S1)
                .wrap(),
            );
        }
        scrollable(col).height(Length::Fill).into()
    }

    pub(crate) fn library_dialog<'a>(&'a self, c: Ctx<'a>) -> Option<Element<'a, Message>> {
        let t = c.t;
        let d = self.lib.dialog.as_ref()?;
        let mut col = column![].spacing(theme::S3);
        let mut ok = c.tr("lib-ok");
        let mut danger = false;
        match d {
            Dialog::NewCategory { name, .. } => {
                col = col
                    .push(strong(c.tr("lib-new-category"), theme::FONT_L))
                    .push(
                        input(c, c.tr("lib-name"), name, Length::Fill, LibMsg::DialogA)
                            .on_submit(lib(LibMsg::DialogOk)),
                    );
            }
            Dialog::AddTags(tags) => {
                col = col.push(strong(c.tr("lib-add-tags"), theme::FONT_L)).push(
                    input(
                        c,
                        c.tr("lib-tags-hint"),
                        tags,
                        Length::Fill,
                        LibMsg::DialogA,
                    )
                    .on_submit(lib(LibMsg::DialogOk)),
                );
            }
            Dialog::RenameMany { mode, a, b } => {
                col = col
                    .push(strong(c.tr("lib-rename-many"), theme::FONT_L))
                    .push(segmented(
                        c,
                        &[
                            (RenameMode::Replace, c.tr("lib-mode-replace")),
                            (RenameMode::Affix, c.tr("lib-mode-affix")),
                            (RenameMode::Pattern, c.tr("lib-mode-pattern")),
                        ],
                        *mode,
                        |m| lib(LibMsg::DialogMode(m)),
                    ));
                let (first, second) = match mode {
                    RenameMode::Replace => (c.tr("lib-find"), Some(c.tr("lib-replace-with"))),
                    RenameMode::Affix => (c.tr("lib-prefix"), Some(c.tr("lib-suffix"))),
                    RenameMode::Pattern => (c.tr("lib-pattern-hint"), None),
                };
                col = col.push(input(c, first, a, Length::Fill, LibMsg::DialogA));
                if let Some(h) = second {
                    col = col.push(input(c, h, b, Length::Fill, LibMsg::DialogB));
                }
                let mut preview = column![].spacing(2);
                for (_, old, new) in self.rename_preview().into_iter().take(200) {
                    let (label, color) = match new {
                        Some(n) => (n, t.text),
                        None => (c.tr("lib-empty-name"), t.danger),
                    };
                    preview = preview.push(
                        row![
                            muted(c, old).width(Length::Fill),
                            text(label)
                                .size(theme::FONT_S)
                                .color(color)
                                .width(Length::Fill),
                        ]
                        .spacing(theme::S3),
                    );
                }
                col = col.push(scrollable(preview).height(220));
            }
            Dialog::ConfirmDeleteCategory(id) => {
                let parts = self.lib.counts.get(id).copied().unwrap_or(0);
                let subs = self
                    .lib
                    .categories
                    .iter()
                    .filter(|x| x.parent_id.as_ref() == Some(id))
                    .count();
                col = col.push(body(c.i.ta(
                    "lib-confirm-delete-category",
                    &[("parts", parts.into()), ("subs", subs.into())],
                )));
                ok = c.tr("lib-delete");
                danger = true;
            }
            Dialog::ConfirmDeleteParts => {
                col = col.push(body(c.i.ta(
                    "lib-confirm-delete-parts",
                    &[("n", self.lib.selected.len().into())],
                )));
                ok = c.tr("lib-delete-forever");
                danger = true;
            }
            Dialog::ConfirmRestore(p) => {
                col = col.push(body(c.i.ta(
                    "lib-confirm-restore",
                    &[("file", p.display().to_string().into())],
                )));
                ok = c.tr("lib-restore");
                danger = true;
            }
        }
        col = col.push(
            row![
                Space::new().width(Length::Fill),
                text_button(
                    c,
                    c.tr("cancel"),
                    Some(lib(LibMsg::DialogCancel)),
                    Btn::Secondary
                ),
                text_button(
                    c,
                    ok,
                    Some(lib(LibMsg::DialogOk)),
                    if danger { Btn::Danger } else { Btn::Primary }
                ),
            ]
            .spacing(theme::S2),
        );
        Some(overlay(c, col.into(), 520.0))
    }

    pub(crate) fn quick_box<'a>(&'a self, c: Ctx<'a>) -> Option<Element<'a, Message>> {
        let t = c.t;
        let q = self.lib.quick.as_ref()?;
        let mut col = column![
            row![
                strong(c.tr("lib-quick-title"), theme::FONT_L),
                Space::new().width(Length::Fill),
                icon(icons::SEARCH, 14.0, t.muted),
            ],
            input(
                c,
                c.tr("lib-quick-hint"),
                &q.text,
                Length::Fill,
                LibMsg::QuickText
            )
            .id(QUICK_ID)
            .on_submit(lib(LibMsg::QuickAdd)),
        ]
        .spacing(theme::S2);
        for (i, r) in q.rows.rows.iter().enumerate() {
            col = col.push(
                button(
                    row![
                        text(&r.part.name).size(theme::FONT_M).width(Length::Fill),
                        muted(c, r.part.code.clone().unwrap_or_default()),
                        muted(c, size_text(r.width, r.height)),
                    ]
                    .spacing(theme::S3),
                )
                .width(Length::Fill)
                .padding([5, 8])
                .style(theme::row_button(t, i == q.selected))
                .on_press(lib(LibMsg::QuickPick(i))),
            );
        }
        col = col.push(
            row![
                muted(c, c.tr("lib-quick-help")),
                Space::new().width(Length::Fill),
                small(c, c.tr("lib-close"), LibMsg::Close, Btn::Ghost),
            ]
            .align_y(Alignment::Center),
        );
        Some(overlay(c, col.into(), 560.0))
    }
}

/// A box centred over a dimmed background.
fn overlay<'a>(c: Ctx<'a>, content: Element<'a, Message>, width: f32) -> Element<'a, Message> {
    let t = c.t;
    opaque(
        center(
            container(content)
                .padding(theme::S4)
                .width(width)
                .style(theme::card(t)),
        )
        .style(move |_| container::Style {
            background: Some(iced::Background::Color(theme::with_alpha(
                iced::Color::BLACK,
                0.5,
            ))),
            ..container::Style::default()
        }),
    )
}

/// Keeps the stack import local to the views.
pub fn layered<'a>(
    base: Element<'a, Message>,
    over: Option<Element<'a, Message>>,
) -> Element<'a, Message> {
    match over {
        Some(o) => stack![base, o].into(),
        None => base,
    }
}

fn size_text(width: f64, height: f64) -> String {
    format!("{width:.0} × {height:.0} mm") // i18n-ok: numbers and unit
}
