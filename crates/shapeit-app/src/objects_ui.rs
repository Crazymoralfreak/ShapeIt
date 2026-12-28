//! The "Objects" tree: bodies, sketches and construction geometry, in
//! groups. A row is picked by a click, renamed by a double click or F2,
//! carried into a group by dragging, and has the rest in its menu.

use std::collections::BTreeMap;

use eframe::egui::{self, RichText};
use shapeit_document::{Document, Operation, StepId};
use shapeit_i18n::Localizer;
use shapeit_ui_kit::Palette;

use crate::ShapeItApp;

#[derive(Default)]
pub struct ObjectsUi {
    /// The object last clicked: what F2 renames, and what Delete removes
    /// when it is not a body.
    pub focus: Option<StepId>,
    /// The name being typed, and whether the field has had the focus.
    rename: Option<(Renamed, String, bool)>,
    /// The bodies as the list showed them this frame, top to bottom: what a
    /// click with Shift takes a run of.
    listed: Vec<StepId>,
}

#[derive(Clone, Debug, PartialEq)]
enum Renamed {
    Object(StepId),
    Group(String),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kind {
    Body,
    Sketch,
    Plane,
    Axis,
}

enum Do {
    Pick(StepId, Kind, bool),
    /// Every body from the one clicked before to this one.
    Range(StepId),
    Rename(Renamed, String),
    Named(Renamed, String),
    Hidden(Vec<StepId>, bool),
    Frozen(Vec<StepId>, bool),
    Pinned(Vec<StepId>, bool),
    SeeThrough(Vec<StepId>, bool),
    Group(Vec<StepId>, String),
    Sketch(StepId),
    Delete(Vec<StepId>),
}

/// The name of an object: its own, or one in the interface's language.
pub fn name(tr: &Localizer, document: &Document, id: StepId) -> String {
    if let Some(look) = document.looks.get(&id)
        && !look.name.is_empty()
    {
        return look.name.clone();
    }
    match document
        .steps
        .iter()
        .find(|s| s.id == id)
        .map(|s| &s.operation)
    {
        Some(Operation::Sketch { .. } | Operation::SpaceSketch { .. }) => {
            let number = document
                .steps
                .iter()
                .filter(|s| {
                    matches!(
                        s.operation,
                        Operation::Sketch { .. } | Operation::SpaceSketch { .. }
                    )
                })
                .position(|s| s.id == id)
                .map_or(0, |n| n + 1);
            let number = number.to_string();
            // What was made of the sketch says what it is for.
            match made_of(document, id) {
                Some((step, body)) => tr.tr_args(
                    "sketch-used-name",
                    &[
                        ("body", &name(tr, document, body)),
                        ("what", &crate::timeline::title(tr, document, step)),
                        ("number", &number),
                    ],
                ),
                None => tr.tr_args("sketch-name", &[("number", &number)]),
            }
        }
        Some(Operation::Plane { .. }) => format!(
            "{} {}",
            tr.tr("datum-plane"),
            shapeit_document::datums::datum_id(id)
        ),
        Some(Operation::Axis { .. }) => format!(
            "{} {}",
            tr.tr("datum-axis"),
            shapeit_document::datums::datum_id(id)
        ),
        Some(Operation::Sweep { diameter, .. }) if *diameter > 0.0 => {
            format!("{} {}", tr.tr("cmd-tube"), id.0)
        }
        Some(Operation::Copy { .. } | Operation::Mirror { separate: true, .. }) => {
            copy_name(tr, document, id)
        }
        _ => tr.tr_args("object-name", &[("number", &id.0.to_string())]),
    }
}

/// A copy, mirrored or not, goes by the name of what it was copied from and
/// its own number. A copy that was given a name of its own starts a family
/// of its own.
fn copy_name(tr: &Localizer, document: &Document, id: StepId) -> String {
    let number = document.looks.get(&id).map_or(0, |look| look.copy).max(2);
    let base = name(tr, document, document.copy_root(id));
    // «Bolt (2)» copied is «Bolt (3)», not «Bolt (2) (2)».
    let base = base
        .strip_suffix(')')
        .and_then(|cut| cut.rsplit_once(" ("))
        .filter(|(_, n)| n.parse::<u32>().is_ok())
        .map_or(base.as_str(), |(head, _)| head);
    format!("{base} ({number})")
}

/// The first step made of sketch `id`, and the body it works on.
fn made_of(document: &Document, id: StepId) -> Option<(&shapeit_document::Step, StepId)> {
    use shapeit_document::features::Pattern;
    let at = document.steps.iter().position(|s| s.id == id)?;
    document.steps[at + 1..].iter().find_map(|step| {
        let body = match &step.operation {
            Operation::Extrude { sketch, target, .. }
            | Operation::Revolve { sketch, target, .. }
                if *sketch == id =>
            {
                target.unwrap_or(step.id)
            }
            Operation::Sweep {
                sketch,
                path,
                target,
                ..
            } if *sketch == id || *path == id => target.unwrap_or(step.id),
            Operation::Loft {
                sketch,
                sections,
                target,
                ..
            } if *sketch == id || sections.contains(&id) => target.unwrap_or(step.id),
            Operation::Pattern {
                body,
                pattern: Pattern::Path { path, .. },
            } if *path == id => *body,
            _ => return None,
        };
        // A body later joined into another goes by that one's name.
        let body = document
            .steps
            .iter()
            .fold(body, |body, s| match &s.operation {
                Operation::Boolean {
                    target,
                    tools,
                    keep_tools: false,
                    ..
                } if tools.contains(&body) => *target,
                _ => body,
            });
        Some((step, body))
    })
}

/// Whether a later step is built on `id`.
fn used_later(document: &Document, id: StepId) -> Option<StepId> {
    let at = document.steps.iter().position(|s| s.id == id)?;
    document.steps[at + 1..]
        .iter()
        .find(|s| {
            let Ok(value) = serde_json::to_value(&s.operation) else {
                return false;
            };
            refers(&value, id.0)
        })
        .map(|s| s.id)
}

fn refers(value: &serde_json::Value, id: u64) -> bool {
    match value {
        serde_json::Value::Object(fields) => fields.iter().any(|(key, v)| {
            let named = matches!(key.as_str(), "sketch" | "path" | "sections");
            named
                && (v.as_u64() == Some(id)
                    || v.as_array()
                        .is_some_and(|a| a.iter().any(|x| x.as_u64() == Some(id))))
                || refers(v, id)
        }),
        serde_json::Value::Array(items) => items.iter().any(|v| refers(v, id)),
        _ => false,
    }
}

fn heading_key(kind: Kind) -> &'static str {
    match kind {
        Kind::Body => "side-bodies",
        Kind::Sketch => "sketches-heading",
        Kind::Plane | Kind::Axis => "datums-heading",
    }
}

