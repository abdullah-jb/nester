//! Settings window (PLAN §4.5), export dialog (§10.2, T4.7) and the shortcut sheet (§11.4).

use crate::app::{App, Field, Message, Modal, ShortcutMsg, Tab};
use crate::comfort_ui::Msg;
use crate::icons;
use crate::settings_more::Change;
use crate::shortcuts::{self, Action};
use crate::theme::{self, Btn};
use crate::view::{Choice, objective_label, quality_label, rotation_label, styled_pick};
use crate::widgets::{
    Ctx, body, icon, ltr, mini_button, muted, num_input, section, segmented, setting_row, strong,
    text_button,
};
use iced::widget::{
    Space, button, checkbox, column, container, row, scrollable, text, text_input, toggler,
};
use iced::{Alignment, Element, Length};
use nest_core::library::{Quality, SheetSize, fmt_num};
use nest_core::settings::{
    AppSettings, AutoMode, ColorBy, ContoursChoice, DxfVersionChoice, GpuChoice, Language,
    ObjectiveChoice, QUICK_KEYS, RenderQuality, Rotation, ThemeChoice, UiMode,
};

fn switch<'a>(c: Ctx<'a>, on: bool, f: crate::app::BoolRef) -> Element<'a, Message> {
    let _ = c;
    toggler(on)
        .on_toggle(move |v| Message::SetBool(f, v))
        .size(18)
        .into()
}

fn auto<'a>(c: Ctx<'a>, v: AutoMode, f: crate::app::AutoRef) -> Element<'a, Message> {
    segmented(
        c,
        &AutoMode::ALL.map(|m| (m, c.tr(&format!("auto-{}", m.key())))),
        v,
        move |m| Message::SetAuto(f, m),
    )
}

fn buf(app: &App, f: Field, cur: String) -> String {
    app.bufs.get(&f).cloned().unwrap_or(cur)
}

