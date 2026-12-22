//! The settings rows added after the first interface (PLAN §4.6), the "changed" marker with its reset
//! button on every row (§4.2 provenance, R6), and the overwrite question of the export dialog.

use crate::app::{App, Field, Message, Tab};
use crate::comfort_ui::Msg;
use crate::icons;
use crate::theme::{self, Btn};
use crate::view::{Choice, styled_pick};
use crate::widgets::{
    Ctx, input_value, mini_button, muted, num_input, pill, section, segmented, setting_row,
    text_button,
};
use iced::widget::{column, row, text_input, toggler};
use iced::{Alignment, Element, Length};
use nest_core::commands::Command;
use nest_core::project::Job;
use nest_core::settings::{
    AppSettings, AutoMode, FillChoice, GpuChoice, LayerRuleSetting, OriginChoice, OverwriteChoice,
    RenderQuality,
};
use nest_core::units::Units;

/// A choice made on one of these rows.
#[derive(Debug, Clone, PartialEq)]
pub enum Change {
    Units(Units),
    Decimals(u8),
    Autosave(u32),
    RestoreWork(AutoMode),
    Quality(RenderQuality),
    Gpu(GpuChoice),
    DefaultUnits(Units),
    Overwrite(OverwriteChoice),
    StartCorner(OriginChoice),
    Fill(FillChoice),
    PriorityFirst(bool),
    RuleRole(usize, String),
    AddRule,
    RemoveRule(usize),
}

/// Puts one row back to its default. False when the row has no default to return to.
pub fn reset_row(label: &str, s: &mut AppSettings, d: &AppSettings) -> bool {
    macro_rules! table {
        ($($key:literal => $($field:ident).+),* $(,)?) => {
            match label {
                $($key => s.$($field).+ = d.$($field).+.clone(),)*
                _ => return false,
            }
        };
    }
    table! {
        "set-language" => general.language,
        "set-theme" => general.theme,
        "set-ui-mode" => general.ui_mode,
        "set-ui-scale" => general.ui_scale,
        "set-tooltips" => general.tooltips,
        "set-units" => general.units,
        "set-decimals" => general.decimals,
        "set-layout" => export.combined,
        "set-reopen-last" => general.reopen_last,
        "set-autosave" => general.autosave_interval_s,
        "set-restore-work" => general.restore_work,
        "qb-rotation" => nest.rotation,
        "qb-quality" => nest.quality,
        "qb-smart" => nest.smart_angles,
        "qb-compact" => nest.compact_last_sheet,
        "qb-pairs" => nest.pair_clustering,
        "qb-objective" => nest.objective,
        "qb-mirror" => nest.mirror,
        "set-threads" => nest.threads,
        "set-start-corner" => nest.start_corner,
        "set-fill-direction" => nest.fill_direction,
        "set-priority-first" => nest.priority_first,
        "set-cache" => perf.shape_cache_mb,
        "set-keep-core" => perf.keep_core_free,
        "set-thumbnails" => perf.thumbnails,
        "set-tolerance" => perf.tolerance_um,
        "set-arranged" => import.arranged_file,
        "set-border" => import.sheet_border,
        "set-open-paths" => import.open_paths,
        "set-qty-name" => import.qty_from_filename,
        "set-dedupe" => import.dedupe_in_file,
        "set-auto-fix" => import.auto_fix,
        "import-only-when-needed" => import.dialog_only_when_needed,
        "set-join-tol" => import.join_tolerance_mm,
        "set-gap-close" => import.gap_close_max_mm,
        "set-default-units" => import.default_units,
        "set-curve-tol" => import.curve_tolerance_mm,
        "set-match-tol" => import.match_tolerance_mm,
        "set-hidden-layers" => import.include_hidden_layers,
        "set-text-mark" => import.text_as_mark,
        "set-auto-orient" => import.auto_orient_split,
        "set-qty-pattern" => import.qty_pattern,
        "set-layer-rules" => import.layer_rules,
        "exp-version" => export.dxf_version,
        "exp-contours" => export.contours,
        "exp-open-after" => export.open_folder_after,
        "exp-block" => export.block_on_error,
        "exp-png" => export.png,
        "exp-manifest" => export.manifest,
        "exp-text" => export.text,
        "exp-border" => export.sheet_border,
        "exp-overwrite" => export.overwrite,
        "machine-origin" => export.origin,
        "machine-rotate" => export.rotate_output,
        "machine-blocks" => export.parts_as_blocks,
        "machine-layer-cut" => export.layer_cut,
        "machine-layer-mark" => export.layer_mark,
        "machine-layer-sheet" => export.layer_sheet,
        "view-ids" => view.show_ids,
        "view-origin" => view.show_machine_origin,
        "view-margins" => view.show_margins,
        "view-halo" => view.show_spacing_halo,
        "view-dead-zones" => view.show_dead_zones,
        "view-color" => view.color_by,
        "view-quality" => view.render_quality,
        "view-gpu" => view.gpu,
        "feat-mirror" => features.mirror,
        "feat-grain" => features.grain,
        "feat-marking" => features.marking,
        "feat-png" => features.png_export,
        "feat-manifest" => features.manifest,
        "feat-live-stats" => features.live_stats,
    }
    true
}

