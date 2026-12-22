//! The card of an extrusion or revolution while it is being set: the
//! result is in the model at once, every change of a value replaces the
//! same step, Done keeps it as one undo step and Cancel takes it back.

use eframe::egui;
use serde_json::{Value, json};
use shapeit_document::StepId;
use shapeit_document::features::Combine;
use shapeit_i18n::Localizer;
use shapeit_ui_kit::Palette;

/// What the card asks the window to do.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CardAction {
    /// A value changed: run the command again in place of the step.
    Changed,
    Apply,
    Cancel,
}

pub struct FeatureCard {
    pub revolve: bool,
    pub sketch: StepId,
    /// The step the card made; `None` until the first value works.
    pub step: Option<StepId>,
    pub regions: Vec<[f64; 2]>,
    pub distance: String,
    pub symmetric: bool,
    pub combine: Combine,
    /// `x`, `y` or the id of a sketch line.
    pub axis: String,
    pub degrees: String,
    /// Why the values give no body.
    pub error: Option<String>,
}

const COMBINES: [Combine; 5] = [
    Combine::Auto,
    Combine::New,
    Combine::Join,
    Combine::Cut,
    Combine::Intersect,
];

fn combine_name(tr: &Localizer, combine: Combine) -> String {
    match combine {
        Combine::Auto => tr.tr("feature-combine-auto"),
        Combine::New => tr.tr("feature-combine-new"),
        Combine::Join => tr.tr("feature-combine-join"),
        Combine::Cut => tr.tr("feature-combine-cut"),
        Combine::Intersect => tr.tr("feature-combine-intersect"),
    }
}

impl FeatureCard {
    pub fn new(
        revolve: bool,
        sketch: StepId,
        regions: Vec<[f64; 2]>,
        axis: Option<String>,
    ) -> Self {
        Self {
            revolve,
            sketch,
            step: None,
            regions,
            distance: "10".into(),
            symmetric: false,
            combine: Combine::Auto,
            axis: axis.unwrap_or_else(|| "y".into()),
            degrees: "360".into(),
            error: None,
        }
    }

    /// The document command the card's values make.
    pub fn command(&self) -> (&'static str, Value) {
        let combine = match self.combine {
            Combine::Auto => "auto",
            Combine::New => "new",
            Combine::Join => "join",
            Combine::Cut => "cut",
            Combine::Intersect => "intersect",
        };
        let sketch = format!("s{}", self.sketch.0);
        let mut args = json!({ "sketch": sketch, "combine": combine });
        if !self.regions.is_empty() {
            args["regions"] = json!(self.regions);
        }
        if self.revolve {
            args["axis"] = json!(self.axis);
            args["degrees"] = json!(self.degrees.trim());
            ("model.revolve", args)
        } else {
            args["distance"] = json!(self.distance.trim());
            if self.symmetric {
                args["direction"] = json!("symmetric");
            }
            ("model.extrude", args)
        }
    }