fn eye_key(hidden: bool) -> &'static str {
    if hidden { "body-show" } else { "body-hide" }
}

fn freeze_key(frozen: bool) -> &'static str {
    match frozen {
        true => "object-unfreeze",
        false => "object-freeze",
    }
}

fn pin_key(pinned: bool) -> &'static str {
    if pinned { "object-unpin" } else { "object-pin" }
}

/// A small picture of a row's kind.
fn kind_icon(ui: &mut egui::Ui, kind: Kind, ink: egui::Color32) {
    let (rect, _) = ui.allocate_exact_size(egui::vec2(14.0, 14.0), egui::Sense::hover());
    let painter = ui.painter_at(rect);
    let stroke = egui::Stroke::new(1.3, ink);
    let r = rect.shrink(1.5);
    let p = |x: f32, y: f32| r.min + egui::vec2(x * r.width(), y * r.height());
    let line = |points: &[(f32, f32)]| {
        painter.add(egui::Shape::line(
            points.iter().map(|&(x, y)| p(x, y)).collect(),
            stroke,
        ));
    };
    match kind {
        Kind::Body => {
            line(&[
                (0.5, 0.0),
                (1.0, 0.25),
                (1.0, 0.75),
                (0.5, 1.0),
                (0.0, 0.75),
                (0.0, 0.25),
                (0.5, 0.0),
            ]);
            line(&[(0.0, 0.25), (0.5, 0.5), (1.0, 0.25)]);
            line(&[(0.5, 0.5), (0.5, 1.0)]);
        }
        Kind::Sketch => line(&[
            (0.0, 1.0),
            (0.1, 0.65),
            (0.75, 0.0),
            (1.0, 0.25),
            (0.35, 0.9),
            (0.0, 1.0),
        ]),
        Kind::Plane => line(&[
            (0.0, 0.85),
            (0.3, 0.15),
            (1.0, 0.15),
            (0.7, 0.85),
            (0.0, 0.85),
        ]),
        Kind::Axis => line(&[(0.05, 0.95), (0.95, 0.05)]),
    }
}

