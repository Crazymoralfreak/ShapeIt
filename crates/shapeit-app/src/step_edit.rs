//! The numbers of a history step, changed after it was made: every step
//! keeps its operation as data, so its distances, diameters and counts are
//! shown as fields and written back into the same step.

use eframe::egui;
use serde_json::Value;
use shapeit_document::{Operation, StepId};

use crate::ShapeItApp;

/// The step whose numbers are shown, and the selection it was opened with:
/// picking something else closes it.
pub(crate) struct Edited {
    pub step: StepId,
    pub selection: Vec<StepId>,
}

/// One number of an operation: the JSON pointer to it, the name of the
/// field, and the axis for a part of a vector.
struct Number {
    pointer: String,
    key: String,
    axis: Option<usize>,
}

/// What a number counts.
fn is_length(key: &str) -> bool {
    !matches!(
        key,
        "degrees" | "count" | "factor" | "rotation" | "angle" | "pitch"
    )
}

fn numbers(value: &Value, pointer: &str, hole: bool, out: &mut Vec<Number>) {
    let Value::Object(map) = value else {
        return;
    };
    for (key, child) in map {
        let pointer = format!("{pointer}/{key}");
        match child {
            Value::Number(_) if editable(key) => out.push(Number {
                pointer,
                key: key.clone(),
                axis: None,
            }),
            // Vectors that are a choice, not a name of a face or an edge.
            Value::Array(items)
                if items.len() == 3
                    && items.iter().all(Value::is_number)
                    && (matches!(key.as_str(), "offset" | "by") || (key == "at" && hole)) =>
            {
                for axis in 0..3 {
                    out.push(Number {
                        pointer: format!("{pointer}/{axis}"),
                        key: key.clone(),
                        axis: Some(axis),
                    });
                }
            }
            Value::Object(_) => numbers(child, &pointer, hole, out),
            _ => {}
        }
    }
}

fn editable(key: &str) -> bool {
    matches!(
        key,
        "distance"
            | "forward"
            | "backward"
            | "degrees"
            | "radius"
            | "thickness"
            | "height"
            | "width"
            | "diameter"
            | "depth"
            | "spacing"
            | "count"
            | "sill"
            | "pitch"
            | "overhang"
            | "riser"
            | "factor"
            | "rotation"
            | "wall"
            | "bend"
            | "turn"
            | "angle"
            | "offset"
    )
}

impl ShapeItApp {
    /// Opens the numbers of a step in the properties panel.
    pub(crate) fn open_step(&mut self, step: StepId) {
        if self.workspace.built.meshes.contains_key(&step) {
            self.workspace.select(Some(step), false);
        }
        self.edited = Some(Edited {
            step,
            selection: self.workspace.selection.clone(),
        });
    }

    /// Whether a step's numbers are on show; closes them when the pick moved.
    pub(crate) fn editing_step(&mut self) -> bool {
        let stays = self.edited.as_ref().is_some_and(|e| {
            e.selection == self.workspace.selection
                && self.workspace.parts.is_empty()
                && self.workspace.document().step(e.step).is_some()
        });
        if !stays {
            self.edited = None;
        }
        stays
    }

    fn number_name(&self, key: &str) -> String {
        let tr = &self.tr;
        match key {
            "distance" | "forward" | "backward" => tr.tr("step-distance"),
            "degrees" | "angle" | "rotation" => tr.tr("feature-degrees"),
            "radius" => tr.tr("prop-radius"),
            "thickness" | "wall" => tr.tr("step-thickness"),
            "height" => tr.tr("prop-height"),
            "width" => tr.tr("step-width"),
            "diameter" => tr.tr("feature-hole-diameter"),
            "depth" => tr.tr("feature-hole-depth"),
            "spacing" => tr.tr("step-spacing"),
            "count" => tr.tr("step-count"),
            "turn" => tr.tr("feature-pattern-turn"),
            "at" => tr.tr("feature-hole-centre"),
            "offset" | "by" => tr.tr("step-offset"),
            other => other.to_owned(),
        }
    }