/// The settings window.
pub fn settings<'a>(app: &'a App, c: Ctx<'a>, tab: Tab) -> Element<'a, Message> {
    let t = c.t;
    let mut tabs = column![].spacing(2);
    for tb in Tab::ALL {
        let ic = match tb {
            Tab::General => icons::SETTINGS,
            Tab::Nesting => icons::LAYERS,
            Tab::Import => icons::FILE_UP,
            Tab::Export => icons::DOWNLOAD,
            Tab::Machine => icons::BOX,
            Tab::Presets => icons::ZAP,
            Tab::View => icons::EYE,
            Tab::Features => icons::SLIDERS_HORIZONTAL,
            Tab::Materials => icons::BOX,
            Tab::Sheets => icons::RECTANGLE_HORIZONTAL,
            Tab::QuickBar => icons::ZAP,
            Tab::Shortcuts => icons::KEYBOARD,
        };
        tabs = tabs.push(
            button(
                row![
                    icon(ic, 14.0, if tb == tab { t.accent } else { t.muted }),
                    text(c.tr(tb.key())).size(theme::FONT_M)
                ]
                .spacing(theme::S2)
                .align_y(Alignment::Center),
            )
            .width(Length::Fill)
            .padding([7, 10])
            .style(theme::row_button(t, tb == tab))
            .on_press(Message::Open(crate::app::Modal::Settings(tb))),
        );
    }
    let tabs = column![
        app.search_box(c),
        tabs,
        Space::new().height(Length::Fill),
        text_button(
            c,
            c.tr("settings-reset-all"),
            Some(Message::ResetAll),
            Btn::Danger
        )
        .width(Length::Fill),
    ]
    .spacing(theme::S2)
    .width(200)
    .height(Length::Fill);

    let s = &app.settings;
    let page: Element<'a, Message> = match tab {
        Tab::General => {
            let col = column![
                app.row(
                    c,
                    "set-language",
                    String::new(),
                    segmented(
                        c,
                        &[
                            (Language::En, "English".into()),
                            (Language::Ar, "العربية".into())
                        ],
                        s.general.language,
                        Message::SetLang
                    )
                ),
                app.row(
                    c,
                    "set-theme",
                    String::new(),
                    segmented(
                        c,
                        &[
                            (ThemeChoice::Dark, c.tr("theme-dark")),
                            (ThemeChoice::Light, c.tr("theme-light")),
                            (ThemeChoice::System, c.tr("theme-system"))
                        ],
                        s.general.theme,
                        Message::SetTheme
                    )
                ),
                app.row(
                    c,
                    "set-ui-mode",
                    c.tr("set-ui-mode-help"),
                    segmented(
                        c,
                        &[
                            (UiMode::Simple, c.tr("mode-simple")),
                            (UiMode::Advanced, c.tr("mode-advanced"))
                        ],
                        s.general.ui_mode,
                        Message::SetUiMode
                    )
                ),
                app.row(
                    c,
                    "set-ui-scale",
                    c.tr("set-ui-scale-help"),
                    num_input(
                        c,
                        &buf(app, Field::UiScale, fmt_num(s.general.ui_scale)),
                        70.0,
                        |v| Message::Edit(Field::UiScale, v)
                    )
                ),
                app.row(
                    c,
                    "set-tooltips",
                    String::new(),
                    switch(c, s.general.tooltips, |a| &mut a.general.tooltips)
                ),
            ]
            .spacing(2);
            col.into()
        }
        Tab::Nesting => {
            let rots: Vec<Choice<Rotation>> = Rotation::ALL
                .iter()
                .map(|r| Choice(*r, rotation_label(c, *r)))
                .collect();
            let qs: Vec<Choice<Quality>> = Quality::ALL
                .iter()
                .map(|q| Choice(*q, quality_label(c, *q)))
                .collect();
            let os: Vec<Choice<ObjectiveChoice>> = ObjectiveChoice::ALL
                .iter()
                .map(|o| Choice(*o, objective_label(c, *o)))
                .collect();
            let mut col = column![
                muted(c, c.tr("set-nest-defaults-help")),
                app.row(
                    c,
                    "qb-rotation",
                    c.tr("set-rotation-help"),
                    styled_pick(
                        c,
                        rots,
                        Some(Choice(s.nest.rotation, rotation_label(c, s.nest.rotation))),
                        |r: Choice<Rotation>| Message::SetDefaultRotation(r.0)
                    )
                    .width(180)
                ),
                app.row(
                    c,
                    "qb-quality",
                    c.tr("set-quality-help"),
                    styled_pick(
                        c,
                        qs,
                        Some(Choice(s.nest.quality, quality_label(c, s.nest.quality))),
                        |q: Choice<Quality>| Message::SetDefaultQuality(q.0)
                    )
                    .width(180)
                ),
                app.row(
                    c,
                    "qb-smart",
                    c.tr("set-smart-help"),
                    switch(c, s.nest.smart_angles, |a| &mut a.nest.smart_angles)
                ),
                app.row(
                    c,
                    "qb-compact",
                    c.tr("set-compact-help"),
                    switch(c, s.nest.compact_last_sheet, |a| &mut a
                        .nest
                        .compact_last_sheet)
                ),
                app.row(
                    c,
                    "qb-pairs",
                    c.tr("set-pairs-help"),
                    switch(c, s.nest.pair_clustering, |a| &mut a.nest.pair_clustering)
                ),
            ]
            .spacing(2);
            if c.advanced {
                col = col
                    .push(
                        app.row(
                            c,
                            "qb-objective",
                            c.tr("set-objective-help"),
                            styled_pick(
                                c,
                                os,
                                Some(Choice(
                                    s.nest.objective,
                                    objective_label(c, s.nest.objective),
                                )),
                                |o: Choice<ObjectiveChoice>| Message::SetDefaultObjective(o.0),
                            )
                            .width(180),
                        ),
                    )
                    .push(app.row(
                        c,
                        "set-threads",
                        c.tr("set-threads-help"),
                        num_input(
                            c,
                            &buf(app, Field::Threads, s.nest.threads.to_string()),
                            70.0,
                            |v| Message::Edit(Field::Threads, v),
                        ),
                    ));
                col = col.push(section(c, c.tr("set-this-job")));
                col = col
                    .push(app.row(
                        c,
                        "set-time-limit",
                        c.tr("set-time-limit-help"),
                        num_input(
                            c,
                            &buf(app, Field::TimeLimit, app.doc.job.time_limit_s.to_string()),
                            70.0,
                            |v| Message::Edit(Field::TimeLimit, v),
                        ),
                    ))
                    .push(
                        app.row(
                            c,
                            "set-seed",
                            c.tr("set-seed-help"),
                            text_input(
                                &c.tr("auto"),
                                &buf(
                                    app,
                                    Field::Seed,
                                    app.doc.job.seed.map(|s| s.to_string()).unwrap_or_default(),
                                ),
                            )
                            .on_input(|v| Message::Edit(Field::Seed, v))
                            .size(theme::FONT_M)
                            .padding([5, 8])
                            .width(160)
                            .style(theme::input(t)),
                        ),
                    )
                    .push(app.row(
                        c,
                        "set-pair-min",
                        c.tr("set-pair-min-help"),
                        num_input(
                            c,
                            &buf(app, Field::PairMin, app.doc.job.pair_min_qty.to_string()),
                            70.0,
                            |v| Message::Edit(Field::PairMin, v),
                        ),
                    ));
            }
            if s.features.mirror {
                col = col.push(app.row(
                    c,
                    "qb-mirror",
                    c.tr("set-mirror-help"),
                    switch(c, s.nest.mirror, |a| &mut a.nest.mirror),
                ));
            }
            col.into()
        }
        Tab::Import => {
            let mut col = column![
                app.row(
                    c,
                    "set-arranged",
                    c.tr("set-arranged-help"),
                    auto(c, s.import.arranged_file, |a| &mut a.import.arranged_file)
                ),
                app.row(
                    c,
                    "set-border",
                    c.tr("set-border-help"),
                    auto(c, s.import.sheet_border, |a| &mut a.import.sheet_border)
                ),
                app.row(
                    c,
                    "set-open-paths",
                    c.tr("set-open-paths-help"),
                    auto(c, s.import.open_paths, |a| &mut a.import.open_paths)
                ),
                app.row(
                    c,
                    "set-qty-name",
                    c.tr("set-qty-name-help"),
                    auto(c, s.import.qty_from_filename, |a| &mut a
                        .import
                        .qty_from_filename)
                ),
                app.row(
                    c,
                    "set-dedupe",
                    c.tr("set-dedupe-help"),
                    auto(c, s.import.dedupe_in_file, |a| &mut a.import.dedupe_in_file)
                ),
                app.row(
                    c,
                    "set-auto-fix",
                    c.tr("set-auto-fix-help"),
                    auto(c, s.import.auto_fix, |a| &mut a.import.auto_fix)
                ),
                app.row(
                    c,
                    "import-only-when-needed",
                    String::new(),
                    switch(c, s.import.dialog_only_when_needed, |a| &mut a
                        .import
                        .dialog_only_when_needed)
                ),
            ]
            .spacing(2);
            if c.advanced {
                col = col
                    .push(app.row(
                        c,
                        "set-join-tol",
                        c.tr("set-join-tol-help"),
                        num_input(
                            c,
                            &buf(app, Field::JoinTol, c.num(s.import.join_tolerance_mm)),
                            70.0,
                            |v| Message::Edit(Field::JoinTol, v),
                        ),
                    ))
                    .push(app.row(
                        c,
                        "set-gap-close",
                        c.tr("set-gap-close-help"),
                        num_input(
                            c,
                            &buf(app, Field::GapClose, c.num(s.import.gap_close_max_mm)),
                            70.0,
                            |v| Message::Edit(Field::GapClose, v),
                        ),
                    ));
            }
            col.into()
        }
        Tab::Export => {
            let mut col = column![
                app.row(
                    c,
                    "exp-open-after",
                    String::new(),
                    switch(c, s.export.open_folder_after, |a| &mut a
                        .export
                        .open_folder_after)
                ),
                app.row(
                    c,
                    "exp-block",
                    c.tr("exp-block-help"),
                    switch(c, s.export.block_on_error, |a| &mut a.export.block_on_error)
                ),
            ]
            .spacing(2);
            if s.features.png_export {
                col = col.push(app.row(
                    c,
                    "exp-png",
                    String::new(),
                    switch(c, s.export.png, |a| &mut a.export.png),
                ));
            }
            if s.features.manifest {
                col = col.push(app.row(
                    c,
                    "exp-manifest",
                    String::new(),
                    switch(c, s.export.manifest, |a| &mut a.export.manifest),
                ));
            }
            if s.features.marking {
                col = col.push(app.row(
                    c,
                    "exp-text",
                    String::new(),
                    switch(c, s.export.text, |a| &mut a.export.text),
                ));
            }
            if !s.export.block_on_error {
                col = col.push(warning_badge(c, c.tr("exp-block-off-warning")));
            }
            col.into()
        }
        Tab::Machine => crate::machine::page(&app.comfort.machine, c, s, &app.comfort.defaults)
            .map(|m| Message::Comfort(crate::comfort_ui::Msg::Machine(m))),
        Tab::Presets => app.presets_page(c),
        Tab::View => column![
            app.row(
                c,
                "view-ids",
                String::new(),
                switch(c, s.view.show_ids, |a| &mut a.view.show_ids)
            ),
            app.row(
                c,
                "view-origin",
                String::new(),
                switch(c, s.view.show_machine_origin, |a| &mut a
                    .view
                    .show_machine_origin)
            ),
            app.row(
                c,
                "view-margins",
                String::new(),
                switch(c, s.view.show_margins, |a| &mut a.view.show_margins)
            ),
            app.row(
                c,
                "view-halo",
                c.tr("view-halo-help"),
                switch(c, s.view.show_spacing_halo, |a| &mut a
                    .view
                    .show_spacing_halo)
            ),
            app.row(
                c,
                "view-dead-zones",
                c.tr("view-dead-zones-help"),
                switch(c, s.view.show_dead_zones, |a| &mut a.view.show_dead_zones)
            ),
            app.row(
                c,
                "view-color",
                String::new(),
                segmented(
                    c,
                    &[
                        (ColorBy::Item, c.tr("view-color-item")),
                        (ColorBy::Status, c.tr("view-color-status")),
                        (ColorBy::Mono, c.tr("view-color-mono"))
                    ],
                    s.view.color_by,
                    Message::SetColorBy
                )
            ),
            app.row(
                c,
                "view-quality",
                c.tr("view-quality-help"),
                segmented(
                    c,
                    &[RenderQuality::Auto, RenderQuality::High, RenderQuality::Low]
                        .map(|q| (q, c.tr(quality_key(q)))),
                    s.view.render_quality,
                    |q| Message::Comfort(Msg::Change(Change::Quality(q)))
                )
            ),
            app.row(
                c,
                "view-gpu",
                c.tr("view-gpu-help"),
                segmented(
                    c,
                    &[
                        (GpuChoice::Auto, c.tr("auto-auto")),
                        (GpuChoice::Off, c.tr("auto-off"))
                    ],
                    s.view.gpu,
                    |g| Message::Comfort(Msg::Change(Change::Gpu(g)))
                )
            ),
        ]
        .spacing(2)
        .into(),
        Tab::Features => {
            let row_f = |key: &str, on: bool, f: crate::app::BoolRef| {
                app.row(
                    c,
                    &format!("feat-{key}"),
                    c.tr(&format!("feat-{key}-help")),
                    switch(c, on, f),
                )
            };
            column![
                muted(c, c.tr("feat-help")),
                row_f("mirror", s.features.mirror, |a| &mut a.features.mirror),
                row_f("grain", s.features.grain, |a| &mut a.features.grain),
                row_f("marking", s.features.marking, |a| &mut a.features.marking),
                row_f("png", s.features.png_export, |a| &mut a.features.png_export),
                row_f("manifest", s.features.manifest, |a| &mut a
                    .features
                    .manifest),
                row_f("filler", s.features.filler, |a| &mut a.features.filler),
                row_f("live-stats", s.features.live_stats, |a| &mut a
                    .features
                    .live_stats),
                row_f("revisions", s.features.revisions, |a| &mut a
                    .features
                    .revisions),
            ]
            .spacing(2)
            .into()
        }
        Tab::Materials => materials_page(app, c, s),
        Tab::Sheets => {
            let mut col = column![muted(c, c.tr("sheets-help"))].spacing(theme::S2);
            col = col.push(
                row![
                    muted(c, c.tr("sheets-length")).width(110),
                    muted(c, c.tr("sheets-width")).width(110),
                    muted(c, c.tr("sheets-default"))
                ]
                .spacing(theme::S2),
            );
            for (i, sz) in s.sheet_sizes.iter().enumerate() {
                let is_def = *sz == s.default_sheet;
                let szc: SheetSize = *sz;
                col = col.push(
                    row![
                        num_input(
                            c,
                            &buf(app, Field::SizeLen(i), c.num(sz.length_mm)),
                            100.0,
                            move |v| Message::Edit(Field::SizeLen(i), v)
                        ),
                        num_input(
                            c,
                            &buf(app, Field::SizeWid(i), c.num(sz.width_mm)),
                            100.0,
                            move |v| Message::Edit(Field::SizeWid(i), v)
                        ),
                        button(
                            text(if is_def {
                                c.tr("sheets-is-default")
                            } else {
                                c.tr("sheets-make-default")
                            })
                            .size(theme::FONT_S)
                        )
                        .padding([4, 10])
                        .style(theme::button(
                            t,
                            if is_def {
                                Btn::Selected
                            } else {
                                Btn::Secondary
                            }
                        ))
                        .on_press(Message::SetDefaultSheet(szc)),
                        Space::new().width(Length::Fill),
                        mini_button(
                            c,
                            icons::TRASH_2,
                            Message::RemoveSheetSize(i),
                            t.danger,
                            c.tr("tip-remove")
                        ),
                    ]
                    .spacing(theme::S2)
                    .align_y(Alignment::Center),
                );
            }
            col.push(text_button(
                c,
                c.tr("sheets-add"),
                Some(Message::AddSheetSize),
                Btn::Secondary,
            ))
            .into()
        }
        Tab::QuickBar => {
            let mut col = column![muted(c, c.tr("quick-help"))].spacing(2);
            for k in QUICK_KEYS {
                let on = s.quick_bar.iter().any(|x| x == k);
                let key = k.to_string();
                col = col.push(setting_row(
                    c,
                    c.tr(&format!("qb-{}", k.replace('_', "-"))),
                    String::new(),
                    toggler(on)
                        .on_toggle(move |v| Message::PinQuick(key.clone(), v))
                        .size(18),
                ));
            }
            col.into()
        }
        Tab::Shortcuts => shortcuts_page(app, c),
    };
    let searching = !app.comfort.query.trim().is_empty();
    let title = if searching {
        c.tr("search-title")
    } else {
        c.tr(tab.key())
    };
    let header = row![
        strong(title, theme::FONT_XL),
        Space::new().width(Length::Fill),
        // saved presets are the user's work: there is nothing to reset on that page
        text_button(
            c,
            c.tr("settings-reset-page"),
            (!searching && tab != Tab::Presets).then_some(Message::ResetPage(tab)),
            Btn::Ghost
        ),
        mini_button(c, icons::X, Message::CloseModal, t.muted, c.tr("close")),
    ]
    .spacing(theme::S2)
    .align_y(Alignment::Center);
    let page: Element<'a, Message> = column![page, app.more_rows(c, tab)].spacing(2).into();
    let page = app.search_results(c).unwrap_or(page);
    row![
        container(tabs)
            .padding(theme::S3)
            .height(Length::Fill)
            .style(theme::card(t)),
        column![
            header,
            scrollable(container(page).padding([0.0, theme::S3])).height(Length::Fill)
        ]
        .spacing(theme::S3)
        .width(Length::Fill),
    ]
    .spacing(theme::S4)
    .padding(theme::S4)
    .into()
}

