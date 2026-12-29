//! Plan phase 5: the history timeline along the bottom of the view. Each
//! step is a chip with the icon of its command and its number; a failed
//! step has a red badge, a suppressed one is faded, and the steps after the
//! rollback marker are dimmed. Right click: edit, suppress, roll back here,
//! delete.

use std::collections::BTreeMap;
use std::time::Duration;

use eframe::egui::{self, RichText};
use shapeit_commands::CommandId;
use shapeit_core::Primitive;
use shapeit_document::{Operation, StepId};
use shapeit_ui_kit::Palette;

use crate::{ShapeItApp, toolbar};

/// How many steps alike in a row are shown as one.
const ALIKE: usize = 3;

/// The command whose icon and name a step shows.
pub fn command_of(operation: &Operation) -> CommandId {
    use shapeit_core::Boolean;
    match operation {
        Operation::Primitive { primitive, .. } => match primitive {
            Primitive::Box { .. } => CommandId::AddBox,
            Primitive::Cylinder { .. } => CommandId::AddCylinder,
            Primitive::Sphere { .. } => CommandId::AddSphere,
            Primitive::Cone { .. } => CommandId::AddCone,
            Primitive::Torus { .. } => CommandId::AddTorus,
        },
        Operation::Boolean { operation, .. } => match operation {
            Boolean::Union => CommandId::Union,
            Boolean::Difference => CommandId::Subtract,
            Boolean::Intersection => CommandId::Intersect,
        },
        Operation::Move { .. } => CommandId::MoveBody,
        Operation::Rotate { .. } => CommandId::RotateBody,
        Operation::Scale { .. } => CommandId::Scale,
        Operation::Copy { .. } => CommandId::Copy,
        Operation::Split { .. } => CommandId::Split,
        Operation::Delete { .. } => CommandId::Delete,
        Operation::Sketch { .. } | Operation::SpaceSketch { .. } => CommandId::NewSketch,
        Operation::Plane { .. } => CommandId::ConstructionPlane,
        Operation::Axis { .. } => CommandId::ConstructionAxis,
        Operation::Extrude { .. } => CommandId::Extrude,
        Operation::Revolve { .. } => CommandId::Revolve,
        Operation::Sweep { .. } => CommandId::Sweep,
        Operation::Loft { .. } => CommandId::Loft,
        Operation::Fillet { chamfer: false, .. } => CommandId::Fillet,
        Operation::Fillet { chamfer: true, .. } => CommandId::Chamfer,
        Operation::Shell { .. } => CommandId::Shell,
        Operation::Process {
            process: shapeit_document::process::Process::Lattice { .. },
            ..
        } => CommandId::Lattice,
        Operation::Process { .. } => CommandId::Relief,
        Operation::Mate { .. } | Operation::Route { .. } => CommandId::Assembly,
        Operation::Subd { .. } => CommandId::Smooth,
        Operation::Wall { .. }
        | Operation::Opening { .. }
        | Operation::Slab { .. }
        | Operation::Roof { .. }
        | Operation::Stair { .. } => CommandId::Building,
        Operation::PushPull { .. } => CommandId::PushPull,
        Operation::OffsetFaces { .. } => CommandId::OffsetFaces,
        Operation::DeleteFaces { .. } => CommandId::DeleteFaces,
        Operation::MoveHole { .. } => CommandId::MoveHole,
        Operation::MoveElement { .. } => CommandId::ViewElements,
        Operation::Draft { .. } => CommandId::Draft,
        Operation::Hole { .. } => CommandId::Hole,
        Operation::Thread { .. } => CommandId::Thread,
        Operation::Mirror { .. } => CommandId::Mirror,
        Operation::Pattern { .. } => CommandId::Pattern,
        Operation::Part { .. } => CommandId::Parts,
        Operation::Frame { .. } => CommandId::Frame,
        Operation::Import { .. } | Operation::Scan { .. } => CommandId::Import,
        Operation::Fixed { .. } => CommandId::FixBody,
        Operation::Enclosure { .. } => CommandId::Enclosure,
        Operation::SheetBase { .. } => CommandId::SheetBase,
        Operation::Flange { flange, .. } if flange.angle >= 180.0 => CommandId::Hem,
        Operation::Flange { .. } => CommandId::Flange,
        Operation::Fold { .. } => CommandId::Fold,
        Operation::SheetCut { .. } => CommandId::SheetCut,
        Operation::Script { .. } => CommandId::Script,
        Operation::Blank { .. } => CommandId::Parts,
    }
}