/// A flag of a row: a lock for fixed in place, a flake for frozen.
fn flag(ui: &mut egui::Ui, frozen: bool, ink: egui::Color32, tip: &str) {
    let (rect, response) = ui.allocate_exact_size(egui::vec2(12.0, 14.0), egui::Sense::hover());
    let painter = ui.painter_at(rect);
    let stroke = egui::Stroke::new(1.2, ink);
    let c = rect.center();
    if frozen {
        for k in 0..3 {
            let arm = egui::Vec2::angled(std::f32::consts::PI * k as f32 / 3.0) * 5.0;
            painter.line_segment([c - arm, c + arm], stroke);
        }
    } else {
        painter.rect_filled(
            egui::Rect::from_center_size(c + egui::vec2(0.0, 2.0), egui::vec2(9.0, 7.0)),
            1.5,
            ink,
        );
        painter.circle_stroke(c - egui::vec2(0.0, 2.0), 3.0, stroke);
    }
    response.on_hover_text(tip);
}

impl ShapeItApp {
    pub(crate) fn object_name(&self, id: StepId) -> String {
        name(&self.tr, self.workspace.document(), id)
    }

    fn object_rows(&self) -> Vec<(StepId, Kind)> {
        let document = self.workspace.document();
        let mut rows: Vec<(StepId, Kind)> = self
            .workspace
            .built
            .meshes
            .keys()
            .map(|id| (*id, Kind::Body))
            .collect();
        rows.extend(
            document
                .steps
                .iter()
                .filter(|s| {
                    matches!(
                        s.operation,
                        Operation::Sketch { .. } | Operation::SpaceSketch { .. }
                    )
                })
                .map(|s| (s.id, Kind::Sketch)),
        );
        rows.extend(
            shapeit_document::datums::live(document)
                .into_iter()
                .map(|(id, op)| {
                    let kind = if matches!(op, Operation::Plane { .. }) {
                        Kind::Plane
                    } else {
                        Kind::Axis
                    };
                    (id, kind)
                }),
        );
        rows
    }

    /// Starts renaming the object last picked (F2).
    pub(crate) fn rename_picked(&mut self) {
        let id = self
            .workspace
            .selection
            .last()
            .copied()
            .or(self.objects_ui.focus);
        if let Some(id) = id {
            let name = self.object_name(id);
            self.objects_ui.rename = Some((Renamed::Object(id), name, false));
        }
    }

    pub(crate) fn objects_tree(&mut self, ui: &mut egui::Ui, palette: &Palette) {
        let rows = self.object_rows();
        if rows.is_empty() {
            ui.label(RichText::new(self.tr.tr("bodies-empty")).color(palette.text_muted));
        }
        self.objects_ui.listed.clear();
        let mut wanted = Vec::new();
        let mut groups: BTreeMap<String, Vec<(StepId, Kind)>> = BTreeMap::new();
        let mut loose = Vec::new();
        for (id, kind) in rows {
            let folder = self
                .workspace
                .document()
                .looks
                .get(&id)
                .map(|l| l.folder.clone())
                .unwrap_or_default();
            if folder.is_empty() {
                loose.push((id, kind));
            } else {
                groups.entry(folder).or_default().push((id, kind));
            }
        }
        for (group, members) in &groups {
            self.group_rows(ui, palette, group, members, &mut wanted);
        }
        // Dropping among the loose rows takes an object out of its group.
        let loose_rows = ui.scope(|ui| {
            ui.set_width(ui.available_width());
            for heading in [Kind::Body, Kind::Sketch, Kind::Plane] {
                let mut of_kind = loose
                    .iter()
                    .filter(|(_, k)| *k == heading || (heading == Kind::Plane && *k == Kind::Axis))
                    .peekable();
                if of_kind.peek().is_none() {
                    continue;
                }
                ui.add_space(4.0);
                // A click on the title folds the whole kind away: sixty
                // sketches push the bodies out of sight.
                let title = RichText::new(self.tr.tr(heading_key(heading)))
                    .small()
                    .strong()
                    .color(palette.text_muted);
                egui::CollapsingHeader::new(title)
                    .id_salt(("kind", heading_key(heading)))
                    .default_open(true)
                    .show(ui, |ui| {
                        for &(id, kind) in of_kind {
                            self.object_row(ui, palette, id, kind, &mut wanted);
                        }
                    });
            }
        });
        if let Some(id) = loose_rows.response.dnd_release_payload::<StepId>() {
            wanted.push(Do::Group(vec![*id], String::new()));
        }
        for action in wanted {
            self.object_action(action);
        }
    }