fn materials_page<'a>(app: &'a App, c: Ctx<'a>, s: &'a AppSettings) -> Element<'a, Message> {
    let t = c.t;
    let mut col = column![muted(c, c.tr("mat-help"))].spacing(theme::S2);
    col = col.push(
        row![
            muted(c, c.tr("mat-name")).width(140),
            muted(c, c.tr("mat-thk")).width(70),
            muted(c, c.tr("mat-density")).width(80),
            muted(c, c.tr("mat-spacing")).width(80),
            muted(c, c.tr("mat-edge")).width(70),
        ]
        .spacing(theme::S2),
    );
    for (i, m) in s.materials.iter().enumerate() {
        let is_def = m.label() == s.default_material;
        let label = m.label();
        col = col.push(
            row![
                text_input("", &buf(app, Field::MatName(i), m.name.clone()))
                    .on_input(move |v| Message::Edit(Field::MatName(i), v))
                    .size(theme::FONT_M)
                    .padding([5, 8])
                    .width(140)
                    .style(theme::input(t)),
                num_input(
                    c,
                    &buf(app, Field::MatThk(i), fmt_num(m.thickness_mm)),
                    70.0,
                    move |v| Message::Edit(Field::MatThk(i), v)
                ),
                num_input(
                    c,
                    &buf(app, Field::MatDensity(i), fmt_num(m.density_kg_m3)),
                    80.0,
                    move |v| Message::Edit(Field::MatDensity(i), v)
                ),
                text_input(
                    &format!("{} ({})", c.num(m.thickness_mm.max(2.0)), c.tr("auto")),
                    &buf(
                        app,
                        Field::MatSpacing(i),
                        m.spacing_mm.map(|v| c.num(v)).unwrap_or_default()
                    )
                )
                .on_input(move |v| Message::Edit(Field::MatSpacing(i), v))
                .size(theme::FONT_M)
                .padding([5, 8])
                .width(80)
                .style(theme::input(t)),
                num_input(
                    c,
                    &buf(app, Field::MatEdge(i), c.num(m.edge_mm)),
                    70.0,
                    move |v| Message::Edit(Field::MatEdge(i), v)
                ),
                button(
                    text(if is_def {
                        c.tr("sheets-is-default")
                    } else {
                        c.tr("sheets-make-default")
                    })
                    .size(theme::FONT_S)
                )
                .padding([4, 8])
                .style(theme::button(
                    t,
                    if is_def { Btn::Selected } else { Btn::Ghost }
                ))
                .on_press(Message::SetDefaultMaterial(label)),
                mini_button(
                    c,
                    icons::TRASH_2,
                    Message::RemoveMaterial(i),
                    t.danger,
                    c.tr("tip-remove")
                ),
            ]
            .spacing(theme::S2)
            .align_y(Alignment::Center),
        );
    }
    if app.duplicate_materials() {
        col = col.push(warning_badge(c, c.tr("mat-duplicate")));
    }
    col.push(text_button(
        c,
        c.tr("mat-add"),
        Some(Message::AddMaterial),
        Btn::Secondary,
    ))
    .into()
}