/// A rebuild shorter than this shows no card: it would only flash.
const SLOW: Duration = Duration::from_millis(800);

impl ShapeItApp {
    /// Over the view while a long rebuild runs: the step, the time it has
    /// taken and the way to stop it.
    pub(crate) fn progress_card(&mut self, ui: &egui::Ui, view: egui::Rect, palette: &Palette) {
        let Some((index, time)) = self.workspace.computing() else {
            return;
        };
        ui.ctx().request_repaint_after(Duration::from_millis(200));
        if time < SLOW {
            return;
        }
        let steps = &self.workspace.document().steps;
        let name = steps
            .get(index)
            .and_then(|s| shapeit_commands::find(command_of(&s.operation)))
            .map(|c| self.tr.tr(c.label_key))
            .unwrap_or_default();
        let text = self.tr.tr_args(
            "progress-step",
            &[
                ("n", &(index + 1).to_string()),
                ("total", &steps.len().to_string()),
                ("name", &name),
            ],
        );
        let seconds = self
            .tr
            .tr_args("progress-seconds", &[("n", &time.as_secs().to_string())]);
        let mut cancel = false;
        egui::Area::new(egui::Id::unique("progress-card"))
            .pivot(egui::Align2::CENTER_TOP)
            .fixed_pos(view.center_top() + egui::vec2(0.0, 56.0))
            .order(egui::Order::Foreground)
            .show(ui.ctx(), |ui| {
                egui::Frame::popup(ui.style())
                    .fill(palette.surface_raised)
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            ui.spinner();
                            ui.label(text);
                            ui.label(RichText::new(seconds).color(palette.text_muted));
                            cancel = ui.button(self.tr.tr("status-cancel")).clicked();
                        });
                    });
            });
        if cancel {
            self.workspace.cancel();
        }
    }
}

/// What a step is called on the timeline: the name given to it, else what
/// it does with its main size.
pub fn title(
    tr: &shapeit_i18n::Localizer,
    document: &shapeit_document::Document,
    step: &shapeit_document::Step,
) -> String {
    use shapeit_core::Extent;
    use shapeit_document::features::Combine;
    if let Some(name) = document.step_names.get(&step.id) {
        return name.clone();
    }
    let comma = tr.language() == shapeit_i18n::Language::Russian;
    let size = |mm: f64| shapeit_numbers::format(mm.abs() / document.units.millimetres(), 3, comma);
    let plain = shapeit_commands::find(command_of(&step.operation))
        .map(|c| tr.tr(c.label_key))
        .unwrap_or_default();
    match &step.operation {
        Operation::Part { part, params, .. } => crate::parts_ui::part_title(tr, part, params),
        Operation::Sweep { diameter, .. } if *diameter > 0.0 => {
            format!("{} Ø{}", tr.tr("cmd-tube"), size(*diameter))
        }
        Operation::Extrude {
            extent, combine, ..
        } => {
            let what = match combine {
                Combine::Cut => tr.tr("step-cut"),
                Combine::Join => tr.tr("step-join"),
                _ => plain,
            };
            match extent {
                Extent::Distance { distance } | Extent::Symmetric { distance } => {
                    format!("{what} {}", size(*distance))
                }
                Extent::TwoSides { forward, backward } => {
                    format!("{what} {}", size(forward.abs() + backward.abs()))
                }
                Extent::ThroughAll { .. } => format!("{what} {}", tr.tr("step-through")),
            }
        }
        // Metric sizes are millimetres whatever the units.
        Operation::Thread { diameter, .. } => {
            format!("{plain} M{}", shapeit_numbers::format(*diameter, 2, comma))
        }
        Operation::Fillet {
            radius, chamfer, ..
        } => {
            let letter = if *chamfer { "" } else { "R" };
            format!("{plain} {letter}{}", size(*radius))
        }
        Operation::Shell { thickness, .. } => format!("{plain} {}", size(*thickness)),
        _ => plain,
    }
}

/// Which part's history is shown in place of the whole.
#[derive(Default)]
pub(crate) struct PartHistory {
    bodies: Vec<StepId>,
    /// The whole history was asked for, though a part is picked.
    whole: bool,
    /// The steps of the bodies, and the revision they were worked out at.
    steps: Option<(u64, std::collections::BTreeSet<StepId>)>,
    /// What a click on a step in the panel left picked: the part stays
    /// shown, though the step was a sketch or made another body.
    clicked: Option<Vec<StepId>>,
}