    /// The card at the top left of the view. `lines` are the sketch's
    /// lines a revolution can turn about.
    pub fn show(
        &mut self,
        ctx: &egui::Context,
        rect: egui::Rect,
        palette: &Palette,
        tr: &Localizer,
        lines: &[String],
    ) -> Option<CardAction> {
        let mut action = None;
        egui::Area::new(egui::Id::unique("feature-card"))
            .fixed_pos(rect.left_top() + egui::vec2(12.0, 8.0))
            .order(egui::Order::Foreground)
            .show(ctx, |ui| {
                egui::Frame::popup(ui.style())
                    .fill(palette.surface_raised)
                    .show(ui, |ui| {
                        ui.set_max_width(280.0);
                        ui.heading(tr.tr(if self.revolve {
                            "cmd-revolve"
                        } else {
                            "cmd-extrude"
                        }));
                        let changed = if self.revolve {
                            self.revolve_fields(ui, tr, lines)
                        } else {
                            self.extrude_fields(ui, tr)
                        };
                        if changed {
                            action = Some(CardAction::Changed);
                        }
                        let label = ui.label(tr.tr("feature-combine"));
                        let before = self.combine;
                        egui::ComboBox::from_id_salt("feature-combine")
                            .selected_text(combine_name(tr, self.combine))
                            .show_ui(ui, |ui| {
                                for combine in COMBINES {
                                    let name = combine_name(tr, combine);
                                    ui.selectable_value(&mut self.combine, combine, name);
                                }
                            })
                            .response
                            .labelled_by(label.id);
                        if self.combine != before {
                            action = Some(CardAction::Changed);
                        }
                        if let Some(error) = &self.error {
                            ui.colored_label(ui.visuals().warn_fg_color, error);
                        }
                        ui.horizontal(|ui| {
                            let done = ui.add_enabled(
                                self.step.is_some() && self.error.is_none(),
                                egui::Button::new(tr.tr("feature-done")),
                            );
                            if done.clicked() {
                                action = Some(CardAction::Apply);
                            }
                            if ui.button(tr.tr("feature-cancel")).clicked() {
                                action = Some(CardAction::Cancel);
                            }
                        });
                    });
            });
        if action.is_none()
            && self.step.is_some()
            && self.error.is_none()
            && ctx.input(|i| i.key_pressed(egui::Key::Enter))
        {
            action = Some(CardAction::Apply);
        }
        action
    }

    fn number_field(ui: &mut egui::Ui, label: &str, text: &mut String) -> bool {
        let label = ui.label(label);
        let before = text.clone();
        ui.add(egui::TextEdit::singleline(text).desired_width(120.0))
            .labelled_by(label.id);
        *text != before && shapeit_numbers::evaluate_plain(text).is_ok()
    }

    fn extrude_fields(&mut self, ui: &mut egui::Ui, tr: &Localizer) -> bool {
        let mut changed = Self::number_field(ui, &tr.tr("feature-distance"), &mut self.distance);
        if ui
            .checkbox(&mut self.symmetric, tr.tr("feature-symmetric"))
            .changed()
        {
            changed = true;
        }
        changed
    }

    fn revolve_fields(&mut self, ui: &mut egui::Ui, tr: &Localizer, lines: &[String]) -> bool {
        let label = ui.label(tr.tr("feature-axis"));
        let before = self.axis.clone();
        let name = |axis: &str| match axis {
            "x" => tr.tr("feature-axis-x"),
            "y" => tr.tr("feature-axis-y"),
            line => tr.tr_args("feature-axis-line", &[("line", line)]),
        };
        egui::ComboBox::from_id_salt("feature-axis")
            .selected_text(name(&self.axis))
            .show_ui(ui, |ui| {
                for axis in ["x", "y"]
                    .into_iter()
                    .map(str::to_owned)
                    .chain(lines.iter().cloned())
                {
                    let text = name(&axis);
                    ui.selectable_value(&mut self.axis, axis, text);
                }
            })
            .response
            .labelled_by(label.id);
        let turned = Self::number_field(ui, &tr.tr("feature-degrees"), &mut self.degrees);
        turned || self.axis != before
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn values_become_the_command() {
        let mut card = FeatureCard::new(false, StepId(2), vec![[1.0, 2.0]], None);
        card.distance = "12,5".into();
        card.symmetric = true;
        card.combine = Combine::Cut;
        let (name, args) = card.command();
        assert_eq!(name, "model.extrude");
        assert_eq!(
            args,
            json!({"sketch": "s2", "combine": "cut", "regions": [[1.0, 2.0]],
                   "distance": "12,5", "direction": "symmetric"})
        );
        let card = FeatureCard::new(true, StepId(1), vec![], Some("c4".into()));
        let (name, args) = card.command();
        assert_eq!(name, "model.revolve");
        assert_eq!(args["axis"], "c4");
        assert_eq!(args["degrees"], "360");
        assert!(args.get("regions").is_none());
    }
}