fn warning_badge<'a>(c: Ctx<'a>, s: String) -> Element<'a, Message> {
    container(
        row![icon(icons::TRIANGLE_ALERT, 14.0, c.t.warning), body(s)]
            .spacing(theme::S2)
            .align_y(Alignment::Center),
    )
    .padding([8, 10])
    .width(Length::Fill)
    .style(theme::tinted(c.t, c.t.warning))
    .into()
}

/// The export dialog.
pub fn export<'a>(app: &'a App, c: Ctx<'a>) -> Element<'a, Message> {
    let t = c.t;
    let s = &app.settings;
    let folder = app.export_folder().display().to_string();
    let pattern = app
        .bufs
        .get(&Field::ExportPattern)
        .cloned()
        .unwrap_or_else(|| s.export.file_pattern.clone());
    let Some(r) = &app.result else {
        return muted(c, c.tr("rp-no-result")).into();
    };
    let n_files: usize = r.solution.groups.iter().map(|g| g.sheets.len()).sum();
    let example = {
        let g = r.ctx.plan.groups.first();
        nest_dxf::write::expand_pattern(
            &pattern,
            &[
                ("job", app.doc.job.name.clone()),
                ("customer", app.doc.job.customer.clone()),
                (
                    "material",
                    g.map(|g| g.material.name.clone()).unwrap_or_default(),
                ),
                (
                    "thk",
                    g.map(|g| fmt_num(g.material.thickness_mm))
                        .unwrap_or_default(),
                ),
                ("n", "1".into()),
                ("count", n_files.to_string()),
                (
                    "repeat",
                    r.solution
                        .groups
                        .first()
                        .and_then(|g| g.sheets.first())
                        .map_or(1, |s| s.repeat)
                        .to_string(),
                ),
                ("date", nest_core::project::today()),
            ],
        )
    };
    let mut col = column![
        row![
            icon(icons::DOWNLOAD, 20.0, t.accent),
            strong(c.tr("exp-title"), theme::FONT_XL),
            Space::new().width(Length::Fill),
            mini_button(c, icons::X, Message::CloseModal, t.muted, c.tr("close"))
        ]
        .spacing(theme::S3)
        .align_y(Alignment::Center),
        muted(c, c.i.ta("exp-summary", &[("n", n_files.into())])),
        section(c, c.tr("exp-folder")),
        row![
            text_input("", &folder)
                .on_input(|v| Message::Edit(Field::ExportFolder, v))
                .size(theme::FONT_M)
                .padding([6, 8])
                .style(theme::input(t)),
            text_button(
                c,
                c.tr("browse"),
                Some(Message::BrowseExportFolder),
                Btn::Secondary
            ),
        ]
        .spacing(theme::S2),
        section(c, c.tr("exp-pattern")),
        text_input("", &pattern)
            .on_input(|v| Message::Edit(Field::ExportPattern, v))
            .size(theme::FONT_M)
            .padding([6, 8])
            .style(theme::input(t)),
        muted(
            c,
            c.i.ta("exp-example", &[("name", format!("{example}.dxf").into())])
        ),
        muted(c, c.tr("exp-vars")),
        section(c, c.tr("exp-format")),
        row![
            segmented(
                c,
                &[
                    (DxfVersionChoice::R2000, "R2000".into()),
                    (DxfVersionChoice::R12, "R12".into())
                ],
                s.export.dxf_version,
                Message::SetDxfVersion
            ),
            segmented(
                c,
                &[
                    (ContoursChoice::ClosedPolylines, c.tr("exp-polylines")),
                    (ContoursChoice::LinesArcs, c.tr("exp-lines-arcs"))
                ],
                s.export.contours,
                Message::SetContours
            ),
        ]
        .spacing(theme::S3),
    ]
    .spacing(theme::S2);
    let mut extras = row![].spacing(theme::S4);
    if s.features.png_export {
        extras = extras.push(
            checkbox(s.export.png)
                .label(c.tr("exp-png"))
                .on_toggle(|v| Message::SetBool(|a| &mut a.export.png, v))
                .size(16)
                .text_size(theme::FONT_M),
        );
    }
    if s.features.manifest {
        extras = extras.push(
            checkbox(s.export.manifest)
                .label(c.tr("exp-manifest"))
                .on_toggle(|v| Message::SetBool(|a| &mut a.export.manifest, v))
                .size(16)
                .text_size(theme::FONT_M),
        );
    }
    extras = extras.push(
        checkbox(s.export.open_folder_after)
            .label(c.tr("exp-open-after"))
            .on_toggle(|v| Message::SetBool(|a| &mut a.export.open_folder_after, v))
            .size(16)
            .text_size(theme::FONT_M),
    );
    col = col.push(Space::new().height(theme::S2)).push(extras);
    // validation gate (PLAN §10.1, R9)
    let blocked = match r.valid() {
        None => {
            col = col.push(muted(c, c.tr("rp-val-running")));
            true
        }
        Some(true) => {
            col = col.push(
                container(
                    row![
                        icon(icons::SHIELD_CHECK, 16.0, t.success),
                        body(c.tr("rp-val-ok"))
                    ]
                    .spacing(theme::S2)
                    .align_y(Alignment::Center),
                )
                .padding([8, 10])
                .width(Length::Fill)
                .style(theme::tinted(t, t.success)),
            );
            false
        }
        Some(false) => {
            col = col.push(warning_badge(
                c,
                c.i.ta("exp-invalid", &[("n", r.errors().into())]),
            ));
            if s.export.block_on_error {
                col = col.push(
                    checkbox(app.export_override)
                        .label(c.tr("exp-override"))
                        .on_toggle(Message::ExportOverride)
                        .size(16)
                        .text_size(theme::FONT_M),
                );
                !app.export_override
            } else {
                false
            }
        }
    };
    if app.stale {
        col = col.push(warning_badge(c, c.tr("exp-stale")));
    }
    if let Some(q) = app.overwrite_question(c) {
        col = col.push(q);
    }
    col = col.push(Space::new().height(Length::Fill));
    col = col.push(
        row![
            Space::new().width(Length::Fill),
            text_button(c, c.tr("cancel"), Some(Message::CloseModal), Btn::Secondary),
            text_button(
                c,
                if app.exporting {
                    c.tr("status-exporting")
                } else {
                    c.i.ta("exp-go", &[("n", n_files.into())])
                },
                (!blocked && !app.exporting).then_some(Message::DoExport),
                Btn::Primary
            ),
        ]
        .spacing(theme::S2),
    );
    container(col).padding(theme::S6).into()
}