impl PartHistory {
    /// Follows the selection.
    fn follow(
        &mut self,
        selected: &[StepId],
        is_body: impl Fn(StepId) -> bool,
        document: &shapeit_document::Document,
        revision: u64,
    ) {
        if self.clicked.as_deref() != Some(selected) {
            self.clicked = None;
            let bodies: Vec<StepId> = selected.iter().copied().filter(|&s| is_body(s)).collect();
            if bodies != self.bodies {
                *self = Self {
                    bodies,
                    ..Self::default()
                };
            }
        }
        if !self.bodies.is_empty() && self.steps.as_ref().is_none_or(|s| s.0 != revision) {
            let steps = shapeit_document::history_of(document, &self.bodies);
            self.steps = Some((revision, steps));
        }
    }

    /// The steps to show; none: all of them.
    fn shown(&self) -> Option<&std::collections::BTreeSet<StepId>> {
        let steps = &self.steps.as_ref()?.1;
        (!self.whole && !steps.is_empty()).then_some(steps)
    }
}

/// What the user asked of the timeline this frame.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum TimelineAction {
    Select(StepId),
    Edit(StepId),
    Suppress(StepId, bool),
    RollBack(Option<StepId>),
    Delete(StepId),
    /// Take the first step to where the second stands.
    Move(StepId, StepId),
    NewVariant(StepId),
    CopyToVariant(StepId, u32),
    /// Ask for a new name.
    Rename(StepId),
}

/// From here a step is felt when it is edited.
const NOTICEABLE_STEP: Duration = Duration::from_millis(300);
/// From here a step is the first thing to speed up.
const SLOW_STEP: Duration = Duration::from_secs(2);

/// How long a step took, as people say it.
pub fn duration_text(tr: &shapeit_i18n::Localizer, time: Duration) -> String {
    let ms = time.as_secs_f64() * 1000.0;
    if ms < 1.0 {
        tr.tr("time-under-ms")
    } else if ms < 1000.0 {
        tr.tr_args("time-ms", &[("n", &format!("{ms:.0}"))])
    } else {
        let comma = tr.language() == shapeit_i18n::Language::Russian;
        let n = shapeit_numbers::format(ms / 1000.0, 1, comma);
        tr.tr_args("time-s", &[("n", &n)])
    }
}