    fn group_rows(
        &mut self,
        ui: &mut egui::Ui,
        palette: &Palette,
        group: &str,
        members: &[(StepId, Kind)],
        wanted: &mut Vec<Do>,
    ) {
        let ids: Vec<StepId> = members.iter().map(|m| m.0).collect();
        if matches!(&self.objects_ui.rename, Some((Renamed::Group(g), ..)) if g == group) {
            self.rename_field(ui, wanted);
        }
        let rows = ui.scope(|ui| {
            ui.set_width(ui.available_width());
            let header = egui::CollapsingHeader::new(RichText::new(group).strong())
                .id_salt(("group", group))
                .default_open(true)
                .show(ui, |ui| {
                    for &(id, kind) in members {
                        self.object_row(ui, palette, id, kind, wanted);
                    }
                });
            header.header_response.context_menu(|ui| {
                if ui.button(self.tr.tr("body-rename")).clicked() {
                    wanted.push(Do::Rename(
                        Renamed::Group(group.to_owned()),
                        group.to_owned(),
                    ));
                    ui.close();
                }
                if ui.button(self.tr.tr("group-hide")).clicked() {
                    wanted.push(Do::Hidden(ids.clone(), true));
                    ui.close();
                }
                if ui.button(self.tr.tr("group-show")).clicked() {
                    wanted.push(Do::Hidden(ids.clone(), false));
                    ui.close();
                }
                if ui.button(self.tr.tr("group-dissolve")).clicked() {
                    wanted.push(Do::Group(ids.clone(), String::new()));
                    ui.close();
                }
            });
        });
        if let Some(id) = rows.response.dnd_release_payload::<StepId>() {
            wanted.push(Do::Group(vec![*id], group.to_owned()));
        }
    }

    fn rename_field(&mut self, ui: &mut egui::Ui, wanted: &mut Vec<Do>) {
        let label = self.tr.tr("body-rename");
        let Some((what, text, focused)) = &mut self.objects_ui.rename else {
            return;
        };
        let mut shown = egui::TextEdit::singleline(text)
            .desired_width(f32::INFINITY)
            .show(ui);
        let field = shown.response.response.clone();
        field.widget_info(|| egui::WidgetInfo::labeled(egui::Role::TextInput, true, &label));
        if !*focused {
            field.request_focus();
            // What is typed takes the old name's place.
            let all = egui::text::CCursorRange::select_all(&shown.galley);
            shown.state.cursor.set_char_range(Some(all));
            shown.state.store(ui.ctx(), field.id);
            *focused = true;
            return;
        }
        if ui.input(|i| i.key_pressed(egui::Key::Escape)) {
            self.objects_ui.rename = None;
        } else if field.lost_focus() {
            wanted.push(Do::Named(what.clone(), text.trim().to_owned()));
            self.objects_ui.rename = None;
        }
    }

    /// Adds every body listed between the one picked last and `id`.
    fn pick_run(&mut self, id: StepId) {
        let listed = &self.objects_ui.listed;
        let place = |body: &StepId| listed.iter().position(|b| b == body);
        let from = self
            .objects_ui
            .focus
            .filter(|b| self.workspace.selection.contains(b))
            .or_else(|| self.workspace.selection.last().copied());
        let run: Vec<StepId> = match (from.and_then(|b| place(&b)), place(&id)) {
            (Some(a), Some(b)) if a <= b => listed[a..=b].to_vec(),
            (Some(a), Some(b)) => listed[b..=a].iter().rev().copied().collect(),
            _ => {
                self.objects_ui.focus = Some(id);
                vec![id]
            }
        };
        for body in run {
            if !self.workspace.selection.contains(&body) {
                self.workspace.select(Some(body), true);
            }
        }
    }

