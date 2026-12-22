//! The Requirements tab of the sidebar (plan phase 5): cards with a badge
//! that says, in words and a mark, whether the model passes.

use std::collections::BTreeMap;

use eframe::egui::{self, RichText};
use shapeit_document::StepId;
use shapeit_document::requirements::{Axis, Requirement, Rule, Status, Unit};
use shapeit_ui_kit::Palette;

use crate::ShapeItApp;
use crate::sidebar::card;

/// A check: the rebuild it was of, the requirements and their results.
type Checked = (u64, Vec<Requirement>, Vec<(u32, Status)>);

/// Results of the last check, kept until the model or the requirements
/// change.
#[derive(Default)]
pub struct RequirementsUi {
    checked: Option<Checked>,
    /// Limits being typed, by requirement and field.
    typing: BTreeMap<(u32, usize), String>,
    pub refused: Option<(u32, String)>,
}

/// The kinds offered by "+ Add", with their name keys.
const KINDS: &[&str] = &[
    "req-kind-fits-bed",
    "req-kind-volume-max",
    "req-kind-volume-min",
    "req-kind-size-max",
    "req-kind-bodies-max",
    "req-kind-no-collision",
    "req-kind-clearance",
    "req-kind-print-cost",
    "req-kind-print-time",
    "req-kind-colours",
];

fn new_rule(kind: &str) -> Rule {
    match kind {
        "req-kind-volume-max" => Rule::VolumeMax {
            body: None,
            limit: "100".into(),
        },
        "req-kind-volume-min" => Rule::VolumeMin {
            body: None,
            limit: "1".into(),
        },
        "req-kind-size-max" => Rule::SizeMax {
            body: None,
            axis: Axis::Z,
            limit: "100".into(),
        },
        "req-kind-bodies-max" => Rule::BodiesMax { limit: "1".into() },
        "req-kind-no-collision" => Rule::NoCollision,
        "req-kind-clearance" => Rule::ClearanceMin { limit: "1".into() },
        "req-kind-print-cost" => Rule::PrintCostMax {
            limit: "5".into(),
            price: "20".into(),
        },
        "req-kind-print-time" => Rule::PrintTimeMax {
            limit: "240".into(),
        },
        "req-kind-colours" => Rule::ColoursMax { limit: "4".into() },
        _ => Rule::FitsBed {
            x: "220".into(),
            y: "220".into(),
            z: "250".into(),
        },
    }
}

/// The name of a unit.
fn unit_key(unit: Unit) -> &'static str {
    match unit {
        Unit::Mm => "req-unit-mm",
        Unit::Cm3 => "req-unit-cm3",
        Unit::Count => "req-unit-count",
        Unit::Percent => "req-unit-percent",
        Unit::Factor => "req-unit-factor",
        Unit::Money => "req-unit-money",
        Unit::Minutes => "req-unit-minutes",
    }
}

/// The word under a badge.
fn badge_key(status: Option<&Status>) -> &'static str {
    match status {
        Some(s) if s.passed() => "req-passed",
        Some(Status::Unknown(_)) | None => "req-unchecked",
        Some(_) => "req-failed",
    }
}

fn kind_key(rule: &Rule) -> &'static str {
    match rule {
        Rule::FitsBed { .. } => "req-kind-fits-bed",
        Rule::VolumeMax { .. } => "req-kind-volume-max",
        Rule::VolumeMin { .. } => "req-kind-volume-min",
        Rule::SizeMax { .. } => "req-kind-size-max",
        Rule::BodiesMax { .. } => "req-kind-bodies-max",
        Rule::NoCollision => "req-kind-no-collision",
        Rule::ClearanceMin { .. } => "req-kind-clearance",
        Rule::PrintCostMax { .. } => "req-kind-print-cost",
        Rule::PrintTimeMax { .. } => "req-kind-print-time",
        Rule::ColoursMax { .. } => "req-kind-colours",
        Rule::Calculation { .. } => "req-kind-calculation",
    }
}