impl ShapeItApp {
    /// The timeline strip; drawn in a bottom panel above the status line.
    pub(crate) fn timeline(&mut self, ui: &mut egui::Ui, palette: &Palette) {
        let document = self.workspace.document();
        let steps: Vec<_> = document.steps.clone();
        let built_until = document.built_until().unwrap_or(steps.len());
        let rollback = document.rollback;
        let errors: BTreeMap<StepId, String> = self
            .workspace
            .built
            .errors
            .iter()
            .map(|(id, e)| {
                (
                    *id,
                    format!(
                        "{} {}",
                        self.tr.tr(e.kind.message_key()),
                        self.tr.tr(e.kind.hint_key())
                    ),
                )
            })
            .collect();
        let times: BTreeMap<StepId, Duration> = self
            .workspace
            .built
            .states
            .iter()
            .map(|s| (s.step, s.time))
            .collect();
        let selected: Vec<StepId> = self.workspace.selection.to_vec();
        // With the frame figures on, each step says what it cost.
        let costs = self.settings.show_frames;
        let meshes = &self.workspace.built.meshes;
        self.part_history.follow(
            &selected,
            |s| meshes.contains_key(&s),
            self.workspace.editor.document(),
            self.workspace.editor.revision(),
        );
        let part = self.part_history.shown().cloned();
        let shown = |id: StepId| part.as_ref().is_none_or(|p| p.contains(&id));
        // What the chip that goes between the part and the whole says.
        let scope = self.part_history.steps.is_some().then(|| {
            let bodies = &self.part_history.bodies;
            let name = match bodies.as_slice() {
                [body] => self.object_name(*body),
                _ => bodies.len().to_string(),
            };
            (part.is_some(), name)
        });
        let document = self.workspace.document();
        let others: Vec<(u32, String)> = document
            .variants
            .iter()
            .filter(|v| v.id != document.variant)
            .map(|v| (v.id, v.name.clone()))
            .collect();
        let mut action = None;
        let mut hovered = None;
        ui.horizontal(|ui| {
            self.variants_strip(ui, palette);
            ui.add_space(4.0);
            ui.label(
                RichText::new(self.tr.tr("timeline-heading"))
                    .small()
                    .strong()
                    .color(palette.text_muted),
            );
            ui.add_space(4.0);
            if let Some((own, name)) = &scope {
                let text = format!("{}: {name}", self.tr.tr("timeline-part"));
                if ui
                    .selectable_label(*own, RichText::new(text).small())
                    .on_hover_text(self.tr.tr("timeline-part-hint"))
                    .clicked()
                {
                    self.part_history.whole = *own;
                }
                ui.add_space(4.0);
            }
            if steps.is_empty() {
                ui.label(
                    RichText::new(self.tr.tr("timeline-empty"))
                        .small()
                        .color(palette.text_muted),
                );
                return;
            }
            egui::ScrollArea::horizontal()
                .id_salt("timeline")
                .auto_shrink([false, true])
                .stick_to_right(true)
                .show(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 3.0;
                        let names: Vec<String> = steps
                            .iter()
                            .map(|s| title(&self.tr, self.workspace.document(), s))
                            .collect();
                        let plain: Vec<bool> = steps
                            .iter()
                            .enumerate()
                            .map(|(i, s)| {
                                !s.suppressed && i < built_until && !errors.contains_key(&s.id)
                            })
                            .collect();
                        // A part's history is short: all of it is there.
                        let older = if part.is_some() {
                            0
                        } else {
                            steps
                                .len()
                                .saturating_sub(self.settings.history_steps.max(1) as usize)
                        };
                        let mut at = 0;
                        if older > 0 {
                            let text = format!("{}: {older}", self.tr.tr("timeline-older"));
                            if ui
                                .selectable_label(self.timeline_older, text)
                                .on_hover_text(self.tr.tr("timeline-older-hint"))
                                .clicked()
                            {
                                self.timeline_older = !self.timeline_older;
                            }
                            if !self.timeline_older {
                                at = older;
                            }
                        }
                        while at < steps.len() {
                            let i = at;
                            at += 1;
                            let step = &steps[i];
                            if !shown(step.id) {
                                continue;
                            }
                            let id = command_of(&step.operation);
                            let name = names[i].clone();
                            // Steps alike in a row are one chip until it
                            // is opened.
                            let run = (i..steps.len())
                                .take_while(|&k| plain[k] && names[k] == name && shown(steps[k].id))
                                .count();
                            if run >= ALIKE && self.timeline_group != Some(step.id) {
                                at = i + run;
                                let label = format!("{name} ×{run}");
                                let lit = steps[i..at].iter().any(|s| selected.contains(&s.id));
                                let tip = format!("#{}–#{at}", i + 1);
                                let sum: Duration =
                                    steps[i..at].iter().filter_map(|s| times.get(&s.id)).sum();
                                let cost = costs.then(|| cost_of(&self.tr, palette, sum));
                                if chip(ui, palette, id, i + 1, &label, lit, false, false, cost)
                                    .on_hover_text(tip)
                                    .clicked()
                                {
                                    self.timeline_group = Some(step.id);
                                }
                                continue;
                            }
                            let after = i >= built_until;
                            let error = errors.get(&step.id);
                            let mut tip = format!("{} · #{}", name, i + 1);
                            if let Some(t) = times.get(&step.id) {
                                tip.push_str(&format!(" · {}", duration_text(&self.tr, *t)));
                            }
                            if step.suppressed {
                                tip.push('\n');
                                tip.push_str(&self.tr.tr("timeline-suppressed"));
                            }
                            if after {
                                tip.push('\n');
                                tip.push_str(&self.tr.tr("timeline-after-rollback"));
                            }
                            if let Some(e) = error {
                                tip.push('\n');
                                tip.push_str(e);
                            }
                            let lit = selected.contains(&step.id);
                            let response = chip(
                                ui,
                                palette,
                                id,
                                i + 1,
                                &name,
                                lit,
                                step.suppressed || after,
                                error.is_some(),
                                times
                                    .get(&step.id)
                                    .filter(|_| costs)
                                    .map(|t| cost_of(&self.tr, palette, *t)),
                            );
                            let picture = response
                                .hovered()
                                .then(|| self.step_picture(ui.ctx(), palette, i))
                                .flatten();
                            let response = response.on_hover_ui(|ui| {
                                if let Some(id) = picture {
                                    ui.image((id, egui::vec2(140.0, 140.0)));
                                }
                                ui.label(&tip);
                            });
                            // A step is dragged onto another to move there.
                            response.dnd_set_drag_payload(step.id);
                            if let Some(dragged) = response.dnd_release_payload::<StepId>() {
                                action = Some(TimelineAction::Move(*dragged, step.id));
                            }
                            if response.hovered() {
                                hovered = Some(step.id);
                            }
                            if response.clicked() {
                                action = Some(TimelineAction::Select(step.id));
                            }
                            if response.double_clicked() {
                                action = Some(TimelineAction::Edit(step.id));
                            }
                            response.context_menu(|ui| {
                                if ui.button(self.tr.tr("timeline-edit")).clicked() {
                                    action = Some(TimelineAction::Edit(step.id));
                                }
                                let text = if step.suppressed {
                                    self.tr.tr("timeline-unsuppress")
                                } else {
                                    self.tr.tr("timeline-suppress")
                                };
                                if ui.button(self.tr.tr("cmd-rename")).clicked() {
                                    action = Some(TimelineAction::Rename(step.id));
                                }
                                if ui.button(text).clicked() {
                                    action =
                                        Some(TimelineAction::Suppress(step.id, !step.suppressed));
                                }
                                if ui.button(self.tr.tr("timeline-roll-back-here")).clicked() {
                                    action = Some(TimelineAction::RollBack(Some(step.id)));
                                }
                                ui.separator();
                                if ui.button(self.tr.tr("variant-from-here")).clicked() {
                                    action = Some(TimelineAction::NewVariant(step.id));
                                }
                                if !others.is_empty() {
                                    ui.menu_button(self.tr.tr("variant-copy-step"), |ui| {
                                        for (v, name) in &others {
                                            if ui.button(name).clicked() {
                                                action = Some(TimelineAction::CopyToVariant(
                                                    step.id, *v,
                                                ));
                                            }
                                        }
                                    });
                                }
                                ui.separator();
                                if ui.button(self.tr.tr("timeline-delete")).clicked() {
                                    action = Some(TimelineAction::Delete(step.id));
                                }
                            });
                            if rollback == Some(step.id) {
                                marker(ui, palette, &self.tr.tr("timeline-marker"));
                            }
                        }
                    });
                });
        });
        if rollback.is_some()
            && ui
                .horizontal(|ui| {
                    ui.label(
                        RichText::new(self.tr.tr("timeline-rolled-back"))
                            .small()
                            .color(palette.warning),
                    );
                    ui.small_button(self.tr.tr("timeline-roll-to-end"))
                        .clicked()
                })
                .inner
        {
            action = Some(TimelineAction::RollBack(None));
        }
        // What the step under the pointer touched lights up in the view.
        let touched = hovered.map_or_else(Vec::new, |id| self.workspace.document().touched(id));
        if touched != self.workspace.touched {
            self.workspace.touched = touched;
            ui.ctx().request_repaint();
        }
        if let Some(action) = action {
            self.timeline_action(action);
        }
        self.step_name_field(ui.ctx(), palette);
    }

    /// The small card a step's new name is typed in.
    fn step_name_field(&mut self, ctx: &egui::Context, palette: &Palette) {
        let Some((id, mut name, fresh)) = self.naming_step.take() else {
            return;
        };
        let label = self.tr.tr("timeline-name");
        let mut keep = true;
        egui::Area::new(egui::Id::unique("step-name"))
            .anchor(egui::Align2::CENTER_BOTTOM, egui::vec2(0.0, -96.0))
            .order(egui::Order::Foreground)
            .show(ctx, |ui| {
                egui::Frame::popup(ui.style())
                    .fill(palette.surface_raised)
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            let caption = ui.label(&label);
                            let mut shown = egui::TextEdit::singleline(&mut name)
                                .desired_width(220.0)
                                .show(ui);
                            if fresh {
                                shown.response.request_focus();
                                shown.state.cursor.set_char_range(Some(
                                    egui::text::CCursorRange::select_all(&shown.galley),
                                ));
                                shown.state.clone().store(ui.ctx(), shown.response.id);
                            }
                            let field = shown.response.response.labelled_by(caption.id);
                            if field.lost_focus() && !fresh {
                                keep = false;
                                // Enter keeps the name; Escape and a click
                                // elsewhere leave the old one.
                                if ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                                    let new = name.trim().to_owned();
                                    self.workspace.change("rename step", |d| {
                                        if new.is_empty() {
                                            d.step_names.remove(&id);
                                        } else {
                                            d.step_names.insert(id, new);
                                        }
                                    });
                                }
                            }
                        });
                    });
            });
        if keep {
            self.naming_step = Some((id, name, false));
        }
    }

    pub(crate) fn timeline_action(&mut self, action: TimelineAction) {
        let editing = !matches!(action, TimelineAction::Select(_) | TimelineAction::Edit(_));
        if editing && self.refuse_read_only() {
            return;
        }
        match action {
            TimelineAction::Rename(id) => {
                let document = self.workspace.document();
                if let Some(step) = document.step(id) {
                    let name = title(&self.tr, document, step);
                    self.naming_step = Some((id, name, true));
                }
            }
            TimelineAction::Select(id) => {
                if self.workspace.built.meshes.contains_key(&id) {
                    self.workspace.select(Some(id), false);
                } else {
                    self.workspace.select(None, false);
                }
                if !self.part_history.bodies.is_empty() {
                    self.part_history.clicked = Some(self.workspace.selection.clone());
                }
            }
            TimelineAction::Edit(id) => {
                let steps = &self.workspace.document().steps;
                let back = steps.iter().position(|s| s.id == id);
                let kept = self.settings.history_steps.max(1) as usize;
                if back.is_some_and(|i| i + kept < steps.len()) {
                    self.notices.push(self.tr.tr("timeline-older-slow"));
                }
                match self.workspace.document().step(id).map(|s| &s.operation) {
                    Some(Operation::Sketch { .. }) => self.edit_sketch(id),
                    Some(Operation::Part { .. }) => self.edit_part(id),
                    Some(Operation::Frame { .. }) => self.edit_frame(id),
                    Some(Operation::Blank { .. }) => self.edit_blank(id),
                    Some(Operation::Script { .. }) => self.edit_script(id),
                    Some(_) => self.open_step(id),
                    None => {}
                }
            }
            TimelineAction::Suppress(id, on) => {
                let text = if on {
                    self.tr.tr("timeline-suppress")
                } else {
                    self.tr.tr("timeline-unsuppress")
                };
                let label = text;
                self.workspace.change(&label, |d| d.set_suppressed(id, on));
            }
            TimelineAction::RollBack(to) => {
                let label = self.tr.tr("timeline-roll-back-here");
                self.workspace.change(&label, |d| d.roll_back_to(to));
            }
            TimelineAction::NewVariant(id) => self.create_variant(Some(id)),
            TimelineAction::CopyToVariant(id, to) => self.copy_step_to_variant(id, to),
            TimelineAction::Delete(id) => {
                let label = self.tr.tr("timeline-delete");
                self.workspace.change(&label, |d| d.delete_step(id));
                self.workspace.select(None, false);
                self.offer_undo(self.tr.tr("toast-step-deleted"));
            }
            TimelineAction::Move(id, onto) => {
                if id != onto {
                    let label = self.tr.tr("timeline-move");
                    self.workspace.change(&label, |d| d.move_step(id, onto));
                    self.offer_undo(self.tr.tr("toast-step-moved"));
                }
            }
        }
    }
}

