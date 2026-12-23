//! The building card (plan phase 14): walls, doors, windows, floors, roofs
//! and stairs as history steps, a floor plan on the drawing and IFC export.

use std::path::Path;

use eframe::egui;
use egui::RichText;
use serde_json::{Value, json};
use shapeit_core::building::flight;
use shapeit_document::bim::{PLAN_CUT, ifc_building, storeys};
use shapeit_document::commands::{Part, body_id};
use shapeit_document::model::{Operation, StepId};
use shapeit_ui_kit::Palette;

use crate::ShapeItApp;
use crate::assembly_ui::read_points;
use crate::show_ui::{caption, card, title};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum Element {
    #[default]
    Wall,
    Door,
    Window,
    Floor,
    Roof,
    Stairs,
}

impl Element {
    const ALL: [Element; 6] = [
        Element::Wall,
        Element::Door,
        Element::Window,
        Element::Floor,
        Element::Roof,
        Element::Stairs,
    ];
}

fn element_key(element: Element) -> &'static str {
    match element {
        Element::Wall => "building-wall",
        Element::Door => "building-door",
        Element::Window => "building-window",
        Element::Floor => "building-floor",
        Element::Roof => "building-roof",
        Element::Stairs => "building-stairs",
    }
}

pub(crate) struct BuildingUi {
    pub(crate) open: bool,
    pub(crate) element: Element,
    /// The floor new elements stand on, mm.
    pub(crate) level: f64,
    pub(crate) from: [f64; 2],
    pub(crate) to: [f64; 2],
    pub(crate) wall_height: f64,
    pub(crate) wall_thickness: f64,
    pub(crate) wall: Option<StepId>,
    pub(crate) offset: f64,
    pub(crate) door: [f64; 2],
    pub(crate) window: [f64; 3],
    pub(crate) outline: String,
    pub(crate) slab: f64,
    pub(crate) pitch: f64,
    pub(crate) overhang: f64,
    pub(crate) stair_width: f64,
    pub(crate) riser: f64,
    /// Which floor the plan shows, counted from 0.
    pub(crate) plan: usize,
}

impl Default for BuildingUi {
    fn default() -> Self {
        BuildingUi {
            open: false,
            element: Element::Wall,
            level: 0.0,
            from: [0.0, 0.0],
            to: [4000.0, 0.0],
            wall_height: 2700.0,
            wall_thickness: 200.0,
            wall: None,
            offset: 500.0,
            door: [900.0, 2100.0],
            window: [1200.0, 1400.0, 900.0],
            outline: "0 0 0; 4000 0 0; 4000 3000 0; 0 3000 0".to_owned(),
            slab: 200.0,
            pitch: 30.0,
            overhang: 300.0,
            stair_width: 1000.0,
            riser: 180.0,
            plan: 0,
        }
    }
}

enum Ask {
    Add,
    Plan,
    Ifc,
}

/// A number with its name, the name also naming the field for screen
/// readers and tests.
fn number(ui: &mut egui::Ui, name: String, value: &mut f64, range: std::ops::RangeInclusive<f64>) {
    ui.horizontal(|ui| {
        let label = ui.label(name).id;
        ui.add(egui::DragValue::new(value).range(range).speed(10.0))
            .labelled_by(label);
    });
}

fn point(ui: &mut egui::Ui, name: String, value: &mut [f64; 2]) {
    ui.horizontal(|ui| {
        let label = ui.label(name).id;
        for v in value {
            ui.add(egui::DragValue::new(v).speed(10.0))
                .labelled_by(label);
        }
    });
}

impl ShapeItApp {
    /// The walls of the model, as the card lists them.
    fn walls(&self) -> Vec<(StepId, String)> {
        let document = self.workspace.document();
        document
            .steps
            .iter()
            .filter(|s| !s.suppressed && matches!(s.operation, Operation::Wall { .. }))
            .map(|s| (s.id, crate::objects_ui::name(&self.tr, document, s.id)))
            .collect()
    }

    /// The command and arguments the card asks for.
    fn building_command(&self) -> Option<(&'static str, Value)> {
        let b = &self.building;
        let z = b.level;
        let from = [b.from[0], b.from[1], z];
        let to = [b.to[0], b.to[1], z];
        let wall = b.wall.map(body_id);
        Some(match b.element {
            Element::Wall => (
                "bim.wall",
                json!({ "from": from, "to": to, "height": b.wall_height, "thickness": b.wall_thickness }),
            ),
            Element::Door => (
                "bim.door",
                json!({ "wall": wall?, "offset": b.offset, "width": b.door[0], "height": b.door[1] }),
            ),
            Element::Window => (
                "bim.window",
                json!({
                    "wall": wall?, "offset": b.offset,
                    "width": b.window[0], "height": b.window[1], "sill": b.window[2],
                }),
            ),
            Element::Floor => {
                let mut points = read_points(&b.outline)?;
                // The floor lies at the level of the card.
                for p in &mut points {
                    p[2] = z;
                }
                ("bim.slab", json!({ "points": points, "thickness": b.slab }))
            }
            Element::Roof => (
                "bim.roof",
                json!({
                    "from": [from[0], from[1], z + b.wall_height],
                    "to": [to[0], to[1], z + b.wall_height],
                    "pitch": b.pitch, "overhang": b.overhang,
                }),
            ),
            Element::Stairs => (
                "bim.stair",
                json!({
                    "from": from, "to": [to[0], to[1], z + b.wall_height],
                    "width": b.stair_width, "riser": b.riser,
                }),
            ),
        })
    }