pub(crate) fn differs(label: &str, s: &AppSettings, d: &AppSettings) -> bool {
    let mut probe = s.clone();
    reset_row(label, &mut probe, d) && probe != *s
}

fn corner_choices(c: Ctx) -> Vec<Choice<OriginChoice>> {
    [
        (OriginChoice::BottomLeft, "corner-bottom-left"),
        (OriginChoice::BottomRight, "corner-bottom-right"),
        (OriginChoice::TopLeft, "corner-top-left"),
        (OriginChoice::TopRight, "corner-top-right"),
    ]
    .into_iter()
    .map(|(o, k)| Choice(o, c.tr(k)))
    .collect()
}

fn change(m: Change) -> Message {
    Message::Comfort(Msg::Change(m))
}

impl App {
    /// A settings row. When its value is not the default it says so and offers to put it back.
    pub fn row<'a>(
        &'a self,
        c: Ctx<'a>,
        label: &str,
        help: String,
        control: impl Into<Element<'a, Message>>,
    ) -> Element<'a, Message> {
        let mut right = row![].spacing(theme::S2).align_y(Alignment::Center);
        if differs(label, &self.settings, &self.comfort.defaults) {
            right = right
                .push(pill(c.tr("setting-changed"), c.t.surface3, c.t.accent))
                .push(mini_button(
                    c,
                    icons::REFRESH_CW,
                    Message::Comfort(Msg::ResetRow(label.to_string())),
                    c.t.accent,
                    c.tr("tip-reset-default"),
                ));
        }
        setting_row(c, c.tr(label), help, right.push(control.into()))
    }

    /// Changes a run setting for new jobs and, as one undo step, for the open job.
    fn run_setting(&mut self, set: impl Fn(&mut AppSettings, &mut Job)) {
        let mut job = self.doc.job.clone();
        set(&mut self.settings, &mut job);
        if job != self.doc.job {
            self.exec(Command::SetJob {
                job: Box::new(job),
                old: None,
            });
        }
    }

    pub fn apply_change(&mut self, m: Change) {
        match m {
            Change::Units(u) => self.settings.general.units = u,
            Change::Decimals(d) => self.settings.general.decimals = d,
            Change::Autosave(n) => self.settings.general.autosave_interval_s = n,
            Change::RestoreWork(m) => self.settings.general.restore_work = m,
            Change::Quality(q) => self.settings.view.render_quality = q,
            Change::Gpu(g) => self.settings.view.gpu = g,
            Change::DefaultUnits(u) => self.settings.import.default_units = u,
            Change::Overwrite(o) => self.settings.export.overwrite = o,
            Change::StartCorner(v) => self.run_setting(|s, j| {
                s.nest.start_corner = v;
                j.start_corner = v;
            }),
            Change::Fill(v) => self.run_setting(|s, j| {
                s.nest.fill_direction = v;
                j.fill_direction = v;
            }),
            Change::PriorityFirst(v) => self.run_setting(|s, j| {
                s.nest.priority_first = v;
                j.priority_first = v;
            }),
            Change::RuleRole(i, role) => {
                if let Some(r) = self.settings.import.layer_rules.get_mut(i) {
                    r.role = role;
                }
            }
            Change::AddRule => self.settings.import.layer_rules.push(LayerRuleSetting {
                pattern: String::new(),
                role: "ignore".into(),
            }),
            Change::RemoveRule(i) => {
                if i < self.settings.import.layer_rules.len() {
                    self.settings.import.layer_rules.remove(i);
                }
            }
        }
        // the text in the boxes is in the old unit, or of a row that moved
        self.bufs.clear();
        self.settings_changed();
    }

    /// Two materials with the same name and thickness cannot be told apart.
    pub fn duplicate_materials(&self) -> bool {
        let mut labels: Vec<String> = self.settings.materials.iter().map(|m| m.label()).collect();
        let n = labels.len();
        labels.sort();
        labels.dedup();
        labels.len() != n
    }

    fn typed(&self, f: &Field, current: String) -> String {
        self.bufs.get(f).cloned().unwrap_or(current)
    }

    fn number<'a>(&'a self, c: Ctx<'a>, f: Field, current: String) -> Element<'a, Message> {
        let shown = self.typed(&f, current);
        num_input(c, &shown, 80.0, move |v| Message::Edit(f.clone(), v))
    }

    /// The rows below the first part of a settings page.
    pub fn more_rows<'a>(&'a self, c: Ctx<'a>, tab: Tab) -> Element<'a, Message> {
        let s = &self.settings;
        let none = String::new;
        let toggle = |on: bool, f: crate::app::BoolRef| {
            toggler(on)
                .on_toggle(move |v| Message::SetBool(f, v))
                .size(18)
        };
        let units = |current: Units, on: fn(Units) -> Change| {
            segmented(
                c,
                &[
                    (Units::Mm, c.tr("unit-choice-mm")),
                    (Units::Inch, c.tr("unit-choice-inch")),
                ],
                current,
                move |u| change(on(u)),
            )
        };
        let mut col = column![].spacing(2);
        match tab {
            Tab::General => {
                col = col
                    .push(self.row(
                        c,
                        "set-units",
                        c.tr("set-units-help"),
                        units(s.general.units, Change::Units),
                    ))
                    .push(self.row(
                        c,
                        "set-decimals",
                        none(),
                        segmented(
                            c,
                            &[0u8, 1, 2, 3, 4].map(|d| (d, d.to_string())),
                            s.general.decimals,
                            |d| change(Change::Decimals(d)),
                        ),
                    ))
                    .push(self.row(
                        c,
                        "set-reopen-last",
                        none(),
                        toggle(s.general.reopen_last, |a| &mut a.general.reopen_last),
                    ))
                    .push(self.row(
                        c,
                        "set-autosave",
                        c.tr("set-autosave-help"),
                        segmented(
                            c,
                            &[0u32, 30, 60, 300].map(|n| {
                                let label = match n {
                                    0 => c.tr("auto-off"),
                                    n => c.i.ta("set-autosave-every", &[("n", n.into())]),
                                };
                                (n, label)
                            }),
                            s.general.autosave_interval_s,
                            |n| change(Change::Autosave(n)),
                        ),
                    ))
                    .push(self.row(
                        c,
                        "set-restore-work",
                        c.tr("set-restore-work-help"),
                        segmented(
                            c,
                            &AutoMode::ALL.map(|m| (m, c.tr(&format!("auto-{}", m.key())))),
                            s.general.restore_work,
                            |m| change(Change::RestoreWork(m)),
                        ),
                    ))
                    .push(self.general_extras(c));
            }
            Tab::Nesting if c.advanced => {
                let corner = s.nest.start_corner;
                let shown = corner_choices(c).into_iter().find(|x| x.0 == corner);
                col = col
                    .push(
                        self.row(
                            c,
                            "set-start-corner",
                            c.tr("set-start-corner-help"),
                            styled_pick(c, corner_choices(c), shown, |x: Choice<OriginChoice>| {
                                change(Change::StartCorner(x.0))
                            })
                            .width(180),
                        ),
                    )
                    .push(self.row(
                        c,
                        "set-fill-direction",
                        c.tr("set-fill-direction-help"),
                        segmented(
                            c,
                            &[
                                (FillChoice::X, c.tr("fill-x")),
                                (FillChoice::Y, c.tr("fill-y")),
                            ],
                            s.nest.fill_direction,
                            |v| change(Change::Fill(v)),
                        ),
                    ))
                    .push(
                        self.row(
                            c,
                            "set-priority-first",
                            c.tr("set-priority-first-help"),
                            toggler(s.nest.priority_first)
                                .on_toggle(|v| change(Change::PriorityFirst(v)))
                                .size(18),
                        ),
                    )
                    .push(section(c, c.tr("set-performance")))
                    .push(self.row(
                        c,
                        "set-keep-core",
                        c.tr("set-keep-core-help"),
                        toggle(s.perf.keep_core_free, |a| &mut a.perf.keep_core_free),
                    ))
                    .push(self.row(
                        c,
                        "set-cache",
                        c.tr("set-cache-help"),
                        self.number(c, Field::CacheMb, s.perf.shape_cache_mb.to_string()),
                    ));
            }
            Tab::Import => {
                col = col.push(self.row(
                    c,
                    "set-default-units",
                    c.tr("set-default-units-help"),
                    units(s.import.default_units, Change::DefaultUnits),
                ));
                if s.features.marking {
                    col = col.push(self.row(
                        c,
                        "set-text-mark",
                        c.tr("set-text-mark-help"),
                        toggle(s.import.text_as_mark, |a| &mut a.import.text_as_mark),
                    ));
                }
                if c.advanced {
                    let tol = |f: Field, mm: f64| self.number(c, f, input_value(mm, c.units));
                    col = col
                        .push(self.row(
                            c,
                            "set-hidden-layers",
                            none(),
                            toggle(s.import.include_hidden_layers, |a| {
                                &mut a.import.include_hidden_layers
                            }),
                        ))
                        .push(self.row(
                            c,
                            "set-auto-orient",
                            c.tr("set-auto-orient-help"),
                            toggle(s.import.auto_orient_split, |a| {
                                &mut a.import.auto_orient_split
                            }),
                        ))
                        .push(self.row(
                            c,
                            "set-curve-tol",
                            c.tr("set-curve-tol-help"),
                            tol(Field::CurveTol, s.import.curve_tolerance_mm),
                        ))
                        .push(self.row(
                            c,
                            "set-match-tol",
                            c.tr("set-match-tol-help"),
                            tol(Field::MatchTol, s.import.match_tolerance_mm),
                        ));
                    let pattern = self.typed(&Field::QtyPattern, s.import.qty_pattern.clone());
                    let help = if nest_dxf::import::valid_quantity_pattern(&pattern) {
                        c.tr("set-qty-pattern-help")
                    } else {
                        c.tr("set-qty-pattern-invalid")
                    };
                    col = col.push(
                        self.row(
                            c,
                            "set-qty-pattern",
                            help,
                            text_input("", &pattern)
                                .on_input(|v| Message::Edit(Field::QtyPattern, v))
                                .size(theme::FONT_M)
                                .padding([5, 8])
                                .width(Length::Fixed(240.0))
                                .style(theme::input(c.t)),
                        ),
                    );
                    col = col.push(self.layer_rules(c));
                }
            }
            Tab::Export => {
                col = col.push(self.row(
                    c,
                    "set-layout",
                    c.tr("set-layout-help"),
                    toggle(s.export.combined, |a| &mut a.export.combined),
                ));
                col = col.push(self.row(
                    c,
                    "exp-overwrite",
                    none(),
                    segmented(
                        c,
                        &[
                            (OverwriteChoice::Ask, c.tr("overwrite-ask")),
                            (OverwriteChoice::Overwrite, c.tr("overwrite-replace")),
                            (OverwriteChoice::Rename, c.tr("overwrite-keep")),
                        ],
                        s.export.overwrite,
                        |v| change(Change::Overwrite(v)),
                    ),
                ));
                if c.advanced {
                    col = col.push(self.row(
                        c,
                        "set-tolerance",
                        c.tr("set-tolerance-help"),
                        self.number(c, Field::Tolerance, s.perf.tolerance_um.to_string()),
                    ));
                }
            }
            Tab::View => {
                col = col.push(self.row(
                    c,
                    "set-thumbnails",
                    none(),
                    toggle(s.perf.thumbnails, |a| &mut a.perf.thumbnails),
                ));
            }
            _ => {}
        }
        col.into()
    }

    fn layer_rules<'a>(&'a self, c: Ctx<'a>) -> Element<'a, Message> {
        let roles = ["cut", "mark", "ignore"].map(|r| (r, c.tr(&format!("role-{r}"))));
        let mut col = column![self.row(
            c,
            "set-layer-rules",
            c.tr("set-layer-rules-help"),
            text_button(
                c,
                c.tr("set-layer-rules-add"),
                Some(change(Change::AddRule)),
                Btn::Secondary
            ),
        )]
        .spacing(theme::S1);
        for (i, rule) in self.settings.import.layer_rules.iter().enumerate() {
            let shown = self.typed(&Field::RulePattern(i), rule.pattern.clone());
            let current = roles
                .iter()
                .map(|r| r.0)
                .find(|r| *r == rule.role)
                .unwrap_or("cut");
            col = col.push(
                row![
                    text_input("*NAME*", &shown) // i18n-ok: example pattern
                        .on_input(move |v| Message::Edit(Field::RulePattern(i), v))
                        .size(theme::FONT_M)
                        .padding([5, 8])
                        .width(Length::Fill)
                        .style(theme::input(c.t)),
                    segmented(c, &roles, current, move |r| change(Change::RuleRole(
                        i,
                        r.to_string()
                    ))),
                    mini_button(
                        c,
                        icons::TRASH_2,
                        change(Change::RemoveRule(i)),
                        c.t.danger,
                        c.tr("tip-remove")
                    ),
                ]
                .spacing(theme::S2)
                .align_y(Alignment::Center),
            );
        }
        col.into()
    }

    /// The question of the export dialog when files would be replaced.
    pub fn overwrite_question<'a>(&'a self, c: Ctx<'a>) -> Option<Element<'a, Message>> {
        let n = self.comfort.overwrite_ask?;
        let answer = |key: &str, o: OverwriteChoice, kind: Btn| {
            text_button(
                c,
                c.tr(key),
                Some(Message::Comfort(Msg::Overwrite(o))),
                kind,
            )
        };
        Some(
            column![
                muted(c, c.i.ta("overwrite-question", &[("n", n.into())])),
                row![
                    answer("overwrite-keep", OverwriteChoice::Rename, Btn::Primary),
                    answer("overwrite-replace", OverwriteChoice::Overwrite, Btn::Danger),
                ]
                .spacing(theme::S2),
                iced::widget::checkbox(self.comfort.overwrite_remember)
                    .label(c.tr("dont-ask-again"))
                    .on_toggle(|v| Message::Comfort(Msg::RememberOverwrite(v)))
                    .size(16)
                    .text_size(theme::FONT_M),
            ]
            .spacing(theme::S2)
            .into(),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::settings_search::ENTRIES;

    /// Every searchable row that holds a value can be put back to its default.
    #[test]
    fn rows_have_a_reset() {
        let d = AppSettings::default();
        let pages = [
            Tab::Materials,
            Tab::Sheets,
            Tab::QuickBar,
            Tab::Presets,
            Tab::Shortcuts,
        ];
        let buttons = [
            "set-wizard",
            "set-prompts",
            "set-export-all",
            "set-import-all",
        ];
        let job_only = ["set-time-limit", "set-seed", "set-pair-min"];
        for e in ENTRIES {
            if pages.contains(&e.tab) || buttons.contains(&e.label) || job_only.contains(&e.label) {
                continue;
            }
            assert!(
                reset_row(e.label, &mut d.clone(), &d),
                "{} has no reset",
                e.label
            );
        }
    }

    #[test]
    fn changed_rows_are_noticed() {
        let d = AppSettings::default();
        let mut s = d.clone();
        assert!(!differs("set-units", &s, &d));
        s.general.units = Units::Inch;
        assert!(differs("set-units", &s, &d));
        assert!(reset_row("set-units", &mut s, &d));
        assert_eq!(s, d);
    }
}