/// The limits of a rule, with their units.
fn limits(rule: &Rule) -> Vec<(String, Unit)> {
    match rule {
        Rule::VolumeMax { limit, .. } | Rule::VolumeMin { limit, .. } => {
            vec![(limit.clone(), Unit::Cm3)]
        }
        Rule::SizeMax { limit, .. } | Rule::ClearanceMin { limit } => {
            vec![(limit.clone(), Unit::Mm)]
        }
        Rule::BodiesMax { limit } | Rule::ColoursMax { limit } => {
            vec![(limit.clone(), Unit::Count)]
        }
        Rule::PrintTimeMax { limit } => vec![(limit.clone(), Unit::Minutes)],
        Rule::PrintCostMax { limit, price } => {
            vec![(limit.clone(), Unit::Money), (price.clone(), Unit::Money)]
        }
        Rule::Calculation { limit, .. } => vec![(limit.clone(), Unit::Factor)],
        Rule::FitsBed { x, y, z } => vec![
            (x.clone(), Unit::Mm),
            (y.clone(), Unit::Mm),
            (z.clone(), Unit::Mm),
        ],
        Rule::NoCollision => Vec::new(),
    }
}

fn with_limit(rule: &Rule, field: usize, text: String) -> Rule {
    let mut rule = rule.clone();
    match &mut rule {
        Rule::VolumeMax { limit, .. }
        | Rule::VolumeMin { limit, .. }
        | Rule::SizeMax { limit, .. }
        | Rule::BodiesMax { limit }
        | Rule::ClearanceMin { limit }
        | Rule::ColoursMax { limit }
        | Rule::PrintTimeMax { limit }
        | Rule::Calculation { limit, .. } => *limit = text,
        Rule::PrintCostMax { limit, price } => {
            if field == 0 {
                *limit = text;
            } else {
                *price = text;
            }
        }
        Rule::FitsBed { x, y, z } => match field {
            0 => *x = text,
            1 => *y = text,
            _ => *z = text,
        },
        Rule::NoCollision => {}
    }
    rule
}

fn body_of(rule: &mut Rule) -> Option<&mut Option<StepId>> {
    match rule {
        Rule::VolumeMax { body, .. }
        | Rule::VolumeMin { body, .. }
        | Rule::SizeMax { body, .. } => Some(body),
        _ => None,
    }
}

impl ShapeItApp {
    /// The results for the model on screen, checked again when it changed.
    pub(crate) fn requirement_results(&mut self) -> Vec<(u32, Status)> {
        let content = self.workspace.content;
        let requirements = self.workspace.document().requirements.clone();
        if let Some((at, of, results)) = &self.requirements_ui.checked
            && *at == content
            && *of == requirements
        {
            return results.clone();
        }
        let results = shapeit_document::requirements::check(
            self.workspace.document(),
            &self.workspace.built.bodies,
        );
        self.requirements_ui.checked = Some((content, requirements, results.clone()));
        results
    }