    pub(crate) fn add_building_element(&mut self) {
        let Some((name, args)) = self.building_command() else {
            let text = self.tr.tr("building-incomplete");
            self.notices.push(text);
            return;
        };
        let label = self.tr.tr("building-title");
        if let Err(why) = self.checked_step(name, &args, &label) {
            let text = self.tr.tr_args("building-failed", &[("why", &why)]);
            self.notices.push(text);
        }
    }

    pub(crate) fn floor_plan(&mut self) {
        let levels = storeys(self.workspace.document());
        let Some(level) = levels.get(self.building.plan) else {
            return;
        };
        let mut spec = self
            .workspace
            .document()
            .drawing
            .clone()
            .unwrap_or_default();
        spec.plan_at = Some(level + PLAN_CUT);
        spec.views = vec![shapeit_drawing::View::Top];
        spec.hidden = false;
        spec.section = false;
        let label = self.tr.tr("building-plan");
        self.workspace.change(&label, |d| d.drawing = Some(spec));
        self.open_drawing();
    }

    pub(crate) fn export_ifc(&mut self, path: &Path) {
        let floor = |n: usize| {
            self.tr
                .tr_args("building-floor-name", &[("n", &n.to_string())])
        };
        let name = path.file_stem().unwrap_or_default().to_string_lossy();
        let building = ifc_building(
            self.workspace.document(),
            &self.workspace.built.bodies,
            &name,
            floor,
        );
        let file = path.display().to_string();
        let message = match std::fs::write(path, shapeit_io::ifc::write(&building)) {
            Ok(()) => self.tr.tr_args("assembly-written", &[("file", &file)]),
            Err(e) => self
                .tr
                .tr_args("make-failed-why", &[("why", &e.to_string())]),
        };
        self.notices.push(message);
    }

    pub(crate) fn building_card(&mut self, ctx: &egui::Context, viewport: egui::Rect) {
        if !self.building.open {
            return;
        }
        let palette = self.palette(ctx);
        // A picked face of a wall chooses that wall for a door or window.
        let walls = self.walls();
        let picked = self.workspace.parts.iter().find_map(|(body, part)| {
            matches!(part, Part::Face(_))
                .then_some(*body)
                .filter(|id| walls.iter().any(|(wall, _)| wall == id))
        });
        if picked.is_some() {
            self.building.wall = picked;
        } else if !walls.iter().any(|(id, _)| Some(*id) == self.building.wall) {
            self.building.wall = walls.last().map(|(id, _)| *id);
        }
        let ask = self.building_contents(ctx, viewport, &palette, &walls);
        match ask {
            Some(Ask::Add) => self.add_building_element(),
            Some(Ask::Plan) => self.floor_plan(),
            Some(Ask::Ifc) => {
                let picked = rfd::FileDialog::new()
                    .add_filter("IFC", &["ifc"])
                    .set_file_name("building.ifc")
                    .save_file();
                if let Some(path) = picked {
                    self.export_ifc(&path);
                }
            }
            None => {}
        }
    }