/// The keys of an action as shown in lists (`Ctrl+Y / Ctrl+Shift+Z`), or a dash.
fn keys_of(c: Ctx, a: Action) -> String {
    let all: Vec<String> = shortcuts::combos(c.keys, a)
        .iter()
        .map(|k| ltr(&k.text()))
        .collect();
    if all.is_empty() {
        "—".into()
    } else {
        all.join(" / ")
    }
}

/// Settings → Shortcuts: every action with its key; click a key to change it.
fn shortcuts_page<'a>(app: &'a App, c: Ctx<'a>) -> Element<'a, Message> {
    let mut col = column![muted(c, c.tr("sc-help-settings"))].spacing(2);
    for d in shortcuts::ACTIONS {
        let waiting = app.shortcut_capture == Some(d.action);
        let shown = if waiting {
            c.tr("sc-press")
        } else {
            keys_of(c, d.action)
        };
        let keys = text_button(
            c,
            shown,
            Some(Message::Shortcut(ShortcutMsg::Capture(d.action))),
            if waiting {
                Btn::Primary
            } else {
                Btn::Secondary
            },
        )
        .width(190);
        let changed = app.settings.shortcuts.contains_key(d.id);
        let reset: Element<'a, Message> = if changed {
            mini_button(
                c,
                icons::REFRESH_CW,
                Message::Shortcut(ShortcutMsg::Reset(d.action)),
                c.t.muted,
                c.tr("tip-reset-default"),
            )
        } else {
            Space::new().width(23).into()
        };
        col = col.push(setting_row(
            c,
            c.tr(d.label),
            String::new(),
            row![keys, reset]
                .spacing(theme::S2)
                .align_y(Alignment::Center),
        ));
    }
    col = col.push(text_button(
        c,
        c.tr("sc-reset-all"),
        (!app.settings.shortcuts.is_empty()).then_some(Message::Shortcut(ShortcutMsg::ResetAll)),
        Btn::Secondary,
    ));
    col.into()
}

