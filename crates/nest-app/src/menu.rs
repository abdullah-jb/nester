//! The menu bar (PLAN §11.1): every command of the main window in the usual places, with its
//! shortcut. A command that cannot be used now is greyed out; one whose feature is off is not listed.

use crate::app::{App, Message, Modal, Tab};
use crate::batch::BatchMsg;
use crate::editing::EditCmd;
use crate::editing_ui::{EditMsg, RenestScope};
use crate::filler_ui::FillerMsg;
use crate::icons;
use crate::library_ui::{LibMsg, LibTab};
use crate::paste_dialog::PasteMsg;
use crate::shortcuts::{self, Action};
use crate::table::TableMsg;
use crate::theme::{self, Btn};
use crate::widgets::{Ctx, icon, ltr};
use iced::widget::{Space, button, column, container, mouse_area, opaque, row, stack, text};
use iced::{Alignment, Element, Length};

/// Height of the bar.
pub const BAR_H: f32 = 30.0;
/// Every title has the same width, so a list opens under its title in both languages.
const TITLE_W: f32 = 84.0;
const LIST_W: f32 = 320.0;
const LEFT: f32 = 8.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Menu {
    File,
    Edit,
    View,
    Nest,
    Library,
    Help,
}

impl Menu {
    pub const ALL: [Menu; 6] = [
        Menu::File,
        Menu::Edit,
        Menu::View,
        Menu::Nest,
        Menu::Library,
        Menu::Help,
    ];

    fn key(self) -> &'static str {
        match self {
            Menu::File => "menu-file",
            Menu::Edit => "menu-edit",
            Menu::View => "menu-view",
            Menu::Nest => "menu-nest",
            Menu::Library => "menu-library",
            Menu::Help => "menu-help",
        }
    }
}

#[derive(Debug, Clone)]
pub enum MenuMsg {
    /// A title was clicked.
    Toggle(Menu),
    /// The pointer moved onto a title: an open menu follows it.
    Over(Menu),
    Close,
}

/// One line of a list.
pub enum Entry {
    Command {
        label: String,
        keys: String,
        /// `None`: greyed out.
        run: Option<Message>,
        /// A switch that is on.
        checked: bool,
    },
    Line,
}

impl App {
    pub(crate) fn update_menu(&mut self, m: MenuMsg) {
        match m {
            MenuMsg::Toggle(menu) => {
                self.menu = (self.menu != Some(menu)).then_some(menu);
                self.table.close_popups();
            }
            MenuMsg::Over(menu) => {
                if self.menu.is_some() {
                    self.menu = Some(menu);
                }
            }
            MenuMsg::Close => self.menu = None,
        }
    }