    fn building_contents(
        &mut self,
        ctx: &egui::Context,
        viewport: egui::Rect,
        palette: &Palette,
        walls: &[(StepId, String)],
    ) -> Option<Ask> {
        let levels = storeys(self.workspace.document());
        let tr = &self.tr;
        let b = &mut self.building;
        b.plan = b.plan.min(levels.len().saturating_sub(1));
        let mut ask = None;
        card(ctx, "building", viewport, 320.0, palette, |ui| {
            ui.horizontal(|ui| {
                title(ui, tr.tr("building-title"));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Min), |ui| {
                    if ui.button(tr.tr("show-done")).clicked() {
                        b.open = false;
                    }
                });
            });
            egui::ScrollArea::vertical()
                .max_height(viewport.height() - 90.0)
                .show(ui, |ui| {
                    ui.horizontal_wrapped(|ui| {
                        for element in Element::ALL {
                            ui.selectable_value(
                                &mut b.element,
                                element,
                                tr.tr(element_key(element)),
                            );
                        }
                    });
                    ui.separator();
                    let opening = matches!(b.element, Element::Door | Element::Window);
                    if !opening {
                        number(ui, tr.tr("building-level"), &mut b.level, -1e5..=1e6);
                    }
                    match b.element {
                        Element::Wall => {
                            point(ui, tr.tr("building-from"), &mut b.from);
                            point(ui, tr.tr("building-to"), &mut b.to);
                            number(ui, tr.tr("building-height"), &mut b.wall_height, 10.0..=1e5);
                            number(
                                ui,
                                tr.tr("building-thickness"),
                                &mut b.wall_thickness,
                                1.0..=5000.0,
                            );
                        }
                        Element::Door | Element::Window => {
                            if walls.is_empty() {
                                caption(ui, palette, tr.tr("building-no-walls"));
                                return;
                            }
                            let label = ui.label(tr.tr("building-in-wall")).id;
                            let chosen = walls
                                .iter()
                                .find(|(id, _)| Some(*id) == b.wall)
                                .map(|(_, n)| n.clone())
                                .unwrap_or_default();
                            egui::ComboBox::from_id_salt("building-wall")
                                .selected_text(chosen)
                                .show_ui(ui, |ui| {
                                    for (id, name) in walls {
                                        ui.selectable_value(&mut b.wall, Some(*id), name);
                                    }
                                })
                                .response
                                .labelled_by(label);
                            number(ui, tr.tr("building-offset"), &mut b.offset, 0.0..=1e6);
                            let sizes: &mut [f64] = if b.element == Element::Door {
                                &mut b.door
                            } else {
                                &mut b.window
                            };
                            let names = [
                                tr.tr("building-width"),
                                tr.tr("building-height"),
                                tr.tr("building-sill"),
                            ];
                            for (value, name) in sizes.iter_mut().zip(names) {
                                number(ui, name, value, 0.0..=1e5);
                            }
                        }
                        Element::Floor => {
                            let label = ui.label(tr.tr("building-outline")).id;
                            ui.text_edit_multiline(&mut b.outline).labelled_by(label);
                            number(ui, tr.tr("building-thickness"), &mut b.slab, 1.0..=5000.0);
                        }
                        Element::Roof => {
                            point(ui, tr.tr("building-corner"), &mut b.from);
                            point(ui, tr.tr("building-opposite"), &mut b.to);
                            number(ui, tr.tr("building-height"), &mut b.wall_height, 10.0..=1e5);
                            number(ui, tr.tr("building-pitch"), &mut b.pitch, 1.0..=75.0);
                            number(
                                ui,
                                tr.tr("building-overhang"),
                                &mut b.overhang,
                                0.0..=5000.0,
                            );
                        }
                        Element::Stairs => {
                            point(ui, tr.tr("building-from"), &mut b.from);
                            point(ui, tr.tr("building-to"), &mut b.to);
                            number(ui, tr.tr("building-height"), &mut b.wall_height, 10.0..=1e5);
                            number(ui, tr.tr("building-width"), &mut b.stair_width, 100.0..=1e4);
                            number(ui, tr.tr("building-riser"), &mut b.riser, 50.0..=400.0);
                            let bottom = [b.from[0], b.from[1], 0.0];
                            let top = [b.to[0], b.to[1], b.wall_height];
                            if let Ok(f) = flight(bottom, top, b.riser) {
                                caption(
                                    ui,
                                    palette,
                                    tr.tr_args(
                                        "building-flight",
                                        &[
                                            ("steps", &f.steps.to_string()),
                                            ("rise", &format!("{:.0}", f.rise)),
                                            ("tread", &format!("{:.0}", f.tread)),
                                        ],
                                    ),
                                );
                            }
                        }
                    }
                    let text = RichText::new(tr.tr("building-add")).color(palette.on_accent);
                    if ui
                        .add(egui::Button::new(text).fill(palette.accent))
                        .clicked()
                    {
                        ask = Some(Ask::Add);
                    }
                    ui.separator();
                    if levels.is_empty() {
                        caption(ui, palette, tr.tr("building-empty"));
                        return;
                    }
                    let floor_name = |i: usize| {
                        format!(
                            "{} ({:.0})",
                            tr.tr_args("building-floor-name", &[("n", &(i + 1).to_string())]),
                            levels[i]
                        )
                    };
                    let label = ui
                        .label(RichText::new(tr.tr("building-plan-of")).strong())
                        .id;
                    egui::ComboBox::from_id_salt("building-plan")
                        .selected_text(floor_name(b.plan))
                        .show_ui(ui, |ui| {
                            for i in 0..levels.len() {
                                ui.selectable_value(&mut b.plan, i, floor_name(i));
                            }
                        })
                        .response
                        .labelled_by(label);
                    if ui.button(tr.tr("building-plan")).clicked() {
                        ask = Some(Ask::Plan);
                    }
                    if ui.button(tr.tr("building-ifc")).clicked() {
                        ask = Some(Ask::Ifc);
                    }
                });
        });
        ask
    }
}