    fn object_row(
        &mut self,
        ui: &mut egui::Ui,
        palette: &Palette,
        id: StepId,
        kind: Kind,
        wanted: &mut Vec<Do>,
    ) {
        if matches!(&self.objects_ui.rename, Some((Renamed::Object(o), ..)) if *o == id) {
            self.rename_field(ui, wanted);
            return;
        }
        let name = self.object_name(id);
        let look = self.workspace.document().looks.get(&id);
        let hidden = look.is_some_and(|l| l.hidden);
        let frozen = look.is_some_and(|l| l.frozen);
        let pinned = look.is_some_and(|l| l.pinned);
        let clear = look.is_some_and(|l| l.see_through);
        let grouped = look.is_some_and(|l| !l.folder.is_empty());
        let selected = match kind {
            Kind::Body => self.workspace.selection.contains(&id),
            Kind::Sketch => {
                self.sketch.as_ref().is_some_and(|m| m.step == id)
                    || self.objects_ui.focus == Some(id)
            }
            Kind::Plane | Kind::Axis => self.objects_ui.focus == Some(id),
        };
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 4.0;
            // Sketches are not drawn in the view, so they have no eye.
            if kind == Kind::Sketch {
                ui.add_space(22.0);
            } else {
                let tip = self.tr.tr(eye_key(hidden));
                let eye = if hidden {
                    crate::icons::Icon::EyeOff
                } else {
                    crate::icons::Icon::Eye
                };
                let button = crate::icons::button(ui, eye, &tip);
                let spoken = format!("{tip}: {name}");
                button.widget_info(|| {
                    egui::WidgetInfo::labeled(egui::Role::Button, true, spoken.clone())
                });
                if button.clicked() {
                    wanted.push(Do::Hidden(vec![id], !hidden));
                }
            }
            kind_icon(
                ui,
                kind,
                if hidden {
                    palette.text_muted
                } else {
                    palette.text
                },
            );
            let mut text = RichText::new(&name);
            if hidden {
                text = text.color(palette.text_muted);
            }
            // A long name is cut: it must not push the panel wider and the
            // drawing tools along with it. The row is picked anywhere along
            // its width, not on the letters alone.
            let marks = f32::from(u8::from(frozen) + u8::from(pinned)) * 20.0;
            let width = (ui.available_width() - marks).max(0.0);
            let row = egui::Button::selectable(selected, text)
                .right_text("")
                .truncate()
                .min_size(egui::vec2(width, 0.0))
                .sense(egui::Sense::click_and_drag());
            let response = ui.add(row);
            // The space that widens the row is not part of its name.
            response.widget_info(|| {
                egui::WidgetInfo::selected(egui::Role::Button, true, selected, &name)
            });
            response.dnd_set_drag_payload(id);
            if kind == Kind::Body {
                self.objects_ui.listed.push(id);
            }
            if response.double_clicked() {
                // A sketch was opened by the first click of the two; it is
                // renamed from its menu.
                if kind != Kind::Sketch {
                    wanted.push(Do::Rename(Renamed::Object(id), name.clone()));
                }
            } else if response.clicked() {
                let held = crate::keys::clicked_with(ui);
                wanted.push(if held.shift && kind == Kind::Body {
                    Do::Range(id)
                } else {
                    Do::Pick(id, kind, held.shift || held.command)
                });
            }
            // The menu acts on the whole selection when the row is in it.
            let those = if kind == Kind::Body && self.workspace.selection.contains(&id) {
                self.workspace.selection.clone()
            } else {
                vec![id]
            };
            response.context_menu(|ui| {
                let tr = &self.tr;
                let group = self.new_group_name();
                let mut item = |ui: &mut egui::Ui, text: String, action: Do| {
                    if ui.button(text).clicked() {
                        wanted.push(action);
                        ui.close();
                    }
                };
                item(
                    ui,
                    tr.tr("body-rename"),
                    Do::Rename(Renamed::Object(id), name.clone()),
                );
                match kind {
                    Kind::Sketch => item(ui, tr.tr("object-edit-sketch"), Do::Sketch(id)),
                    Kind::Plane => item(ui, tr.tr("datum-sketch"), Do::Sketch(id)),
                    Kind::Body | Kind::Axis => {}
                }
                if kind != Kind::Sketch {
                    item(
                        ui,
                        tr.tr(eye_key(hidden)),
                        Do::Hidden(those.clone(), !hidden),
                    );
                }
                if kind == Kind::Body {
                    let freeze = Do::Frozen(those.clone(), !frozen);
                    item(ui, tr.tr(freeze_key(frozen)), freeze);
                    let pin = Do::Pinned(those.clone(), !pinned);
                    item(ui, tr.tr(pin_key(pinned)), pin);
                    let text = if clear {
                        tr.tr("object-solid")
                    } else {
                        tr.tr("object-clear")
                    };
                    item(ui, text, Do::SeeThrough(those.clone(), !clear));
                }
                item(ui, tr.tr("object-group"), Do::Group(those.clone(), group));
                if grouped {
                    let out = Do::Group(those.clone(), String::new());
                    item(ui, tr.tr("object-ungroup"), out);
                }
                ui.separator();
                item(ui, tr.tr("cmd-delete"), Do::Delete(those.clone()));
            });
            if frozen {
                flag(ui, true, palette.text_muted, &self.tr.tr("object-frozen"));
            }
            if pinned {
                flag(ui, false, palette.text_muted, &self.tr.tr("object-pinned"));
            }
        });
    }

    fn new_group_name(&self) -> String {
        let taken: Vec<&str> = self
            .workspace
            .document()
            .looks
            .values()
            .map(|l| l.folder.as_str())
            .collect();
        (1..)
            .map(|n| self.tr.tr_args("group-name", &[("number", &n.to_string())]))
            .find(|name| !taken.contains(&name.as_str()))
            .unwrap_or_default()
    }

    fn object_action(&mut self, action: Do) {
        match action {
            Do::Range(id) => self.pick_run(id),
            Do::Pick(id, kind, add) => {
                self.objects_ui.focus = Some(id);
                match kind {
                    Kind::Body => self.workspace.select(Some(id), add),
                    Kind::Sketch => {
                        self.workspace.select(None, false);
                        self.edit_sketch(id);
                    }
                    Kind::Plane | Kind::Axis => self.workspace.select(None, false),
                }
            }
            Do::Rename(what, name) => self.objects_ui.rename = Some((what, name, false)),
            Do::Named(what, name) => self.apply_name(what, &name),
            Do::Hidden(ids, on) => {
                // Showing and hiding is not a step of the history.
                for id in ids {
                    self.workspace.editor.look_mut(id).hidden = on;
                }
            }
            Do::Frozen(ids, on) => {
                for &id in &ids {
                    self.workspace.editor.look_mut(id).frozen = on;
                }
                // What is frozen is not left picked in the view.
                self.workspace
                    .parts
                    .retain(|(b, _)| !(on && ids.contains(b)));
            }
            Do::SeeThrough(ids, on) => {
                for id in ids {
                    self.workspace.editor.look_mut(id).see_through = on;
                }
            }
            Do::Pinned(ids, on) => {
                for id in ids {
                    self.workspace.editor.look_mut(id).pinned = on;
                }
            }
            Do::Group(ids, folder) => {
                if self.refuse_read_only() {
                    return;
                }
                let label = self.tr.tr("object-group");
                self.workspace.change(&label, |d| {
                    for id in ids {
                        d.look_mut(id).folder = folder.clone();
                    }
                });
            }
            Do::Sketch(id) => {
                let plane = self
                    .workspace
                    .document()
                    .steps
                    .iter()
                    .any(|s| s.id == id && matches!(s.operation, Operation::Plane { .. }));
                if plane {
                    self.start_sketch_on(Some(shapeit_document::datums::datum_id(id)));
                } else {
                    self.edit_sketch(id);
                }
            }
            Do::Delete(ids) => self.delete_objects(ids),
        }
    }

    fn apply_name(&mut self, what: Renamed, name: &str) {
        if self.refuse_read_only() {
            return;
        }
        let label = self.tr.tr("body-rename");
        match what {
            Renamed::Object(id) => {
                if name != self.object_name(id) {
                    self.workspace
                        .change(&label, |d| d.look_mut(id).name = name.to_owned());
                }
            }
            Renamed::Group(old) => {
                if !name.is_empty() && name != old {
                    self.workspace.change(&label, |d| {
                        for look in d.looks.values_mut() {
                            if look.folder == old {
                                look.folder = name.to_owned();
                            }
                        }
                    });
                }
            }
        }
    }

    /// Removes objects of any kind: bodies and construction geometry by a
    /// step of the history, a sketch by taking its step out.
    pub(crate) fn delete_objects(&mut self, ids: Vec<StepId>) {
        if ids.is_empty() || self.refuse_read_only() {
            return;
        }
        if ids.iter().any(|id| self.is_frozen(*id)) {
            self.notices.push(self.tr.tr("object-is-frozen"));
            return;
        }
        let rows: BTreeMap<StepId, Kind> = self.object_rows().into_iter().collect();
        let (sketches, others): (Vec<StepId>, Vec<StepId>) = ids
            .into_iter()
            .partition(|id| rows.get(id) == Some(&Kind::Sketch));
        for id in &sketches {
            if let Some(user) = used_later(self.workspace.document(), *id) {
                let text = self.tr.tr_args(
                    "object-sketch-used",
                    &[
                        ("name", &self.object_name(*id)),
                        ("step", &user.0.to_string()),
                    ],
                );
                self.notices.push(text);
                return;
            }
        }
        let label = self.tr.tr("cmd-delete");
        if !sketches.is_empty() {
            if self
                .sketch
                .as_ref()
                .is_some_and(|m| sketches.contains(&m.step))
            {
                self.sketch_cancel();
            }
            self.workspace.change(&label, |d| {
                for id in &sketches {
                    d.delete_step(*id);
                }
            });
        }
        if !others.is_empty() {
            self.workspace
                .change(&label, |d| d.push(Operation::Delete { bodies: others }));
        }
        self.objects_ui.focus = None;
        self.workspace.select(None, false);
        self.offer_undo(self.tr.tr("toast-deleted"));
    }

    pub(crate) fn is_frozen(&self, id: StepId) -> bool {
        self.workspace
            .document()
            .looks
            .get(&id)
            .is_some_and(|l| l.frozen)
    }
}