    /// The commands of one menu, as things are now.
    pub(crate) fn menu_entries(&self, c: Ctx, menu: Menu) -> Vec<Entry> {
        let keys_of = |a: Action| shortcuts::label(&self.settings.shortcuts, a);
        let item = |label: String, keys: String, run: Option<Message>| Entry::Command {
            label,
            keys,
            run,
            checked: false,
        };
        let cmd = |key: &str, a: Action, run: Option<Message>| item(c.tr(key), keys_of(a), run);
        let plain = |key: &str, run: Option<Message>| item(c.tr(key), String::new(), run);
        let check = |label: String, keys: String, on: bool, run: Message| Entry::Command {
            label,
            keys,
            run: Some(run),
            checked: on,
        };
        let open = |m: Modal| Some(Message::Open(m));
        let has_items = !self.doc.job.items.is_empty();
        let running = self.run.is_some();
        let finished = self.result.as_ref().is_some_and(|r| r.finished) && !running;
        match menu {
            Menu::File => vec![
                cmd("sc-import", Action::Import, Some(Message::PickFiles)),
                cmd(
                    "sc-import-folder",
                    Action::ImportFolder,
                    Some(Message::PickFolder),
                ),
                cmd(
                    "sc-paste-qty",
                    Action::Paste,
                    has_items.then_some(Message::Paste(PasteMsg::Start)),
                ),
                plain("tip-clear", has_items.then_some(Message::ClearJob)),
                Entry::Line,
                cmd("sc-save", Action::Save, finished.then_some(Message::Save)),
                cmd(
                    "menu-export",
                    Action::Export,
                    finished.then_some(Message::Open(Modal::Export)),
                ),
                Entry::Line,
                cmd(
                    "menu-settings",
                    Action::Settings,
                    open(Modal::Settings(Tab::General)),
                ),
                Entry::Line,
                plain(
                    "menu-exit",
                    Some(Message::Autosave(crate::autosave::Msg::Closing)),
                ),
            ],
            Menu::Edit => {
                let sheets = self.editable();
                let picked = sheets && !self.edit.state.selected.is_empty();
                let edit = |m: EditMsg| Message::Editing(m);
                let on_picked = |k: EditCmd| picked.then_some(Message::Editing(EditMsg::Cmd(k)));
                let remove = if sheets {
                    on_picked(EditCmd::Remove)
                } else if self.multi.len() > 1 {
                    Some(Message::Batch(BatchMsg::Remove))
                } else {
                    self.selected.map(Message::RemoveItem)
                };
                let mut v = vec![
                    cmd(
                        "sc-undo",
                        Action::Undo,
                        self.can_undo().then_some(Message::Undo),
                    ),
                    cmd(
                        "sc-redo",
                        Action::Redo,
                        self.can_redo().then_some(Message::Redo),
                    ),
                    Entry::Line,
                    cmd(
                        "sc-select-all",
                        Action::SelectAll,
                        if sheets {
                            Some(edit(EditMsg::SelectAll))
                        } else {
                            has_items.then_some(Message::Batch(BatchMsg::SelectAll))
                        },
                    ),
                    cmd("sc-delete", Action::Delete, remove),
                    Entry::Line,
                    cmd(
                        "ed-rotate-ccw",
                        Action::Rotate,
                        on_picked(EditCmd::Rotate(1, false)),
                    ),
                    cmd(
                        "sc-rotate-back",
                        Action::RotateBack,
                        on_picked(EditCmd::Rotate(-1, false)),
                    ),
                ];
                if self.settings.features.mirror {
                    v.push(cmd(
                        "sc-mirror",
                        Action::Mirror,
                        on_picked(EditCmd::Mirror(false)),
                    ));
                }
                v.extend([
                    cmd("sc-lock", Action::Lock, on_picked(EditCmd::ToggleLock)),
                    cmd("sc-swap", Action::Swap, on_picked(EditCmd::Swap)),
                    Entry::Line,
                    cmd(
                        "ed-compact",
                        Action::Compact,
                        sheets.then_some(edit(EditMsg::Cmd(EditCmd::Compact))),
                    ),
                    cmd(
                        "ed-renest",
                        Action::Renest,
                        sheets.then_some(edit(EditMsg::Renest(RenestScope::Unlocked))),
                    ),
                    cmd(
                        "ed-measure",
                        Action::Measure,
                        sheets.then_some(edit(EditMsg::Measure)),
                    ),
                ]);
                v
            }
            Menu::View => {
                let layout = &self.settings.layout;
                let sheets = self.scene.sheets.len() > 1;
                vec![
                    check(
                        c.tr("menu-parts-panel"),
                        String::new(),
                        layout.parts_panel,
                        Message::TogglePanel(true),
                    ),
                    check(
                        c.tr("menu-result-panel"),
                        String::new(),
                        layout.properties_panel,
                        Message::TogglePanel(false),
                    ),
                    check(
                        c.tr("menu-parts-table"),
                        String::new(),
                        layout.parts_table,
                        Message::Table(TableMsg::Toggle),
                    ),
                    check(
                        c.tr("view-dead-zones"),
                        String::new(),
                        self.settings.view.show_dead_zones,
                        Message::SetBool(
                            |s| &mut s.view.show_dead_zones,
                            !self.settings.view.show_dead_zones,
                        ),
                    ),
                    Entry::Line,
                    cmd("sc-fit", Action::Fit, Some(Message::FitAll)),
                    cmd("sc-zoom-in", Action::ZoomIn, Some(Message::ZoomBy(1.25))),
                    cmd("sc-zoom-out", Action::ZoomOut, Some(Message::ZoomBy(0.8))),
                    cmd(
                        "sc-sheet-prev",
                        Action::SheetPrev,
                        sheets.then_some(Message::StepSheet(-1)),
                    ),
                    cmd(
                        "sc-sheet-next",
                        Action::SheetNext,
                        sheets.then_some(Message::StepSheet(1)),
                    ),
                    Entry::Line,
                    check(
                        c.tr("menu-advanced"),
                        keys_of(Action::Mode),
                        self.advanced(),
                        Message::ToggleMode,
                    ),
                    check(
                        c.tr("menu-dark"),
                        String::new(),
                        c.t.dark,
                        Message::ToggleTheme,
                    ),
                    item(
                        // each language is named in itself
                        if self.i18n.rtl() {
                            "English".to_string() // i18n-ok: language name
                        } else {
                            "العربية".to_string() // i18n-ok: language name
                        },
                        String::new(),
                        Some(Message::ToggleLang),
                    ),
                ]
            }
            Menu::Nest => {
                let mut v = vec![
                    cmd(
                        "sc-nest",
                        Action::Nest,
                        (has_items && !running).then_some(Message::Nest),
                    ),
                    item(
                        c.tr("tb-stop"),
                        "Esc".to_string(), // i18n-ok: key name
                        running.then_some(Message::Stop),
                    ),
                    plain(
                        "tb-improve",
                        (finished && !self.stale).then_some(Message::Improve),
                    ),
                ];
                if self.settings.features.filler {
                    v.extend([
                        Entry::Line,
                        plain(
                            "tb-fill",
                            self.can_fill().then_some(Message::Filler(FillerMsg::Fill)),
                        ),
                        plain("fl-job-button", Some(Message::Filler(FillerMsg::OpenJob))),
                    ]);
                }
                v.extend([
                    Entry::Line,
                    plain("menu-nest-settings", open(Modal::Settings(Tab::Nesting))),
                    plain("menu-machine", open(Modal::Settings(Tab::Machine))),
                ]);
                v
            }
            Menu::Library => {
                let library = |m: LibMsg| self.store.is_some().then_some(Message::Library(m));
                vec![
                    plain("empty-library", library(LibMsg::Open(LibTab::Parts))),
                    plain("empty-nests", library(LibMsg::Open(LibTab::Nests))),
                    cmd("sc-quick-add", Action::QuickAdd, library(LibMsg::Quick)),
                    Entry::Line,
                    plain("lib-backup", library(LibMsg::Backup)),
                    plain("lib-restore", library(LibMsg::PickRestore)),
                ]
            }
            Menu::Help => vec![
                cmd("sc-title", Action::Help, open(Modal::Shortcuts)),
                plain(
                    "set-wizard",
                    Some(Message::Comfort(crate::comfort_ui::Msg::OpenWizard)),
                ),
                Entry::Line,
                plain("about-title", open(Modal::About)),
            ],
        }
    }