/// A step's cost as its chip shows it: quiet when quick, coloured when the
/// step is one to look at.
fn cost_of(
    tr: &shapeit_i18n::Localizer,
    palette: &Palette,
    time: Duration,
) -> (String, egui::Color32) {
    let colour = if time >= SLOW_STEP {
        palette.danger
    } else if time >= NOTICEABLE_STEP {
        palette.warning
    } else {
        palette.text_muted
    };
    (duration_text(tr, time), colour)
}

/// One step: a rounded chip with the command's icon and its number.
#[allow(clippy::too_many_arguments)]
fn chip(
    ui: &mut egui::Ui,
    palette: &Palette,
    id: CommandId,
    number: usize,
    name: &str,
    lit: bool,
    faded: bool,
    failed: bool,
    cost: Option<(String, egui::Color32)>,
) -> egui::Response {
    let ink = if faded {
        palette.text_muted.gamma_multiply(0.6)
    } else {
        palette.text
    };
    // The icon and the step's name, cut short when long.
    let mut words = egui::text::LayoutJob::single_section(
        name.to_owned(),
        egui::TextFormat::simple(egui::FontId::proportional(11.0), ink),
    );
    words.wrap = egui::text::TextWrapping::truncate_at_width(130.0);
    let words = ui.painter().layout_job(words);
    let cost = cost.map(|(text, colour)| {
        ui.painter()
            .layout_no_wrap(text, egui::FontId::proportional(10.0), colour)
    });
    let extra = cost.as_ref().map_or(0.0, |c| c.size().x + 6.0);
    let size = egui::vec2(34.0 + words.size().x + extra, 30.0);
    let (rect, response) = ui.allocate_exact_size(size, egui::Sense::click_and_drag());
    response.widget_info(|| {
        egui::WidgetInfo::selected(egui::Role::Button, true, lit, format!("{number}. {name}"))
    });
    let p = ui.painter();
    let fill = if lit {
        palette.accent.gamma_multiply(0.25)
    } else if response.hovered() {
        palette.surface_raised
    } else {
        palette.surface_sunken
    };
    let edge = if lit { palette.accent } else { palette.border };
    p.rect_filled(rect, 6.0, fill);
    p.rect_stroke(
        rect,
        6.0,
        egui::Stroke::new(1.0, edge),
        egui::StrokeKind::Inside,
    );
    let icon = egui::Rect::from_min_size(rect.min + egui::vec2(4.0, 5.0), egui::vec2(20.0, 20.0));
    let accent = if faded {
        palette.accent.gamma_multiply(0.3)
    } else {
        palette.accent.gamma_multiply(0.6)
    };
    toolbar::paint(p, id, icon, ink, accent, fill);
    let after_words = rect.left() + 28.0 + words.size().x;
    p.galley(
        egui::pos2(rect.left() + 28.0, rect.center().y - words.size().y / 2.0),
        words,
        ink,
    );
    if let Some(cost) = cost {
        let at = egui::pos2(after_words + 6.0, rect.center().y - cost.size().y / 2.0);
        p.galley(at, cost, ink);
    }
    if faded {
        // A slash across a suppressed or rolled-back step.
        p.line_segment(
            [
                rect.left_bottom() + egui::vec2(6.0, -6.0),
                rect.right_top() + egui::vec2(-6.0, 6.0),
            ],
            egui::Stroke::new(1.0, palette.text_muted.gamma_multiply(0.5)),
        );
    }
    if failed {
        let dot = rect.right_top() + egui::vec2(-4.0, 4.0);
        p.circle_filled(dot, 4.5, palette.danger);
        p.circle_stroke(dot, 4.5, egui::Stroke::new(1.0, fill));
    }
    response
}