/// The keyboard shortcut sheet: the user's current keys plus the fixed ones.
pub fn shortcuts<'a>(c: Ctx<'a>) -> Element<'a, Message> {
    let t = c.t;
    let mut col = column![
        row![
            icon(icons::KEYBOARD, 20.0, t.accent),
            strong(c.tr("sc-title"), theme::FONT_XL),
            Space::new().width(Length::Fill),
            text_button(
                c,
                c.tr("sc-change"),
                Some(Message::Open(Modal::Settings(Tab::Shortcuts))),
                Btn::Secondary
            ),
            mini_button(c, icons::X, Message::CloseModal, t.muted, c.tr("close"))
        ]
        .spacing(theme::S3)
        .align_y(Alignment::Center)
    ]
    .spacing(theme::S2);
    let mut rows: Vec<(String, &str)> = shortcuts::ACTIONS
        .iter()
        .map(|d| (keys_of(c, d.action), d.label))
        .collect();
    rows.extend([
        (ltr("Esc"), "sc-stop"),
        (ltr("← ↑ → ↓"), "sc-nudge"),
        (ltr("Alt+← ↑ → ↓"), "sc-push"),
        (ltr("Alt"), "sc-alt"),
        (c.tr("sc-mouse-keys"), "sc-mouse"),
    ]);
    let mut list = column![].spacing(theme::S2);
    for (key, label) in rows {
        list = list.push(
            row![
                container(text(key).size(theme::FONT_S).font(theme::INTER_SEMIBOLD))
                    .padding([3, 8])
                    .width(170)
                    .style(theme::card(t)),
                body(c.tr(label)).width(Length::Fill),
            ]
            .spacing(theme::S3)
            .align_y(Alignment::Center),
        );
    }
    col = col.push(scrollable(list.padding(iced::Padding {
        right: theme::S4,
        ..iced::Padding::ZERO
    })));
    container(col).padding(theme::S6).into()
}