impl ObjectsUi {
    /// Whether a name is being typed.
    #[cfg(test)]
    pub(crate) fn renaming(&self) -> bool {
        self.rename.is_some()
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use serde_json::json;
    use shapeit_document::commands::{apply, command};

    use super::*;

    #[test]
    fn a_mirrored_copy_is_named_after_its_original() {
        let mut d = Document::new();
        let step = |d: &mut Document, name: &str, args: serde_json::Value| {
            let c = command(d, name, &args).unwrap();
            apply(d, c)
        };
        let bolt = step(
            &mut d,
            "part.bolt_socket",
            json!({"size": "M6", "length": 20}),
        );
        let body = shapeit_document::commands::body_id(bolt);
        let mirrored = step(
            &mut d,
            "model.mirror",
            json!({"body": body, "normal": [0, 1, 0], "separate": true}),
        );
        let copy = step(
            &mut d,
            "model.copy",
            json!({"body": shapeit_document::commands::body_id(mirrored), "offset": [80, 0, 0]}),
        );
        let tr = Localizer::new(shapeit_i18n::Language::Russian);
        let base = name(&tr, &d, bolt);
        assert_eq!(name(&tr, &d, mirrored), format!("{base} (2)"));
        assert_eq!(name(&tr, &d, copy), format!("{base} (3)"));
        // A copy given its own name takes no number from the old family.
        d.looks.entry(copy).or_default().name = "Spare".into();
        let next = step(
            &mut d,
            "model.copy",
            json!({"body": body, "offset": [120, 0, 0]}),
        );
        assert_eq!(name(&tr, &d, next), format!("{base} (3)"));
        d.steps.retain(|s| s.id != next);
        d.looks.remove(&next);
        d.looks.entry(copy).or_default().name.clear();
        // A copy given its own name starts a family of its own.
        d.looks.entry(mirrored).or_default().name = "Left".into();
        let left = step(
            &mut d,
            "model.copy",
            json!({"body": shapeit_document::commands::body_id(mirrored), "offset": [160, 0, 0]}),
        );
        assert_eq!(name(&tr, &d, copy), "Left (3)");
        assert_eq!(name(&tr, &d, left), "Left (4)");
        // Deleting another copy leaves the numbers alone.
        d.steps.retain(|s| s.id != mirrored && s.id != copy);
        let another = step(
            &mut d,
            "model.copy",
            json!({"body": body, "offset": [240, 0, 0]}),
        );
        assert_eq!(name(&tr, &d, another), format!("{base} (2)"));
    }
}