    /// The row of titles.
    pub(crate) fn menu_bar<'a>(&'a self, c: Ctx<'a>) -> Element<'a, Message> {
        let t = c.t;
        let mut bar = row![].align_y(Alignment::Center);
        for menu in Menu::ALL {
            let kind = if self.menu == Some(menu) {
                Btn::Selected
            } else {
                Btn::Ghost
            };
            // Centred by the container: a filling right-to-left paragraph is
            // drawn off centre.
            let title = button(
                container(text(c.tr(menu.key())).size(theme::FONT_M)).center_x(Length::Fill),
            )
            .width(TITLE_W)
            .padding([3, 6])
            .style(theme::button(t, kind))
            .on_press(Message::Menu(MenuMsg::Toggle(menu)));
            bar = bar.push(mouse_area(title).on_enter(Message::Menu(MenuMsg::Over(menu))));
        }
        container(bar)
            .padding([0.0, LEFT])
            .width(Length::Fill)
            .center_y(BAR_H)
            .style(theme::bar(t))
            .into()
    }

    /// The open list, over everything below the bar.
    pub(crate) fn menu_list<'a>(&'a self, c: Ctx<'a>) -> Option<Element<'a, Message>> {
        let t = c.t;
        let menu = self.menu?;
        let mut col = column![].spacing(1);
        for entry in self.menu_entries(c, menu) {
            col = col.push(match entry {
                Entry::Line => Element::from(
                    container(container(Space::new()).width(Length::Fill).height(1).style(
                        move |_| container::Style {
                            background: Some(iced::Background::Color(t.border)),
                            ..container::Style::default()
                        },
                    ))
                    .padding([3, 4]),
                ),
                Entry::Command {
                    label,
                    keys,
                    run,
                    checked,
                } => {
                    let dim = if run.is_some() { t.muted } else { t.faint };
                    let mark: Element<'a, Message> = if checked {
                        icon(icons::CHECK, 13.0, t.accent).into()
                    } else {
                        Space::new().into()
                    };
                    button(
                        row![
                            container(mark).width(16),
                            text(label).size(theme::FONT_M).width(Length::Fill),
                            text(ltr(&keys)).size(theme::FONT_S).color(dim),
                        ]
                        .spacing(theme::S2)
                        .align_y(Alignment::Center),
                    )
                    .width(Length::Fill)
                    .padding([4, 8])
                    .style(theme::button(t, Btn::Ghost))
                    .on_press_maybe(run.map(|m| Message::MenuPick(Box::new(m))))
                    .into()
                }
            });
        }
        let list = opaque(
            container(col)
                .width(LIST_W)
                .padding(4)
                .style(theme::popup(t)),
        );
        let at = Menu::ALL.iter().position(|m| *m == menu).unwrap_or(0);
        // the bar stays usable: only what is below it closes the menu
        let outside = column![
            Space::new().height(BAR_H),
            opaque(
                mouse_area(
                    container(Space::new())
                        .width(Length::Fill)
                        .height(Length::Fill),
                )
                .on_press(Message::Menu(MenuMsg::Close))
            )
        ];
        let placed = column![
            Space::new().height(BAR_H),
            row![Space::new().width(LEFT + TITLE_W * at as f32), list]
        ];
        Some(stack![outside, placed].into())
    }
}