/// The rollback marker: a bar in the accent colour between two chips.
fn marker(ui: &mut egui::Ui, palette: &Palette, tip: &str) {
    let (rect, response) = ui.allocate_exact_size(egui::vec2(8.0, 30.0), egui::Sense::hover());
    let p = ui.painter();
    p.rect_filled(
        egui::Rect::from_center_size(rect.center(), egui::vec2(3.0, 30.0)),
        1.5,
        palette.warning,
    );
    p.circle_filled(
        rect.center_top() + egui::vec2(0.0, 3.0),
        3.5,
        palette.warning,
    );
    response.on_hover_text(tip);
}

impl ShapeItApp {
    /// Plan Д-35: the window "Why is it slow".
    pub(crate) fn slow_window(&mut self, ctx: &egui::Context) {
        if !self.slow_open {
            return;
        }
        let palette = self.palette(ctx);
        let document = self.workspace.document();
        let rows = shapeit_document::perf::report(
            document,
            &self.workspace.built.states,
            &self.workspace.built.faceted,
        );
        let total: Duration = rows.iter().map(|r| r.time).sum();
        let names: Vec<(CommandId, String)> = rows
            .iter()
            .map(|r| {
                let id = document
                    .step(r.step)
                    .map_or(CommandId::AddBox, |s| command_of(&s.operation));
                let name = shapeit_commands::find(id)
                    .map(|c| self.tr.tr(c.label_key))
                    .unwrap_or_default();
                (id, name)
            })
            .collect();
        let mut open = true;
        let mut pick = None;
        crate::modal::window(ctx, self.tr.tr("slow-title"), &mut open)
            .default_width(420.0)
            .resizable(true)
            .show(ctx, |ui| {
                ui.label(
                    RichText::new(
                        self.tr
                            .tr_args("slow-total", &[("time", &duration_text(&self.tr, total))]),
                    )
                    .strong(),
                );
                ui.label(
                    RichText::new(self.tr.tr("slow-local"))
                        .small()
                        .color(palette.text_muted),
                );
                ui.add_space(6.0);
                if rows.is_empty() {
                    ui.label(self.tr.tr("slow-empty"));
                    return;
                }
                egui::ScrollArea::vertical()
                    .max_height(360.0)
                    .show(ui, |ui| {
                        for (row, (id, name)) in rows.iter().zip(&names) {
                            let response = crate::sidebar::card(&palette)
                                .show(ui, |ui| {
                                    ui.set_width(ui.available_width());
                                    ui.horizontal(|ui| {
                                        let (icon, _) = ui.allocate_exact_size(
                                            egui::vec2(20.0, 20.0),
                                            egui::Sense::hover(),
                                        );
                                        toolbar::paint(
                                            ui.painter(),
                                            *id,
                                            icon,
                                            palette.text,
                                            palette.accent.gamma_multiply(0.6),
                                            palette.surface_raised,
                                        );
                                        ui.label(format!("{}. {name}", row.number));
                                        ui.with_layout(
                                            egui::Layout::right_to_left(egui::Align::Center),
                                            |ui| {
                                                ui.label(
                                                    RichText::new(format!(
                                                        "{} · {:.0}%",
                                                        duration_text(&self.tr, row.time),
                                                        row.share * 100.0
                                                    ))
                                                    .monospace()
                                                    .color(palette.text_muted),
                                                );
                                            },
                                        );
                                    });
                                    // The share as a bar.
                                    let (bar, _) = ui.allocate_exact_size(
                                        egui::vec2(ui.available_width(), 4.0),
                                        egui::Sense::hover(),
                                    );
                                    ui.painter().rect_filled(bar, 2.0, palette.surface_sunken);
                                    #[allow(clippy::cast_possible_truncation)]
                                    let width = bar.width() * row.share.clamp(0.0, 1.0) as f32;
                                    let tint = if row.share > 0.5 {
                                        palette.warning
                                    } else {
                                        palette.accent
                                    };
                                    ui.painter().rect_filled(
                                        egui::Rect::from_min_size(bar.min, egui::vec2(width, 4.0)),
                                        2.0,
                                        tint,
                                    );
                                    for hint in &row.hints {
                                        ui.label(
                                            RichText::new(format!(
                                                "• {}",
                                                self.tr.tr(hint.message_key())
                                            ))
                                            .small()
                                            .color(palette.text_muted),
                                        );
                                    }
                                })
                                .response
                                .interact(egui::Sense::click());
                            if response.clicked() {
                                pick = Some(row.step);
                            }
                            ui.add_space(4.0);
                        }
                    });
            });
        self.slow_open = open;
        if let Some(step) = pick {
            self.timeline_action(TimelineAction::Select(step));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use shapeit_document::{Document, Operation};

    #[test]
    fn the_history_is_of_the_part_picked() {
        let mut d = Document::new();
        let cube = Operation::Primitive {
            primitive: shapeit_core::Primitive::Box { size: [1.0; 3] },
            at: [0.0; 3],
        };
        let (a, b) = (d.push(cube.clone()), d.push(cube));
        let mut history = PartHistory::default();
        let is_body = |s| s == a || s == b;
        history.follow(&[], is_body, &d, 1);
        assert!(history.shown().is_none(), "nothing picked: all of it");
        history.follow(&[a], is_body, &d, 1);
        assert_eq!(history.shown().map(|s| s.contains(&b)), Some(false));
        // Asked for the whole, it stays so while the part stays picked.
        history.whole = true;
        history.follow(&[a], is_body, &d, 2);
        assert!(history.shown().is_none());
        history.follow(&[b], is_body, &d, 2);
        assert_eq!(history.shown().map(|s| s.contains(&a)), Some(false));
        // A step clicked in the panel does not change whose history it is.
        history.clicked = Some(vec![a]);
        history.follow(&[a], is_body, &d, 2);
        assert_eq!(history.shown().map(|s| s.contains(&b)), Some(true));
        history.follow(&[], is_body, &d, 2);
        assert!(history.shown().is_none());
    }
}