    /// What a thread has besides its diameter. A length or a gap of zero is
    /// none: the whole face, and no play.
    fn thread_step_fields(&self, ui: &mut egui::Ui, value: &mut Value) -> bool {
        let Some(map) = value.as_object_mut() else {
            return false;
        };
        let units = self.workspace.document().units;
        let per = units.millimetres();
        let unit = crate::units::unit_name(&self.tr, units);
        let mut changed = false;
        let real = map.get("real") == Some(&Value::Bool(true));
        let mut length = |ui: &mut egui::Ui, key: &str, name: String| {
            let mut shown = map.get(key).and_then(Value::as_f64).unwrap_or(0.0) / per;
            ui.horizontal(|ui| {
                let label = ui.label(name);
                let drag = egui::DragValue::new(&mut shown)
                    .speed(0.1)
                    .range(0.0..=f64::MAX)
                    .update_while_editing(false)
                    .custom_parser(|text| shapeit_numbers::evaluate_plain(text).ok())
                    .suffix(format!(" {unit}"));
                if ui.add(drag).labelled_by(label.id).changed() {
                    if shown > 0.0 || key == "pitch" {
                        map.insert(key.to_owned(), Value::from(shown * per));
                    } else {
                        map.remove(key);
                    }
                    changed = true;
                }
            });
        };
        length(ui, "pitch", self.tr.tr("feature-thread-pitch"));
        length(ui, "length", self.tr.tr("step-thread-length"));
        if real {
            length(ui, "gap", self.tr.tr("feature-thread-gap"));
        }
        for (key, name) in [
            ("flip", "feature-thread-flip"),
            ("real", "feature-thread-real"),
        ] {
            let mut on = map.get(key) == Some(&Value::Bool(true));
            if ui.checkbox(&mut on, self.tr.tr(name)).changed() {
                map.insert(key.to_owned(), Value::Bool(on));
                // A gap is only of real turns.
                if key == "real" && !on {
                    map.remove("gap");
                }
                changed = true;
            }
        }
        changed
    }

    pub(crate) fn step_panel(&mut self, ui: &mut egui::Ui) {
        let Some(id) = self.edited.as_ref().map(|e| e.step) else {
            return;
        };
        let Some(operation) = self
            .workspace
            .document()
            .step(id)
            .map(|s| s.operation.clone())
        else {
            return;
        };
        let title = shapeit_commands::find(crate::timeline::command_of(&operation))
            .map(|c| self.tr.tr(c.label_key))
            .unwrap_or_default();
        ui.heading(title);
        let Ok(mut value) = serde_json::to_value(&operation) else {
            return;
        };
        let thread = matches!(operation, Operation::Thread { .. });
        let mut fields = Vec::new();
        let hole = matches!(operation, Operation::Hole { .. });
        numbers(&value, "", hole, &mut fields);
        // A thread's pitch is a length and its own field, below.
        fields.retain(|f| !(thread && f.key == "pitch"));
        if fields.is_empty() {
            ui.label(self.tr.tr("step-nothing-to-change"));
        }
        let units = self.workspace.document().units;
        let per = units.millimetres();
        let unit = crate::units::unit_name(&self.tr, units);
        let comma = self.tr.language() == shapeit_i18n::Language::Russian;
        let mut changed = false;
        egui::Grid::new("step-numbers")
            .num_columns(2)
            .show(ui, |ui| {
                for field in &fields {
                    let mut name = self.number_name(&field.key);
                    if let Some(axis) = field.axis {
                        name = format!("{name} {}", ["X", "Y", "Z"][axis.min(2)]);
                    }
                    let Some(slot) = value.pointer_mut(&field.pointer) else {
                        continue;
                    };
                    let whole = slot.is_u64();
                    let length = is_length(&field.key);
                    let scale = if length { per } else { 1.0 };
                    let mut shown = slot.as_f64().unwrap_or(0.0) / scale;
                    let label = ui.label(name);
                    let mut drag = egui::DragValue::new(&mut shown)
                        .speed(if whole { 0.05 } else { 0.5 })
                        // The value changes once, when the edit is done.
                        .update_while_editing(false)
                        .custom_formatter(move |v, _| {
                            let text = format!("{v:.3}");
                            let text = text.trim_end_matches('0').trim_end_matches('.');
                            if comma {
                                text.replace('.', ",")
                            } else {
                                text.to_owned()
                            }
                        })
                        .custom_parser(|text| shapeit_numbers::evaluate_plain(text).ok());
                    if length {
                        drag = drag.suffix(format!(" {unit}"));
                    }
                    let response = ui.add(drag).labelled_by(label.id);
                    if response.changed() {
                        *slot = if whole {
                            Value::from(shown.round().max(1.0) as u64)
                        } else {
                            Value::from(shown * scale)
                        };
                        changed = true;
                    }
                    ui.end_row();
                }
            });
        if thread {
            changed |= self.thread_step_fields(ui, &mut value);
        }
        if changed && !self.refuse_read_only() {
            match serde_json::from_value::<Operation>(value) {
                Ok(new) => {
                    let label = self.tr.tr("timeline-edit");
                    self.workspace.change(&label, |d| d.replace(id, new));
                }
                Err(e) => self.notices.push(e.to_string()),
            }
        }
        if ui.button(self.tr.tr("feature-done")).clicked() {
            self.edited = None;
        }
    }
}