    pub(crate) fn requirements_tab(&mut self, ui: &mut egui::Ui, palette: &Palette) {
        let requirements = self.workspace.document().requirements.clone();
        let results = self.requirement_results();
        let mut add = None;
        ui.horizontal(|ui| {
            ui.label(
                RichText::new(self.tr.tr("requirements-heading"))
                    .strong()
                    .size(15.0),
            );
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.menu_button(self.tr.tr("variables-add"), |ui| {
                    for kind in KINDS {
                        if ui.button(self.tr.tr(kind)).clicked() {
                            add = Some(*kind);
                            ui.close();
                        }
                    }
                });
            });
        });
        ui.add_space(4.0);
        if requirements.is_empty() {
            card(palette).show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.label(RichText::new(self.tr.tr("requirements-empty-title")).strong());
                ui.add_space(2.0);
                ui.label(RichText::new(self.tr.tr("requirements-empty")).color(palette.text_muted));
            });
        } else {
            let passed = results.iter().filter(|(_, s)| s.passed()).count();
            ui.label(
                RichText::new(self.tr.tr_args(
                    "req-summary",
                    &[
                        ("passed", &passed.to_string()),
                        ("total", &requirements.len().to_string()),
                    ],
                ))
                .color(palette.text_muted),
            );
            ui.add_space(4.0);
        }
        let bodies: Vec<(StepId, String)> = self
            .workspace
            .built
            .meshes
            .keys()
            .map(|id| (*id, self.workspace.document().body_name(*id)))
            .collect();
        let mut changed: Option<(u32, Rule)> = None;
        let mut delete = None;
        for r in &requirements {
            let status = results
                .iter()
                .find(|(id, _)| *id == r.id)
                .map(|(_, s)| s.clone());
            card(palette).show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal(|ui| {
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        let x = ui
                            .add(egui::Button::new("✕").frame(false))
                            .on_hover_text(self.tr.tr("req-delete"));
                        x.widget_info(|| {
                            egui::WidgetInfo::labeled(
                                egui::Role::Button,
                                true,
                                self.tr.tr("req-delete"),
                            )
                        });
                        if x.clicked() {
                            delete = Some(r.id);
                        }
                        ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                            ui.add(
                                egui::Label::new(
                                    RichText::new(self.tr.tr(kind_key(&r.rule))).strong(),
                                )
                                .truncate(),
                            );
                        });
                    });
                });
                // Which body, where the rule has one.
                let mut rule = r.rule.clone();
                if let Some(body) = body_of(&mut rule) {
                    let shown = match body {
                        Some(b) => self.workspace.document().body_name(*b),
                        None => self.tr.tr("req-all-bodies"),
                    };
                    let before = *body;
                    egui::ComboBox::from_id_salt(("req-body", r.id))
                        .selected_text(shown)
                        .show_ui(ui, |ui| {
                            ui.selectable_value(body, None, self.tr.tr("req-all-bodies"));
                            for (id, name) in &bodies {
                                ui.selectable_value(body, Some(*id), name);
                            }
                        });
                    if *body != before {
                        changed = Some((r.id, rule.clone()));
                    }
                }
                if let Rule::SizeMax { axis, .. } = &mut rule {
                    let before = *axis;
                    ui.horizontal(|ui| {
                        ui.label(self.tr.tr("req-axis"));
                        for (a, name) in [(Axis::X, "X"), (Axis::Y, "Y"), (Axis::Z, "Z")] {
                            ui.selectable_value(axis, a, name);
                        }
                    });
                    if *axis != before {
                        changed = Some((r.id, rule.clone()));
                    }
                }
                let fields = limits(&r.rule);
                if !fields.is_empty() {
                    ui.horizontal(|ui| {
                        let sign = match r.rule {
                            Rule::VolumeMin { .. } => "≥",
                            Rule::FitsBed { .. } => "",
                            _ => "≤",
                        };
                        if !sign.is_empty() {
                            ui.label(RichText::new(sign).strong());
                        }
                        for (i, (text, unit)) in fields.iter().enumerate() {
                            if i > 0 {
                                ui.label("×");
                            }
                            let typed = self
                                .requirements_ui
                                .typing
                                .entry((r.id, i))
                                .or_insert_with(|| text.clone());
                            let field = ui.add(
                                egui::TextEdit::singleline(typed)
                                    .font(egui::TextStyle::Monospace)
                                    .desired_width(if fields.len() > 1 { 44.0 } else { 80.0 }),
                            );
                            let name = self.tr.tr("req-limit");
                            field.widget_info(|| {
                                egui::WidgetInfo::labeled(egui::Role::TextInput, true, &name)
                            });
                            if field.lost_focus() && typed.trim() != text {
                                changed = Some((r.id, with_limit(&r.rule, i, typed.clone())));
                            }
                            if i + 1 == fields.len() {
                                ui.label(
                                    RichText::new(self.tr.tr(unit_key(*unit)))
                                        .color(palette.text_muted),
                                );
                            }
                        }
                    });
                }
                ui.horizontal_wrapped(|ui| {
                    badge(ui, palette, &self.tr, status.as_ref());
                    if let Some(status) = &status {
                        ui.label(
                            RichText::new(self.status_text(status))
                                .small()
                                .color(palette.text_muted),
                        );
                    }
                });
                if let Some((id, why)) = &self.requirements_ui.refused
                    && *id == r.id
                {
                    ui.label(RichText::new(why).small().color(palette.danger));
                }
            });
            ui.add_space(6.0);
        }
        if let Some(kind) = add {
            let rule = new_rule(kind);
            self.change_requirements(None, |d| d.add_requirement(rule, "").map(|_| ()));
        }
        if let Some((id, rule)) = changed {
            self.change_requirements(Some(id), |d| d.set_requirement(id, rule));
        }
        if let Some(id) = delete {
            self.requirements_ui.typing.retain(|(r, _), _| *r != id);
            self.change_requirements(Some(id), |d| d.delete_requirement(id));
        }
    }

    fn change_requirements(
        &mut self,
        id: Option<u32>,
        edit: impl FnOnce(
            &mut shapeit_document::Document,
        ) -> Result<(), shapeit_document::requirements::RequirementError>,
    ) {
        if self.refuse_read_only() {
            return;
        }
        let mut trial = self.workspace.document().clone();
        match edit(&mut trial) {
            Ok(()) => {
                let label = self.tr.tr("requirements-heading");
                self.workspace.change(&label, |d| *d = trial);
                self.requirements_ui.refused = None;
                if let Some(id) = id {
                    self.requirements_ui.typing.retain(|(r, _), _| *r != id);
                }
            }
            Err(e) => {
                let why = match e {
                    shapeit_document::requirements::RequirementError::BadLimit(limit, _) => {
                        self.tr.tr_args("req-bad-limit", &[("limit", &limit)])
                    }
                    shapeit_document::requirements::RequirementError::NotFound(_) => {
                        self.tr.tr("req-gone")
                    }
                };
                self.requirements_ui.refused = Some((id.unwrap_or(0), why));
            }
        }
    }

    fn status_text(&self, status: &Status) -> String {
        let comma = self.tr.language() == shapeit_i18n::Language::Russian;
        let number = |v: f64, unit: Unit| {
            let decimals = if unit == Unit::Count { 0 } else { 2 };
            format!(
                "{} {}",
                shapeit_numbers::format(v, decimals, comma),
                self.tr.tr(unit_key(unit))
            )
        };
        match status {
            Status::Pass { actual, unit, .. } => self
                .tr
                .tr_args("req-now", &[("value", &number(*actual, *unit))]),
            Status::Fail {
                actual,
                limit,
                unit,
            } => self.tr.tr_args(
                "req-now-over",
                &[
                    ("value", &number(*actual, *unit)),
                    ("limit", &number(*limit, *unit)),
                ],
            ),
            Status::Collides(pairs) => {
                let names: Vec<String> = pairs
                    .iter()
                    .map(|(a, b)| {
                        format!(
                            "{} ∩ {}",
                            self.workspace.document().body_name(*a),
                            self.workspace.document().body_name(*b)
                        )
                    })
                    .collect();
                self.tr
                    .tr_args("req-collides", &[("pairs", &names.join(", "))])
            }
            Status::NoCollision => self.tr.tr("req-apart"),
            Status::Unknown(why) => self.tr.tr_args("req-unknown", &[("why", why)]),
        }
    }
}

/// Passed, failed or unknown, said with a mark and a word, never by
/// colour alone (plan §2.3).
fn badge(
    ui: &mut egui::Ui,
    palette: &Palette,
    tr: &shapeit_i18n::Localizer,
    status: Option<&Status>,
) {
    let (mark, tint) = match status {
        Some(s) if s.passed() => ("✓", palette.accent),
        Some(Status::Unknown(_)) | None => ("?", palette.text_muted),
        Some(_) => ("✕", palette.warning),
    };
    let key = badge_key(status);
    egui::Frame::new()
        .fill(tint.gamma_multiply(0.18))
        .corner_radius(9.0)
        .inner_margin(egui::Margin::symmetric(7, 1))
        .show(ui, |ui| {
            ui.label(
                RichText::new(format!("{mark} {}", tr.tr(key)))
                    .size(12.0)
                    .strong()
                    .color(tint),
            );
        });
}