/// File name of the generated third-party notices, shipped next to the executable (ADR-090).
const NOTICES_FILE: &str = "THIRD-PARTY-NOTICES.txt";

/// The notices file next to the executable; `None` in development builds, which do not have it.
fn notices_path() -> Option<std::path::PathBuf> {
    let p = std::env::current_exe().ok()?.with_file_name(NOTICES_FILE);
    p.is_file().then_some(p)
}

/// About: version, commit and third-party licences (PLAN §15.3, T7.2).
pub fn about<'a>(c: Ctx<'a>) -> Element<'a, Message> {
    let t = c.t;
    let notices = notices_path();
    let mut col = column![
        row![
            icon(icons::INFO, 20.0, t.accent),
            strong(c.tr("about-title"), theme::FONT_XL),
            Space::new().width(Length::Fill),
            mini_button(c, icons::X, Message::CloseModal, t.muted, c.tr("close"))
        ]
        .spacing(theme::S3)
        .align_y(Alignment::Center),
        strong(c.tr("app-name"), theme::FONT_XL),
        body(format!(
            "{} {} ({})",
            c.tr("about-version"),
            env!("CARGO_PKG_VERSION"),
            env!("NEST_GIT_COMMIT")
        )),
        muted(c, c.tr("about-copyright")),
        section(c, c.tr("about-third-party")),
    ]
    .spacing(theme::S3)
    .width(Length::Fill);
    // a fixed width: inside a scrollable, a filling right-to-left paragraph is laid out wider than
    // the card and loses its right end. One widget per line (the address is left to right).
    for line in c.tr("about-third-party-text").lines() {
        col = col.push(body(line.to_owned()).width(Length::Fixed(460.0)));
    }
    col = match notices {
        Some(p) => col.push(
            button(body(c.tr("about-open-licenses")))
                .padding([6, 12])
                .style(theme::button(t, Btn::Secondary))
                .on_press(Message::OpenFolder(p)),
        ),
        None => col.push(muted(c, c.tr("about-no-licenses"))),
    };
    container(scrollable(col)).padding(theme::S6).into()
}

fn quality_key(q: RenderQuality) -> &'static str {
    match q {
        RenderQuality::Auto => "auto-auto",
        RenderQuality::High => "view-quality-high",
        RenderQuality::Low => "view-quality-low",
    }
}
