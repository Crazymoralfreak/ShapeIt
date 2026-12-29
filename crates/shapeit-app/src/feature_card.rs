//! The card of a feature (extrusion, revolution, fillet, shell, mirror,
//! pattern) while it is being set: the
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

/// The thread of the standard row that the round face `across` wide at
/// `face` takes best, as (diameter, pitch); the face's own width with the
/// pitch of the nearest size when none does.
/// `mesh` is the body's shown mesh: making another one held the window.
pub fn thread_for(
    solid: &shapeit_core::Body,
    mesh: &shapeit_core::Mesh,
    face: [f64; 3],
    across: f64,
) -> (f64, f64) {
    let rows = shapeit_library::standards::THREADS;
    let wall = solid.round_wall_on(mesh, face, 0.5);
    let best = wall.and_then(|wall| {
        rows.iter()
            .filter(|&&(_, d, pitch)| wall.takes(d, pitch))
            .map(|&(_, d, pitch)| {
                // A rod is the nominal width, a hole the tap drill.
                let meant = if wall.internal { d - pitch } else { d };
                ((across - meant).abs(), (d, pitch))
            })
            .min_by(|a, b| a.0.total_cmp(&b.0))
    });
    if let Some((_, size)) = best {
        return size;
    }
    // No standard size: an own one, the hole taken for the tap drill.
    let pitch = rows
        .iter()
        .min_by(|a, b| (a.1 - across).abs().total_cmp(&(b.1 - across).abs()))
        .map_or(1.0, |m| m.2);
    let round = |v: f64| (v * 100.0).round() / 100.0;
    if wall.is_some_and(|w| w.internal && w.takes(round(across + pitch), pitch)) {
        (round(across + pitch), pitch)
    } else {
        (round(across), pitch)
    }
}

/// What the next click in the view gives a move or a turn.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Picking {
    #[default]
    Nothing,
    Pivot,
    From,
    To,
}

/// What the card makes.
#[derive(Clone, Debug, PartialEq)]
pub enum Kind {
    Extrude,
    Revolve,
    /// Edges of a body, each by a point on it.
    Fillet {
        body: StepId,
        edges: Vec<[f64; 3]>,
    },
    Chamfer {
        body: StepId,
        edges: Vec<[f64; 3]>,
    },
    /// A body hollowed, open at faces each given by a point on it.
    Shell {
        body: StepId,
        faces: Vec<[f64; 3]>,
    },
    Mirror {
        body: StepId,
    },
    Pattern {
        body: StepId,
    },
    /// The flat face of a body at a point, pushed or pulled.
    PushPull {
        body: StepId,
        at: [f64; 3],
    },
    /// Regions of the card's sketch carried along the sketch `path`;
    /// `choices` are the sketches that can be the path.
    /// A round tube along the sketch: diameter and wall.
    Tube,
    Sweep {
        choices: Vec<StepId>,
        path: StepId,
    },
    /// Regions of the card's sketch joined through `sections` in step
    /// order; `choices` are the sketches that can be sections.
    Loft {
        choices: Vec<StepId>,
        sections: Vec<StepId>,
    },
    /// A hole into a flat face, at a point on it.
    Hole {
        body: StepId,
        at: [f64; 3],
    },
    /// A body moved along a world axis (0 = X).
    Move {
        body: StepId,
        axis: usize,
    },
    /// A body made larger or smaller about its centre.
    Scale {
        body: StepId,
        centre: [f64; 3],
    },
    /// A body turned about its centre round a world axis.
    Rotate {
        body: StepId,
        centre: [f64; 3],
    },
    /// A copy of a body moved along a world axis.
    Copy {
        body: StepId,
    },
    /// A body cut in two by a plane across a world axis, through its
    /// centre moved by the card's distance.
    Split {
        body: StepId,
        centre: [f64; 3],
    },
    /// A thread on a round face, named by a point on it.
    Thread {
        body: StepId,
        face: [f64; 3],
    },
    /// Faces of a body, each by a point on it, moved along their normals.
    OffsetFaces {
        body: StepId,
        faces: Vec<[f64; 3]>,
    },
    /// A hole, named by a point on its wall, moved along a world axis.
    MoveElement {
        body: StepId,
        element: shapeit_core::reshape::Element,
        at: [f64; 3],
    },
    MoveHole {
        body: StepId,
        face: [f64; 3],
    },
    /// Round holes of a body filled.
    DeleteFaces {
        body: StepId,
        faces: Vec<[f64; 3]>,
    },
    /// Flat faces tilted inwards about their lowest (or, with the card's
    /// `flip`, highest) edge along the card's world axis.
    Draft {
        body: StepId,
        faces: Vec<[f64; 3]>,
    },
    /// A construction plane from a named plane (`xy`, `xz`, `yz`, `d<n>`,
    /// listed in `bases`) or from a flat `face` (centre, normal), moved by
    /// the card's distance and turned by its degrees.
    Plane {
        bases: Vec<String>,
        /// A picked flat face: its centre, normal and id (`b1.f3`).
        face: Option<([f64; 3], [f64; 3], String)>,
    },
    /// A construction axis through `origin` along a world axis, or along
    /// `normal` (a flat face's) when the card's world axis is 3.
    Axis {
        origin: [f64; 3],
        normal: Option<[f64; 3]>,
    },
    /// A sheet metal body from the card's sketch regions.
    SheetBase,
    /// A flange (`hem`: folded back flat on itself) on the sheet edge at a
    /// point.
    Flange {
        body: StepId,
        at: [f64; 3],
        hem: bool,
    },
    /// A wall of the sheet folded along the line `from` → `to`.
    Fold {
        body: StepId,
        from: [f64; 3],
        to: [f64; 3],
    },
    /// The card's sketch regions cut through the sheet.
    SheetCut {
        body: StepId,
    },
}

/// A sketch as the tree calls it, or by its step when the tree was not asked.
fn sketch_name(
    names: &std::collections::BTreeMap<StepId, String>,
    tr: &Localizer,
    id: StepId,
) -> String {
    names
        .get(&id)
        .cloned()
        .unwrap_or_else(|| tr.tr_args("feature-sketch-name", &[("id", &format!("s{}", id.0))]))
}

/// The materials a sheet can be, as `sheet.base` names them.
pub const MATERIALS: [&str; 4] = ["steel", "aluminium", "stainless", "copper"];

impl Kind {
    /// Whether the card makes a sheet metal step.
    pub fn is_sheet(&self) -> bool {
        matches!(
            self,
            Kind::SheetBase | Kind::Flange { .. } | Kind::Fold { .. } | Kind::SheetCut { .. }
        )
    }

    pub fn label_key(&self) -> &'static str {
        match self {
            Kind::Extrude => "cmd-extrude",
            Kind::Revolve => "cmd-revolve",
            Kind::Fillet { .. } => "cmd-fillet",
            Kind::Chamfer { .. } => "cmd-chamfer",
            Kind::Shell { .. } => "cmd-shell",
            Kind::Mirror { .. } => "cmd-mirror",
            Kind::Pattern { .. } => "cmd-pattern",
            Kind::PushPull { .. } => "cmd-push-pull",
            Kind::Move { .. } => "cmd-move-along",
            Kind::Hole { .. } => "cmd-hole",
            Kind::Sweep { .. } => "cmd-sweep",
            Kind::Tube => "cmd-tube",
            Kind::Loft { .. } => "cmd-loft",
            Kind::Scale { .. } => "cmd-scale",
            Kind::Copy { .. } => "cmd-copy",
            Kind::Rotate { .. } => "cmd-rotate-body",
            Kind::Split { .. } => "cmd-split",
            Kind::Plane { .. } => "cmd-plane",
            Kind::Thread { .. } => "cmd-thread",
            Kind::OffsetFaces { .. } => "cmd-offset-faces",
            Kind::DeleteFaces { .. } => "cmd-delete-faces",
            Kind::MoveHole { .. } => "cmd-move-hole",
            Kind::MoveElement { .. } => "cmd-view-elements",
            Kind::Draft { .. } => "cmd-draft",
            Kind::Axis { .. } => "cmd-axis",
            Kind::SheetBase => "cmd-sheet-base",
            Kind::Flange { hem: false, .. } => "cmd-flange",
            Kind::Flange { hem: true, .. } => "cmd-hem",
            Kind::Fold { .. } => "cmd-fold",
            Kind::SheetCut { .. } => "cmd-sheet-cut",
        }
    }
}

pub struct FeatureCard {
    /// Just opened: its first field takes the keyboard.
    fresh: bool,
    pub kind: Kind,
    pub sketch: StepId,
    /// The step the card made; `None` until the first value works.
    pub step: Option<StepId>,
    pub regions: Vec<[f64; 2]>,
    pub distance: String,
    /// How far from the sketch an extrusion begins.
    pub offset: String,
    pub symmetric: bool,
    /// An extrusion through every body, against the sketch's normal or
    /// along it when `flip`.
    pub through: bool,
    pub flip: bool,
    /// How many times larger a scale makes the body.
    pub factor: String,
    /// The axes the factor of scaling applies to.
    pub scale_axes: [bool; 3],
    pub combine: Combine,
    /// `x`, `y` or the id of a sketch line.
    pub axis: String,
    pub degrees: String,
    /// The world axis of a mirror's normal or a pattern's direction:
    /// 0 x, 1 y, 2 z.
    pub world_axis: usize,
    /// A mirror as a new body rather than joined.
    pub separate: bool,
    /// A pattern round an axis rather than in a row.
    pub circular: bool,
    /// The sketch the copies of a pattern follow; none lays them out in a
    /// row or round an axis.
    pub along: Option<StepId>,
    /// The sketches a pattern can follow.
    pub paths: Vec<StepId>,
    /// What the objects tree calls the sketches a card can name.
    pub names: std::collections::BTreeMap<StepId, String>,
    /// A curve was asked for and there is none yet.
    pub no_path: bool,
    pub count: String,
    /// A copy follows later changes of the shape of its original.
    pub linked: bool,
    /// How many copies, one distance apart.
    pub copies: String,
    /// The middle of the body being repeated, where its arrows start.
    pub anchor: Option<[f64; 3]>,
    /// The other bodies of a pattern or a mirror, each with its step.
    pub also: Vec<(StepId, Option<StepId>)>,
    /// The other round faces of the thread's body as wide as the one
    /// picked, and whether they get the thread too.
    pub like: Vec<[f64; 3]>,
    pub all_like: bool,
    /// The body before a shell, for the faces it leaves open.
    pub openings: Option<crate::shell_ui::Openings>,
    /// How wide the round face of a thread is, and whether it is a hole.
    pub round: Option<(f64, bool)>,
    /// Why the values give no body.
    pub error: Option<String>,
    /// Edges of a chain a rounding or bevel could not take and left as
    /// they were.
    pub left_sharp: usize,
    /// The units lengths are typed in.
    pub units: shapeit_document::Units,
    /// A hole's depth (empty: through), its head (0 none, 1 counterbore,
    /// 2 countersink), the head's diameter, and the counterbore's depth or
    /// the countersink's angle.
    pub depth: String,
    pub head: usize,
    pub head_size: String,
    pub head_depth: String,
    /// Where a hole's centre is on its face, typed.
    pub spot: Option<Spot>,
    /// The plane a construction plane starts from: one of the kind's
    /// `bases`, or `face`.
    pub base: String,
    /// What a turn goes round instead of the middle of the body, mm, and
    /// the same as typed.
    pub pivot: Option<[f64; 3]>,
    pub pivot_text: [String; 3],
    /// A move from one picked point to another: the start, then the way.
    pub from: Option<[f64; 3]>,
    pub by_points: Option<[f64; 3]>,
    pub picking: Picking,
    /// A thread: its pitch, and whether its turns are cut.
    pub pitch: String,
    pub real: bool,
    /// Play across real turns, typed; empty: none.
    pub gap: String,
    /// What an extrusion goes into, for `Auto` to cut.
    pub aim: Option<crate::sweep_aim::Aim>,
    /// The body `Auto` cuts now.
    pub cuts: Option<StepId>,
    /// The body a join or cut from a free sketch was given.
    pub with: Option<StepId>,
    /// The one picked for it by hand, instead of the one found.
    pub chosen_with: Option<StepId>,
    /// The bodies it can be given, with their names.
    pub with_any: Vec<(StepId, String)>,
}

impl FeatureCard {
    /// How far the extrusion goes, in millimetres along the sketch's normal.
    pub fn reach(&self) -> Option<crate::sweep_aim::Reach> {
        use crate::sweep_aim::Reach;
        if self.through {
            return Some(Reach::Through { forward: self.flip });
        }
        let d = shapeit_numbers::evaluate_plain(&self.distance).ok()? * self.units.millimetres();
        Some(if self.symmetric {
            Reach::Symmetric(d)
        } else {
            Reach::One(d)
        })
    }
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

/// A hole's centre on its face: the two coordinates that can be typed.
pub struct Spot {
    pub normal: [f64; 3],
    pub axes: [usize; 2],
    pub text: [String; 2],
}

impl Spot {
    /// The point of the face's plane through `at` with the typed
    /// coordinates; a value that is not a number leaves `at`'s.
    pub fn point(&self, at: [f64; 3], units: shapeit_document::Units) -> [f64; 3] {
        let mut point = at;
        for (&axis, text) in self.axes.iter().zip(&self.text) {
            if let Ok(value) = shapeit_numbers::evaluate_plain(text) {
                point[axis] = value * units.millimetres();
            }
        }
        let third = 3 - self.axes[0] - self.axes[1];
        let off: f64 = self
            .axes
            .iter()
            .map(|&i| self.normal[i] * (point[i] - at[i]))
            .sum();
        if self.normal[third].abs() > 1e-9 {
            point[third] = at[third] - off / self.normal[third];
        }
        point
    }
}

impl FeatureCard {
    pub fn new(kind: Kind, sketch: StepId, regions: Vec<[f64; 2]>, axis: Option<String>) -> Self {
        Self {
            fresh: true,
            distance: match kind {
                Kind::Fillet { .. } | Kind::Chamfer { .. } => "1",
                Kind::Shell { .. } => "2",
                Kind::Pattern { .. } => "20",
                Kind::Hole { .. } => "6",
                Kind::Split { .. } | Kind::Plane { .. } => "0",
                Kind::OffsetFaces { .. } => "1",
                Kind::SheetBase => "2",
                Kind::Flange { hem: false, .. } => "20",
                _ => "10",
            }
            .into(),
            world_axis: match &kind {
                Kind::Move { axis, .. } => *axis,
                _ => 0,
            },
            separate: false,
            circular: false,
            along: None,
            paths: Vec::new(),
            names: std::collections::BTreeMap::new(),
            no_path: false,
            count: "3".into(),
            linked: true,
            copies: "1".into(),
            depth: String::new(),
            head: 0,
            spot: None,
            head_size: if kind.is_sheet() {
                String::new()
            } else {
                "11".into()
            },
            head_depth: if kind.is_sheet() {
                String::new()
            } else {
                "6".into()
            },
            pivot: None,
            pivot_text: Default::default(),
            from: None,
            by_points: None,
            picking: Picking::Nothing,
            pitch: String::new(),
            real: false,
            gap: String::new(),
            aim: None,
            cuts: None,
            with: None,
            chosen_with: None,
            with_any: Vec::new(),
            base: match &kind {
                Kind::Plane { face: Some(_), .. } => "face".into(),
                _ => "xy".into(),
            },
            degrees: match kind {
                Kind::Plane { .. } => "0",
                Kind::Draft { .. } => "3",
                Kind::Flange { .. } | Kind::Fold { .. } => "90",
                _ => "360",
            }
            .into(),
            kind,
            sketch,
            step: None,
            regions,
            offset: "0".to_owned(),
            symmetric: false,
            through: false,
            flip: false,
            factor: "1".into(),
            scale_axes: [true; 3],
            combine: Combine::Auto,
            axis: axis.unwrap_or_else(|| "y".into()),
            anchor: None,
            also: Vec::new(),
            like: Vec::new(),
            all_like: false,
            openings: None,
            round: None,
            error: None,
            left_sharp: 0,
            units: shapeit_document::Units::Mm,
        }
    }

    /// The card with lengths typed in `units`; the starting length keeps
    /// its size in millimetres.
    /// Starts from the value the same tool was last confirmed with.
    pub fn recall(mut self, last: &std::collections::BTreeMap<String, String>) -> Self {
        if let Some(value) = last.get(self.kind.label_key()) {
            self.distance.clone_from(value);
        }
        self
    }

    /// Lets a hole's centre be typed: the two world axes the face lies
    /// most along, from the point clicked on it.
    pub fn place_on_face(&mut self, normal: [f64; 3]) {
        let Kind::Hole { at, .. } = self.kind else {
            return;
        };
        let flattest = (0..3)
            .max_by(|&a, &b| normal[a].abs().total_cmp(&normal[b].abs()))
            .unwrap_or(2);
        let axes = [(flattest + 1) % 3, (flattest + 2) % 3];
        let axes = [axes[0].min(axes[1]), axes[0].max(axes[1])];
        self.spot = Some(Spot {
            normal,
            axes,
            text: axes.map(|i| crate::units::length_text(at[i], self.units)),
        });
    }

    pub fn with_units(mut self, units: shapeit_document::Units) -> Self {
        if let Ok(mm) = shapeit_numbers::evaluate_plain(&self.distance) {
            self.distance = crate::units::length_text(mm, units);
        }
        self.units = units;
        self
    }

    /// The offset in millimetres, if it is a number.
    pub fn offset_mm(&self) -> Option<f64> {
        shapeit_numbers::evaluate_plain(&self.offset)
            .ok()
            .map(|v| v * self.units.millimetres())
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
        let length = crate::units::typed_length(&self.distance, self.units);
        let edges = |name: &'static str, body: &StepId, edges: &[[f64; 3]], key: &str| {
            let mut args = json!({ "body": format!("b{}", body.0), "edges": edges });
            args[key] = length.clone();
            (name, args)
        };
        let mut unit = [0.0; 3];
        unit[self.world_axis.min(2)] = 1.0;
        match &self.kind {
            Kind::Fillet { body, edges: e } => return edges("model.fillet", body, e, "radius"),
            Kind::Chamfer { body, edges: e } => return edges("model.chamfer", body, e, "distance"),
            Kind::Shell { body, faces } => {
                let mut args = json!({ "body": format!("b{}", body.0), "thickness": length });
                if !faces.is_empty() {
                    args["open"] = json!(faces);
                }
                return ("model.shell", args);
            }
            Kind::Thread { body, face } => {
                let mut args = json!({
                    "body": format!("b{}", body.0),
                    "face": face,
                    "diameter": length,
                    "pitch": crate::units::typed_length(&self.pitch, self.units),
                    "flip": self.flip,
                    "real": self.real,
                });
                if self.real && !self.gap.trim().is_empty() {
                    args["gap"] = crate::units::typed_length(&self.gap, self.units);
                }
                if !self.depth.trim().is_empty() {
                    args["length"] = crate::units::typed_length(&self.depth, self.units);
                }
                return ("model.thread", args);
            }
            Kind::OffsetFaces { body, faces } => {
                return (
                    "model.offset_faces",
                    json!({ "body": format!("b{}", body.0), "faces": faces, "distance": length }),
                );
            }
            Kind::MoveHole { body, face } => {
                let mut by = [json!(0), json!(0), json!(0)];
                by[self.world_axis.min(2)] = json!(length);
                return (
                    "model.move_hole",
                    json!({ "body": format!("b{}", body.0), "face": face, "by": by }),
                );
            }
            Kind::MoveElement { body, element, at } => {
                let mut by = [json!(0), json!(0), json!(0)];
                by[self.world_axis.min(2)] = json!(length);
                return (
                    "model.move_element",
                    json!({
                        "body": format!("b{}", body.0),
                        "element": element,
                        "at": at,
                        "by": by,
                    }),
                );
            }
            Kind::DeleteFaces { body, faces } => {
                return (
                    "model.delete_faces",
                    json!({ "body": format!("b{}", body.0), "faces": faces }),
                );
            }
            Kind::Draft { body, faces } => {
                return (
                    "model.draft",
                    json!({
                        "body": format!("b{}", body.0),
                        "faces": faces,
                        "degrees": self.degrees.trim(),
                        "pull": unit,
                        "top": self.flip,
                    }),
                );
            }
            Kind::Mirror { body } => {
                let mut args = json!({ "body": format!("b{}", body.0), "normal": unit });
                if self.separate {
                    args["separate"] = json!(true);
                }
                return ("model.mirror", args);
            }
            Kind::Pattern { body } => {
                let body = format!("b{}", body.0);
                if let Some(path) = self.along {
                    let mut args = json!({
                        "body": body,
                        "path": format!("s{}", path.0),
                        "count": self.count.trim(),
                    });
                    if !self.depth.trim().is_empty() {
                        args["spacing"] = crate::units::typed_length(&self.depth, self.units);
                    }
                    if !self.head_size.trim().is_empty() {
                        args["turn"] = json!(self.head_size.trim());
                    }
                    return ("model.pattern_path", args);
                }
                return if self.circular {
                    (
                        "model.pattern_circular",
                        json!({ "body": body, "axis": unit, "count": self.count.trim(), "degrees": self.degrees.trim() }),
                    )
                } else {
                    (
                        "model.pattern_linear",
                        json!({ "body": body, "direction": unit, "count": self.count.trim(), "spacing": length }),
                    )
                };
            }
            Kind::PushPull { body, at } => {
                return (
                    "model.push_pull",
                    json!({ "body": format!("b{}", body.0), "at": at, "distance": length }),
                );
            }
            Kind::Hole { body, at } => {
                let mut args = json!({
                    "body": format!("b{}", body.0),
                    "at": self.spot.as_ref().map_or(*at, |s| s.point(*at, self.units)),
                    "diameter": length,
                });
                if !self.depth.trim().is_empty() {
                    args["depth"] = crate::units::typed_length(&self.depth, self.units);
                }
                let size = crate::units::typed_length(&self.head_size, self.units);
                match self.head {
                    1 => {
                        args["counterbore_diameter"] = size;
                        args["counterbore_depth"] =
                            crate::units::typed_length(&self.head_depth, self.units);
                    }
                    2 => {
                        args["countersink_diameter"] = size;
                        args["countersink_angle"] = json!(
                            shapeit_numbers::evaluate_plain(&self.head_depth).unwrap_or(90.0)
                        );
                    }
                    _ => {}
                }
                return ("model.hole", args);
            }
            Kind::Move { body, .. } => {
                let mut offset = json!([0.0, 0.0, 0.0]);
                offset[self.world_axis.min(2)] = length;
                if let Some(by) = self.by_points {
                    offset = json!(by);
                }
                return (
                    "model.move",
                    json!({
                        "bodies": std::iter::once(body)
                            .chain(self.also.iter().map(|(b, _)| b))
                            .map(|b| format!("b{}", b.0))
                            .collect::<Vec<_>>(),
                        "offset": offset
                    }),
                );
            }
            Kind::Scale { body, centre } => {
                return (
                    "model.scale",
                    json!({
                        "bodies": [format!("b{}", body.0)],
                        "factor": self.factor.trim(),
                        "about": centre,
                        "axes": self.scale_axes.map(u8::from),
                    }),
                );
            }
            Kind::Rotate { body, centre } => {
                return (
                    "model.rotate",
                    json!({
                        "bodies": std::iter::once(body)
                            .chain(self.also.iter().map(|(b, _)| b))
                            .map(|b| format!("b{}", b.0))
                            .collect::<Vec<_>>(),
                        "degrees": self.degrees.trim(),
                        "axis": unit,
                        "about": self.pivot.unwrap_or(*centre),
                    }),
                );
            }
            Kind::Plane { face, .. } => {
                let mm = shapeit_numbers::evaluate_plain(&self.distance)
                    .map(|v| v * self.units.millimetres())
                    .unwrap_or(0.0);
                if let (Some((centre, normal, id)), "face") = (face, self.base.as_str()) {
                    return (
                        "model.plane",
                        json!({
                            "how": "point_normal",
                            "origin": centre,
                            "normal": normal,
                            "face": id,
                            "distance": mm,
                        }),
                    );
                }
                let degrees = shapeit_numbers::evaluate_plain(&self.degrees).unwrap_or(0.0);
                let how = if degrees.abs() > 1e-12 {
                    "angle"
                } else {
                    "offset"
                };
                return (
                    "model.plane",
                    json!({ "how": how, "base": self.base, "distance": mm, "degrees": degrees }),
                );
            }
            Kind::Axis { origin, normal } => {
                let world = ["x", "y", "z"][self.world_axis.min(2)];
                return match (normal, self.world_axis) {
                    (Some(n), 3) => (
                        "model.axis",
                        json!({ "how": "point_direction", "origin": origin, "direction": n }),
                    ),
                    _ => (
                        "model.axis",
                        json!({
                            "how": "world",
                            "origin": origin,
                            "axis": world,
                        }),
                    ),
                };
            }
            Kind::Copy { body } => {
                let mut offset = json!([0.0, 0.0, 0.0]);
                offset[self.world_axis.min(2)] = length;
                return (
                    "model.copy",
                    json!({ "body": format!("b{}", body.0), "offset": offset, "linked": self.linked }),
                );
            }
            Kind::Split { body, centre } => {
                let mm = shapeit_numbers::evaluate_plain(&self.distance)
                    .map(|v| v * self.units.millimetres())
                    .unwrap_or(0.0);
                let mut origin = *centre;
                origin[self.world_axis.min(2)] += mm;
                return (
                    "model.split",
                    json!({ "body": format!("b{}", body.0), "origin": origin, "normal": unit }),
                );
            }
            Kind::SheetBase => {
                let mut args = json!({
                    "sketch": format!("s{}", self.sketch.0),
                    "thickness": length,
                    "material": MATERIALS[self.head.min(MATERIALS.len() - 1)],
                });
                if !self.regions.is_empty() {
                    args["regions"] = json!(self.regions);
                }
                if !self.head_size.trim().is_empty() {
                    args["radius"] = crate::units::typed_length(&self.head_size, self.units);
                }
                return ("sheet.base", args);
            }
            Kind::Flange { body, at, hem } => {
                let mut args = json!({
                    "body": format!("b{}", body.0),
                    "at": at,
                    "length": length,
                    "down": self.flip,
                });
                if *hem {
                    if !self.head_depth.trim().is_empty() {
                        args["gap"] = crate::units::typed_length(&self.head_depth, self.units);
                    }
                    return ("sheet.hem", args);
                }
                args["angle"] = json!(self.degrees.trim());
                if !self.head_size.trim().is_empty() {
                    args["radius"] = crate::units::typed_length(&self.head_size, self.units);
                }
                if !self.depth.trim().is_empty() {
                    args["inset"] = crate::units::typed_length(&self.depth, self.units);
                }
                return ("sheet.flange", args);
            }
            Kind::Fold { body, from, to } => {
                let mut args = json!({
                    "body": format!("b{}", body.0),
                    "from": from,
                    "to": to,
                    "degrees": self.degrees.trim(),
                    "flip": self.flip,
                });
                if !self.head_size.trim().is_empty() {
                    args["radius"] = crate::units::typed_length(&self.head_size, self.units);
                }
                return ("sheet.fold", args);
            }
            Kind::SheetCut { body } => {
                let mut args = json!({
                    "body": format!("b{}", body.0),
                    "sketch": format!("s{}", self.sketch.0),
                });
                if !self.regions.is_empty() {
                    args["regions"] = json!(self.regions);
                }
                return ("sheet.cut", args);
            }
            Kind::Tube => {
                return (
                    "model.tube",
                    json!({
                        "path": format!("s{}", self.sketch.0),
                        "diameter": length,
                        "wall": crate::units::typed_length(&self.head_size, self.units),
                        "combine": combine,
                    }),
                );
            }
            Kind::Extrude | Kind::Revolve | Kind::Sweep { .. } | Kind::Loft { .. } => {}
        }
        let sketch = format!("s{}", self.sketch.0);
        let mut args = json!({ "sketch": sketch, "combine": combine });
        if !self.regions.is_empty() {
            args["regions"] = json!(self.regions);
        }
        if let Kind::Sweep { path, .. } = &self.kind {
            args["path"] = json!(format!("s{}", path.0));
            return ("model.sweep", args);
        }
        if let Kind::Loft { sections, .. } = &self.kind {
            args["sections"] = json!(
                sections
                    .iter()
                    .map(|s| format!("s{}", s.0))
                    .collect::<Vec<_>>()
            );
            return ("model.loft", args);
        }
        if self.kind == Kind::Revolve {
            args["axis"] = json!(self.axis);
            args["degrees"] = json!(self.degrees.trim());
            ("model.revolve", args)
        } else {
            if self.through {
                args["direction"] = json!(if self.flip {
                    "through_all_forward"
                } else {
                    "through_all"
                });
                return ("model.extrude", args);
            }
            args["distance"] = length;
            if self.symmetric {
                args["direction"] = json!("symmetric");
            }
            if self.offset_mm() != Some(0.0) {
                args["offset"] = crate::units::typed_length(&self.offset, self.units);
            }
            ("model.extrude", args)
        }
    }

    /// The card, in the properties panel. `lines` are the sketch's lines a
    /// revolution can turn about.
    pub fn show(
        &mut self,
        ui: &mut egui::Ui,
        palette: &Palette,
        tr: &Localizer,
        lines: &[String],
    ) -> Option<CardAction> {
        let mut action = None;
        let ctx = ui.ctx().clone();
        // A card just opened takes the keyboard in its first field, with
        // the value chosen: the next thing typed replaces it.
        let fresh = std::mem::take(&mut self.fresh);
        ctx.data_mut(|d| d.insert_temp(egui::Id::unique(FRESH), fresh));
        egui::Frame::new()
            .fill(palette.surface_raised)
            .corner_radius(10.0)
            .inner_margin(egui::Margin::same(10))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.heading(tr.tr(self.kind.label_key()));
                let changed = match self.kind {
                    Kind::Revolve => self.revolve_fields(ui, tr, lines),
                    Kind::Extrude => self.extrude_fields(ui, tr),
                    Kind::Sweep { .. } => self.path_fields(ui, tr),
                    Kind::Tube => {
                        let unit = crate::units::unit_name(tr, self.units);
                        Self::length_field(
                            ui,
                            &tr.tr("feature-diameter"),
                            &mut self.distance,
                            &unit,
                        ) | Self::length_field(
                            ui,
                            &tr.tr("feature-wall"),
                            &mut self.head_size,
                            &unit,
                        )
                    }
                    Kind::Loft { .. } => self.section_fields(ui, tr),
                    Kind::Fillet { .. } => Self::length_field(
                        ui,
                        &tr.tr("feature-radius"),
                        &mut self.distance,
                        &crate::units::unit_name(tr, self.units),
                    ),
                    Kind::Chamfer { .. } => Self::length_field(
                        ui,
                        &tr.tr("feature-setback"),
                        &mut self.distance,
                        &crate::units::unit_name(tr, self.units),
                    ),
                    Kind::Shell { .. } => self.shell_fields(ui, tr),
                    Kind::Mirror { .. } => self.mirror_fields(ui, tr),
                    Kind::Scale { .. } => {
                        let typed =
                            Self::number_field(ui, &tr.tr("feature-factor"), &mut self.factor);
                        ui.horizontal(|ui| {
                            ui.label(tr.tr("feature-scale-axes"));
                            let mut ticked = false;
                            for (i, name) in ["X", "Y", "Z"].into_iter().enumerate() {
                                let on = self.scale_axes[i];
                                // The last axis cannot be taken away.
                                let last =
                                    on && self.scale_axes.iter().filter(|&&a| a).count() == 1;
                                if ui.selectable_label(on, name).clicked() && !last {
                                    self.scale_axes[i] = !on;
                                    ticked = true;
                                }
                            }
                            ticked
                        })
                        .inner
                            || typed
                    }
                    Kind::Rotate { centre, .. } => {
                        let label = tr.tr("feature-rotate-axis");
                        self.axis_field(ui, &label, tr)
                            | Self::number_field(ui, &tr.tr("feature-degrees"), &mut self.degrees)
                            | self.pivot_fields(ui, tr, centre)
                    }
                    Kind::Copy { .. } => {
                        let label = tr.tr("feature-copy-direction");
                        let changed = self.axis_field(ui, &label, tr)
                            | Self::length_field(
                                ui,
                                &tr.tr("feature-distance"),
                                &mut self.distance,
                                &crate::units::unit_name(tr, self.units),
                            );
                        // The others are made when the card is applied.
                        Self::number_field(ui, &tr.tr("feature-copies"), &mut self.copies);
                        changed
                            | ui.checkbox(&mut self.linked, tr.tr("feature-linked"))
                                .changed()
                    }
                    Kind::Split { .. } => {
                        let label = tr.tr("feature-split-plane");
                        self.axis_field(ui, &label, tr)
                            | Self::length_field(
                                ui,
                                &tr.tr("feature-offset"),
                                &mut self.distance,
                                &crate::units::unit_name(tr, self.units),
                            )
                    }
                    Kind::Move { .. } if self.by_points.is_some() => self.moved_by(ui, tr),
                    Kind::Move { .. } => {
                        self.point_button(ui, tr);
                        let label = tr.tr("feature-copy-direction");
                        self.axis_field(ui, &label, tr)
                            | Self::length_field(
                                ui,
                                &tr.tr("feature-distance"),
                                &mut self.distance,
                                &crate::units::unit_name(tr, self.units),
                            )
                    }
                    Kind::PushPull { .. } => Self::length_field(
                        ui,
                        &tr.tr("feature-distance"),
                        &mut self.distance,
                        &crate::units::unit_name(tr, self.units),
                    ),
                    Kind::Pattern { .. } => self.pattern_fields(ui, tr),
                    Kind::Plane { .. } => self.plane_fields(ui, tr),
                    Kind::OffsetFaces { .. } => Self::length_field(
                        ui,
                        &tr.tr("feature-distance"),
                        &mut self.distance,
                        &crate::units::unit_name(tr, self.units),
                    ),
                    Kind::MoveHole { .. } | Kind::MoveElement { .. } => {
                        let label = tr.tr("feature-copy-direction");
                        self.axis_field(ui, &label, tr)
                            | Self::length_field(
                                ui,
                                &tr.tr("feature-distance"),
                                &mut self.distance,
                                &crate::units::unit_name(tr, self.units),
                            )
                    }
                    Kind::DeleteFaces { .. } => {
                        ui.label(tr.tr("feature-delete-faces-hint"));
                        false
                    }
                    Kind::Draft { .. } => {
                        let label = tr.tr("feature-draft-pull");
                        self.axis_field(ui, &label, tr)
                            | Self::number_field(ui, &tr.tr("feature-degrees"), &mut self.degrees)
                            | ui.checkbox(&mut self.flip, tr.tr("feature-draft-top"))
                                .changed()
                    }
                    Kind::Axis { .. } => self.axis_kind_fields(ui, tr),
                    Kind::Hole { .. } => self.hole_fields(ui, tr),
                    Kind::Thread { .. } => self.thread_fields(ui, tr),
                    Kind::SheetBase
                    | Kind::Flange { .. }
                    | Kind::Fold { .. }
                    | Kind::SheetCut { .. } => self.sheet_fields(ui, palette, tr),
                };
                if changed {
                    action = Some(CardAction::Changed);
                }
                let sweeps = matches!(
                    self.kind,
                    Kind::Extrude
                        | Kind::Revolve
                        | Kind::Sweep { .. }
                        | Kind::Loft { .. }
                        | Kind::Tube
                );
                if sweeps {
                    let label = ui.label(tr.tr("feature-combine"));
                    let before = self.combine;
                    ui.horizontal_wrapped(|ui| {
                        for combine in COMBINES {
                            let name = combine_name(tr, combine);
                            ui.selectable_value(&mut self.combine, combine, name)
                                .labelled_by(label.id);
                        }
                    });
                    if self.combine == Combine::Auto && self.cuts.is_some() {
                        ui.weak(tr.tr("feature-auto-cuts"));
                    }
                    if let Some(body) = self.with
                        && self.body_field(ui, body, tr)
                    {
                        action = Some(CardAction::Changed);
                    }
                    if self.combine != before {
                        action = Some(CardAction::Changed);
                    }
                }
                if let Some(error) = &self.error {
                    ui.colored_label(ui.visuals().warn_fg_color, error);
                } else if self.left_sharp > 0
                    && matches!(self.kind, Kind::Fillet { .. } | Kind::Chamfer { .. })
                {
                    ui.colored_label(
                        ui.visuals().warn_fg_color,
                        tr.tr_args(
                            "feature-left-sharp",
                            &[("count", &self.left_sharp.to_string())],
                        ),
                    );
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
        if action.is_none()
            && self.step.is_some()
            && self.error.is_none()
            && ctx.input(|i| i.key_pressed(egui::Key::Enter))
        {
            action = Some(CardAction::Apply);
        }
        action
    }

    /// A length field, with the units after it.
    fn length_field(ui: &mut egui::Ui, label: &str, text: &mut String, unit: &str) -> bool {
        let label = ui.label(label);
        let before = text.clone();
        ui.horizontal(|ui| {
            field(ui, egui::TextEdit::singleline(text).desired_width(120.0)).labelled_by(label.id);
            ui.label(unit);
        });
        *text != before && shapeit_numbers::evaluate_plain(text).is_ok()
    }

    fn number_field(ui: &mut egui::Ui, label: &str, text: &mut String) -> bool {
        let label = ui.label(label);
        let before = text.clone();
        field(ui, egui::TextEdit::singleline(text).desired_width(120.0)).labelled_by(label.id);
        *text != before && shapeit_numbers::evaluate_plain(text).is_ok()
    }

    /// The wall of a shell and the faces it leaves open.
    fn shell_fields(&mut self, ui: &mut egui::Ui, tr: &Localizer) -> bool {
        let mut changed = Self::length_field(
            ui,
            &tr.tr("feature-thickness"),
            &mut self.distance,
            &crate::units::unit_name(tr, self.units),
        );
        if let Kind::Shell { faces, .. } = &mut self.kind {
            ui.horizontal(|ui| {
                ui.label(tr.tr_args("feature-open-faces", &[("count", &faces.len().to_string())]));
                if !faces.is_empty() && ui.button(tr.tr("feature-open-faces-clear")).clicked() {
                    faces.clear();
                    changed = true;
                }
            });
            let hint = if faces.is_empty() {
                tr.tr("feature-open-faces-none")
            } else {
                tr.tr("feature-open-faces-hint")
            };
            ui.add(egui::Label::new(egui::RichText::new(hint).weak().small()).wrap());
        }
        changed
    }

    /// A construction plane's base, offset and turn.
    fn plane_fields(&mut self, ui: &mut egui::Ui, tr: &Localizer) -> bool {
        let Kind::Plane { bases, face } = &self.kind else {
            return false;
        };
        let mut choices: Vec<String> = bases.clone();
        if face.is_some() {
            choices.insert(0, "face".into());
        }
        let name = |c: &str| match c {
            "face" => tr.tr("feature-plane-face"),
            "xy" | "xz" | "yz" => c.to_uppercase(),
            other => other.to_owned(),
        };
        let label = ui.label(tr.tr("feature-plane-base"));
        let before = self.base.clone();
        egui::ComboBox::from_id_salt("feature-plane-base")
            .selected_text(name(&self.base))
            .show_ui(ui, |ui| {
                for c in &choices {
                    ui.selectable_value(&mut self.base, c.clone(), name(c));
                }
            })
            .response
            .labelled_by(label.id);
        let mut changed = self.base != before;
        changed |= Self::length_field(
            ui,
            &tr.tr("feature-offset"),
            &mut self.distance,
            &crate::units::unit_name(tr, self.units),
        );
        if self.base != "face" {
            changed |= Self::number_field(ui, &tr.tr("feature-degrees"), &mut self.degrees);
        }
        changed
    }

    /// A construction axis's direction: a world axis or a face's normal.
    fn axis_kind_fields(&mut self, ui: &mut egui::Ui, tr: &Localizer) -> bool {
        let Kind::Axis { normal, .. } = &self.kind else {
            return false;
        };
        let count = if normal.is_some() { 4 } else { 3 };
        let name = |i: usize| match i {
            0 => tr.tr("feature-world-x"),
            1 => tr.tr("feature-world-y"),
            2 => tr.tr("feature-world-z"),
            _ => tr.tr("feature-axis-normal"),
        };
        let label = ui.label(tr.tr("feature-axis-direction"));
        let before = self.world_axis;
        egui::ComboBox::from_id_salt("feature-axis-direction")
            .selected_text(name(self.world_axis))
            .show_ui(ui, |ui| {
                for i in 0..count {
                    ui.selectable_value(&mut self.world_axis, i, name(i));
                }
            })
            .response
            .labelled_by(label.id);
        self.world_axis != before
    }

    /// Which body the sweep is joined to or cuts: `now`, until another is
    /// picked.
    fn body_field(&mut self, ui: &mut egui::Ui, now: StepId, tr: &Localizer) -> bool {
        let mut picked = now;
        let name = self
            .with_any
            .iter()
            .find(|(id, _)| *id == now)
            .map_or("", |(_, name)| name);
        let label = ui.label(tr.tr("feature-with-body"));
        egui::ComboBox::from_id_salt("feature-with-body")
            .width(ui.available_width())
            .truncate()
            .selected_text(name)
            .show_ui(ui, |ui| {
                for (id, name) in &self.with_any {
                    ui.selectable_value(&mut picked, *id, name);
                }
            })
            .response
            .labelled_by(label.id);
        if picked != now {
            self.chosen_with = Some(picked);
        }
        picked != now
    }

    /// A choice of the world axis, labelled `label`.
    fn axis_field(&mut self, ui: &mut egui::Ui, label: &str, tr: &Localizer) -> bool {
        ui.label(label);
        let before = self.world_axis;
        // All three in sight: the axis chosen is read at a glance.
        ui.horizontal(|ui| {
            for (i, key) in ["feature-world-x", "feature-world-y", "feature-world-z"]
                .into_iter()
                .enumerate()
            {
                ui.selectable_value(&mut self.world_axis, i, tr.tr(key));
            }
        });
        self.world_axis != before
    }

    /// Takes the point a click in the view gave; true when the values of
    /// the card have changed with it.
    pub fn take_point(&mut self, point: [f64; 3]) -> bool {
        match std::mem::take(&mut self.picking) {
            Picking::Nothing => false,
            Picking::Pivot => {
                self.set_pivot(point);
                true
            }
            Picking::From => {
                self.from = Some(point);
                self.picking = Picking::To;
                false
            }
            Picking::To => {
                let from = self.from.unwrap_or(point);
                self.by_points = Some([0, 1, 2].map(|i| point[i] - from[i]));
                true
            }
        }
    }

    fn set_pivot(&mut self, point: [f64; 3]) {
        self.pivot = Some(point);
        self.pivot_text = point.map(|v| crate::units::length_text(v, self.units));
    }

    /// What a turn goes round: the middle of the body, or a point typed or
    /// picked in the view.
    fn pivot_fields(&mut self, ui: &mut egui::Ui, tr: &Localizer, centre: [f64; 3]) -> bool {
        let before = self.pivot;
        ui.label(tr.tr("feature-pivot"));
        ui.horizontal_wrapped(|ui| {
            if ui
                .selectable_label(self.pivot.is_none(), tr.tr("feature-pivot-centre"))
                .clicked()
            {
                self.pivot = None;
                self.picking = Picking::Nothing;
            }
            if ui
                .selectable_label(self.pivot.is_some(), tr.tr("feature-pivot-point"))
                .clicked()
                && self.pivot.is_none()
            {
                self.set_pivot(centre);
            }
        });
        let armed = self.picking == Picking::Pivot;
        let text = if armed {
            tr.tr("feature-picking")
        } else {
            tr.tr("feature-pick-point")
        };
        if ui.selectable_label(armed, text).clicked() {
            self.picking = if armed {
                Picking::Nothing
            } else {
                Picking::Pivot
            };
        }
        if let Some(mut point) = self.pivot {
            let unit = crate::units::unit_name(tr, self.units);
            let labels = [
                tr.tr("feature-point-x"),
                tr.tr("feature-point-y"),
                tr.tr("feature-point-z"),
            ];
            for (i, label) in labels.into_iter().enumerate() {
                if Self::length_field(ui, &label, &mut self.pivot_text[i], &unit)
                    && let Ok(v) = shapeit_numbers::evaluate_plain(&self.pivot_text[i])
                {
                    point[i] = v * self.units.millimetres();
                }
            }
            self.pivot = Some(point);
        }
        self.pivot != before
    }

    fn point_button(&mut self, ui: &mut egui::Ui, tr: &Localizer) {
        let text = match self.picking {
            Picking::From => tr.tr("feature-picking-from"),
            Picking::To => tr.tr("feature-picking-to"),
            _ => tr.tr("feature-point-to-point"),
        };
        let armed = matches!(self.picking, Picking::From | Picking::To);
        if ui.selectable_label(armed, text).clicked() {
            self.from = None;
            self.picking = if armed {
                Picking::Nothing
            } else {
                Picking::From
            };
        }
    }

    /// The way of a move from point to point, and back to one along an axis.
    fn moved_by(&mut self, ui: &mut egui::Ui, tr: &Localizer) -> bool {
        let Some(by) = self.by_points else {
            return false;
        };
        let [x, y, z] = by.map(|v| crate::units::length_text(v, self.units));
        let unit = crate::units::unit_name(tr, self.units);
        ui.label(tr.tr_args(
            "feature-offset-vector",
            &[("x", &x), ("y", &y), ("z", &z), ("unit", &unit)],
        ));
        if ui.button(tr.tr("feature-along-axis")).clicked() {
            self.by_points = None;
            return true;
        }
        false
    }

    /// The size of a new thread: nominal diameter and pitch, mm.
    pub fn set_thread(&mut self, (diameter, pitch): (f64, f64)) {
        self.distance = crate::units::length_text(diameter, self.units);
        self.pitch = crate::units::length_text(pitch, self.units);
    }

    fn thread_fields(&mut self, ui: &mut egui::Ui, tr: &Localizer) -> bool {
        let unit = crate::units::unit_name(tr, self.units);
        let mut changed = false;
        let now = shapeit_library::standards::THREADS
            .iter()
            .find(|&&(_, d, pitch)| {
                self.distance == crate::units::length_text(d, self.units)
                    && self.pitch == crate::units::length_text(pitch, self.units)
            });
        let label = ui.label(tr.tr("feature-thread-size"));
        egui::ComboBox::from_id_salt("feature-thread-size")
            .selected_text(now.map_or_else(|| tr.tr("feature-thread-own"), |m| m.0.to_owned()))
            .show_ui(ui, |ui| {
                for &(size, d, pitch) in shapeit_library::standards::THREADS {
                    if ui
                        .selectable_label(now.is_some_and(|n| n.0 == size), size)
                        .clicked()
                    {
                        self.set_thread((d, pitch));
                        changed = true;
                    }
                }
            })
            .response
            .labelled_by(label.id);
        changed |= Self::length_field(
            ui,
            &tr.tr("feature-thread-diameter"),
            &mut self.distance,
            &unit,
        );
        changed |= Self::length_field(ui, &tr.tr("feature-thread-pitch"), &mut self.pitch, &unit);
        // Empty: the whole face.
        // A thread too far from the face it is cut on: say which fits.
        if let Some((across, hole)) = self.round
            && let Ok(diameter) = shapeit_numbers::evaluate_plain(&self.distance)
            && let Ok(pitch) = shapeit_numbers::evaluate_plain(&self.pitch)
        {
            let mm = self.units.millimetres();
            let (diameter, pitch) = (diameter * mm, pitch * mm);
            let fits = if hole {
                (diameter - 1.6 * pitch..=diameter - 0.1 * pitch).contains(&across)
            } else {
                (diameter - 1.2 * pitch..=diameter + 0.2 * pitch).contains(&across)
            };
            if !fits {
                let now = crate::units::length_text(across, self.units);
                let need = if hole { diameter - pitch } else { diameter };
                let need = crate::units::length_text(need, self.units);
                let args = [("now", now.as_str()), ("need", &need), ("unit", &unit)];
                let text = if hole {
                    tr.tr_args("feature-thread-hole-size", &args)
                } else {
                    tr.tr_args("feature-thread-rod-size", &args)
                };
                ui.colored_label(ui.visuals().warn_fg_color, text);
            }
        }
        let label = ui.label(tr.tr("feature-thread-length"));
        let before = self.depth.clone();
        ui.horizontal(|ui| {
            field(
                ui,
                egui::TextEdit::singleline(&mut self.depth).desired_width(120.0),
            )
            .labelled_by(label.id);
            ui.label(&unit);
        });
        changed |= self.depth != before
            && (self.depth.trim().is_empty()
                || shapeit_numbers::evaluate_plain(&self.depth).is_ok());
        changed |= ui
            .checkbox(&mut self.flip, tr.tr("feature-thread-flip"))
            .changed();
        if !self.like.is_empty() {
            let count = self.like.len() + 1;
            let label = format!("{} ({count})", tr.tr("feature-thread-all-like"));
            ui.checkbox(&mut self.all_like, label);
        }
        changed |= ui
            .checkbox(&mut self.real, tr.tr("feature-thread-real"))
            .on_hover_text(tr.tr("feature-thread-real-hint"))
            .changed();
        if self.real {
            let label = ui.label(tr.tr("feature-thread-gap"));
            let before = self.gap.clone();
            ui.horizontal(|ui| {
                field(
                    ui,
                    egui::TextEdit::singleline(&mut self.gap).desired_width(120.0),
                )
                .labelled_by(label.id)
                .on_hover_text(tr.tr("feature-thread-gap-hint"));
                ui.label(&unit);
            });
            changed |= self.gap != before
                && (self.gap.trim().is_empty()
                    || shapeit_numbers::evaluate_plain(&self.gap).is_ok());
        } else {
            ui.label(
                egui::RichText::new(tr.tr("feature-thread-noted"))
                    .small()
                    .weak(),
            );
        }
        changed
    }

    fn hole_fields(&mut self, ui: &mut egui::Ui, tr: &Localizer) -> bool {
        let unit = crate::units::unit_name(tr, self.units);
        let mut changed = Self::length_field(
            ui,
            &tr.tr("feature-hole-diameter"),
            &mut self.distance,
            &unit,
        );
        if let Some(spot) = &mut self.spot {
            for (axis, text) in spot.axes.iter().zip(spot.text.iter_mut()) {
                let name = format!(
                    "{} {}",
                    tr.tr("feature-hole-centre"),
                    ["X", "Y", "Z"][*axis]
                );
                changed |= Self::length_field(ui, &name, text, &unit);
            }
        }
        let label = ui.label(tr.tr("feature-hole-depth"));
        let before = self.depth.clone();
        ui.horizontal(|ui| {
            ui.add(
                egui::TextEdit::singleline(&mut self.depth)
                    .desired_width(120.0)
                    .hint_text(tr.tr("feature-hole-through")),
            )
            .labelled_by(label.id);
            ui.label(&unit);
        });
        let depth = self.depth.trim();
        changed |= self.depth != before
            && (depth.is_empty() || shapeit_numbers::evaluate_plain(depth).is_ok());
        ui.horizontal(|ui| {
            for (value, key) in [
                (0, tr.tr("feature-hole-plain")),
                (1, tr.tr("feature-hole-counterbore")),
                (2, tr.tr("feature-hole-countersink")),
            ] {
                changed |= ui.selectable_value(&mut self.head, value, key).changed();
            }
        });
        if self.head == 1 || self.head == 2 {
            changed |= Self::length_field(
                ui,
                &tr.tr("feature-hole-head-diameter"),
                &mut self.head_size,
                &unit,
            );
        }
        if self.head == 1 {
            changed |= Self::length_field(
                ui,
                &tr.tr("feature-hole-head-depth"),
                &mut self.head_depth,
                &unit,
            );
        } else if self.head == 2 {
            let before = self.head_depth.clone();
            if self.head_depth == "6" {
                self.head_depth = "90".into();
            }
            changed |= Self::number_field(ui, &tr.tr("feature-hole-angle"), &mut self.head_depth)
                || self.head_depth != before;
        }
        changed
    }

    fn mirror_fields(&mut self, ui: &mut egui::Ui, tr: &Localizer) -> bool {
        let mut changed = self.axis_field(ui, &tr.tr("feature-mirror-plane"), tr);
        if ui
            .checkbox(&mut self.separate, tr.tr("feature-separate"))
            .changed()
        {
            changed = true;
        }
        changed
    }

    /// The offsets of the copies after the first, each one distance on.
    pub(crate) fn more_copies(&self) -> Vec<Value> {
        let Kind::Copy { .. } = self.kind else {
            return Vec::new();
        };
        let count = self.copies.trim().parse::<u32>().unwrap_or(1).min(200);
        let (_, args) = self.command();
        (2..=count)
            .filter_map(|k| {
                let mut args = args.clone();
                let offset = args["offset"].get_mut(self.world_axis.min(2))?;
                *offset = json!(match offset.as_f64() {
                    Some(mm) => json!(mm * f64::from(k)),
                    None => json!(format!("({})*{k}", offset.as_str()?)),
                });
                Some(args)
            })
            .collect()
    }

    fn pattern_fields(&mut self, ui: &mut egui::Ui, tr: &Localizer) -> bool {
        let mut changed = false;
        let along = self.along.is_some();
        ui.horizontal_wrapped(|ui| {
            if ui
                .selectable_label(!self.circular && !along, tr.tr("feature-pattern-row"))
                .clicked()
            {
                (self.circular, self.along, changed) = (false, None, true);
            }
            if ui
                .selectable_label(self.circular && !along, tr.tr("feature-pattern-round"))
                .clicked()
            {
                // Round the vertical axis unless one was chosen.
                if self.world_axis == 0 {
                    self.world_axis = 2;
                }
                (self.circular, self.along, changed) = (true, None, true);
            }
            if ui
                .selectable_label(along, tr.tr("feature-pattern-along"))
                .clicked()
                && !along
            {
                (self.along, changed) = (self.paths.last().copied(), true);
                if self.along.is_none() {
                    self.no_path = true;
                }
            }
        });
        if let Some(path) = &mut self.along {
            let before = *path;
            let label = ui.label(tr.tr("feature-path"));
            let names = &self.names;
            let name = |id: StepId| sketch_name(names, tr, id);
            egui::ComboBox::from_id_salt("pattern-path")
                .selected_text(name(*path))
                .show_ui(ui, |ui| {
                    for &id in &self.paths {
                        ui.selectable_value(path, id, name(id));
                    }
                })
                .response
                .labelled_by(label.id);
            changed |= *path != before;
            ui.weak(tr.tr("feature-path-click"));
            changed |= Self::number_field(ui, &tr.tr("feature-count"), &mut self.count);
            let unit = crate::units::unit_name(tr, self.units);
            changed |=
                Self::length_field(ui, &tr.tr("feature-pattern-pitch"), &mut self.depth, &unit);
            changed |= Self::number_field(ui, &tr.tr("feature-pattern-turn"), &mut self.head_size);
            return changed;
        }
        if self.no_path {
            ui.weak(tr.tr("feature-needs-path"));
        }
        let label = if self.circular {
            tr.tr("feature-pattern-axis")
        } else {
            tr.tr("feature-pattern-direction")
        };
        changed |= self.axis_field(ui, &label, tr);
        changed |= Self::number_field(ui, &tr.tr("feature-count"), &mut self.count);
        changed |= if self.circular {
            Self::number_field(ui, &tr.tr("feature-degrees"), &mut self.degrees)
        } else {
            Self::length_field(
                ui,
                &tr.tr("feature-spacing"),
                &mut self.distance,
                &crate::units::unit_name(tr, self.units),
            )
        };
        changed
    }

    /// The fields of a sheet metal card. Empty radius, inset and gap fields
    /// take the sheet's values, written as a hint in them.
    fn sheet_fields(&mut self, ui: &mut egui::Ui, palette: &Palette, tr: &Localizer) -> bool {
        let unit = crate::units::unit_name(tr, self.units);
        let mut changed = false;
        let optional = |ui: &mut egui::Ui, label: &str, text: &mut String, hint: &str| -> bool {
            let label = ui.label(label);
            ui.horizontal(|ui| {
                let r = ui
                    .add(
                        egui::TextEdit::singleline(text)
                            .hint_text(hint)
                            .desired_width(120.0),
                    )
                    .labelled_by(label.id);
                ui.label(&unit);
                r.changed()
            })
            .inner
        };
        match self.kind.clone() {
            Kind::SheetBase => {
                changed |=
                    Self::length_field(ui, &tr.tr("feature-thickness"), &mut self.distance, &unit);
                changed |= optional(
                    ui,
                    &tr.tr("sheet-radius"),
                    &mut self.head_size,
                    &tr.tr("sheet-as-thickness"),
                );
                ui.label(tr.tr("sheet-material"));
                ui.horizontal_wrapped(|ui| {
                    for (i, m) in MATERIALS.iter().enumerate() {
                        let text = tr.tr(material_key(m));
                        if sheet_chip(ui, palette, &text, self.head == i).clicked()
                            && self.head != i
                        {
                            self.head = i;
                            changed = true;
                        }
                    }
                });
            }
            Kind::Flange { hem: false, .. } => {
                changed |=
                    Self::length_field(ui, &tr.tr("sheet-length"), &mut self.distance, &unit);
                changed |= Self::number_field(ui, &tr.tr("feature-degrees"), &mut self.degrees);
                changed |= optional(
                    ui,
                    &tr.tr("sheet-radius"),
                    &mut self.head_size,
                    &tr.tr("sheet-as-sheet"),
                );
                changed |= optional(ui, &tr.tr("sheet-inset"), &mut self.depth, "0");
                changed |= ui.checkbox(&mut self.flip, tr.tr("sheet-down")).changed();
            }
            Kind::Flange { hem: true, .. } => {
                changed |=
                    Self::length_field(ui, &tr.tr("sheet-length"), &mut self.distance, &unit);
                changed |= optional(
                    ui,
                    &tr.tr("sheet-gap"),
                    &mut self.head_depth,
                    &tr.tr("sheet-as-thickness"),
                );
                changed |= ui.checkbox(&mut self.flip, tr.tr("sheet-down")).changed();
            }
            Kind::Fold { .. } => {
                changed |= Self::number_field(ui, &tr.tr("feature-degrees"), &mut self.degrees);
                changed |= optional(
                    ui,
                    &tr.tr("sheet-radius"),
                    &mut self.head_size,
                    &tr.tr("sheet-as-sheet"),
                );
                changed |= ui
                    .checkbox(&mut self.flip, tr.tr("sheet-fold-other"))
                    .changed();
            }
            Kind::SheetCut { .. } => {
                ui.label(tr.tr("sheet-cut-hint"));
            }
            _ => {}
        }
        changed
    }

    fn extrude_fields(&mut self, ui: &mut egui::Ui, tr: &Localizer) -> bool {
        let mut changed = false;
        // Nothing moves when "through all" is switched: the distance stays
        // where it was, dimmed, and the line under it changes its question.
        let through = self.through;
        ui.add_enabled_ui(!through, |ui| {
            changed |= Self::length_field(
                ui,
                &tr.tr("feature-distance"),
                &mut self.distance,
                &crate::units::unit_name(tr, self.units),
            );
        });
        changed |= if through {
            ui.checkbox(&mut self.flip, tr.tr("feature-flip")).changed()
        } else {
            ui.checkbox(&mut self.symmetric, tr.tr("feature-symmetric"))
                .changed()
        };
        changed |= Self::length_field(
            ui,
            &tr.tr("feature-start-offset"),
            &mut self.offset,
            &crate::units::unit_name(tr, self.units),
        );
        changed |= ui
            .checkbox(&mut self.through, tr.tr("feature-through-all"))
            .on_hover_text(tr.tr("feature-through-all-hint"))
            .changed();
        changed
    }

    fn path_fields(&mut self, ui: &mut egui::Ui, tr: &Localizer) -> bool {
        let Kind::Sweep { choices, path } = &mut self.kind else {
            return false;
        };
        let before = *path;
        let label = ui.label(tr.tr("feature-path"));
        let names = &self.names;
        let name = |id: StepId| sketch_name(names, tr, id);
        egui::ComboBox::from_id_salt("feature-path")
            .selected_text(name(*path))
            .show_ui(ui, |ui| {
                for &id in choices.iter() {
                    ui.selectable_value(path, id, name(id));
                }
            })
            .response
            .labelled_by(label.id);
        *path != before
    }

    fn section_fields(&mut self, ui: &mut egui::Ui, tr: &Localizer) -> bool {
        let Kind::Loft { choices, sections } = &mut self.kind else {
            return false;
        };
        ui.label(tr.tr("feature-sections"));
        let mut changed = false;
        for &id in choices.iter() {
            let mut on = sections.contains(&id);
            let name = sketch_name(&self.names, tr, id);
            if ui.checkbox(&mut on, name).changed() {
                if on {
                    sections.push(id);
                    // In the order of the history.
                    sections.sort_by_key(|s| choices.iter().position(|c| c == s));
                } else {
                    sections.retain(|s| *s != id);
                }
                changed = !sections.is_empty();
            }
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
        ui.weak(tr.tr("feature-axis-click"));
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

/// A choice shown as a rounded chip, filled with the accent when chosen.
fn sheet_chip(ui: &mut egui::Ui, palette: &Palette, text: &str, on: bool) -> egui::Response {
    let (fill, color, stroke) = if on {
        (palette.accent, palette.on_accent, palette.accent)
    } else {
        (palette.surface, palette.text, palette.border)
    };
    let button = egui::Button::new(egui::RichText::new(text).color(color).size(12.5))
        .fill(fill)
        .stroke(egui::Stroke::new(1.0, stroke))
        .corner_radius(12.0)
        .min_size(egui::vec2(0.0, 24.0));
    let response = ui.add(button);
    let name = text.to_owned();
    response.widget_info(|| egui::WidgetInfo::selected(egui::Role::Tab, true, on, &name));
    response
}

fn material_key(material: &str) -> &'static str {
    match material {
        "aluminium" => "sheet-material-aluminium",
        "stainless" => "sheet-material-stainless",
        "copper" => "sheet-material-copper",
        _ => "sheet-material-steel",
    }
}

/// Where a card just opened says its first field is still to take the
/// keyboard.
const FRESH: &str = "feature-card-fresh";

/// A text field of a card. The first one of a card just opened is focused
/// with all of it selected.
fn field(ui: &mut egui::Ui, edit: egui::TextEdit<'_>) -> egui::Response {
    let id = egui::Id::unique(FRESH);
    let first = ui.data_mut(|d| d.remove_temp::<bool>(id)).unwrap_or(false);
    let mut shown = edit.show(ui);
    if first {
        shown.response.request_focus();
        shown
            .state
            .cursor
            .set_char_range(Some(egui::text::CCursorRange::select_all(&shown.galley)));
        shown.state.clone().store(ui.ctx(), shown.response.id);
    }
    shown.response.response
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lengths_are_typed_in_the_document_units() {
        let card = FeatureCard::new(
            Kind::Fillet {
                body: StepId(1),
                edges: vec![],
            },
            StepId(0),
            vec![],
            None,
        )
        .with_units(shapeit_document::Units::Cm);
        // The starting radius keeps its size: 1 mm is 0.1 cm.
        assert_eq!(card.distance, "0.1");
        let mut card = card;
        card.distance = "0,4".into();
        let (_, args) = card.command();
        assert!((args["radius"].as_f64().unwrap_or(0.0) - 4.0).abs() < 1e-9);
        // An expression with variables is left to the document.
        card.distance = "r + 1".into();
        assert_eq!(card.command().1["radius"], json!("r + 1"));
    }

    #[test]
    fn values_become_the_command() {
        let mut card = FeatureCard::new(Kind::Extrude, StepId(2), vec![[1.0, 2.0]], None);
        card.distance = "12,5".into();
        card.symmetric = true;
        card.combine = Combine::Cut;
        let (name, args) = card.command();
        assert_eq!(name, "model.extrude");
        assert_eq!(
            args,
            json!({"sketch": "s2", "combine": "cut", "regions": [[1.0, 2.0]],
                   "distance": 12.5, "direction": "symmetric"})
        );
        let card = FeatureCard::new(Kind::Revolve, StepId(1), vec![], Some("c4".into()));
        let (name, args) = card.command();
        assert_eq!(name, "model.revolve");
        assert_eq!(args["axis"], "c4");
        assert_eq!(args["degrees"], "360");
        assert!(args.get("regions").is_none());
        let card = FeatureCard::new(
            Kind::Chamfer {
                body: StepId(3),
                edges: vec![[1.0, 0.0, 2.0]],
            },
            StepId(0),
            vec![],
            None,
        );
        let (name, args) = card.command();
        assert_eq!(name, "model.chamfer");
        assert_eq!(
            args,
            json!({"body": "b3", "edges": [[1.0, 0.0, 2.0]], "distance": 1.0})
        );
        let mut card = FeatureCard::new(Kind::Pattern { body: StepId(1) }, StepId(0), vec![], None);
        card.circular = true;
        card.world_axis = 2;
        card.count = "6".into();
        assert_eq!(
            card.command(),
            (
                "model.pattern_circular",
                json!({"body": "b1", "axis": [0.0, 0.0, 1.0], "count": "6", "degrees": "360"})
            )
        );
        let mut card = FeatureCard::new(Kind::Mirror { body: StepId(1) }, StepId(0), vec![], None);
        card.separate = true;
        assert_eq!(
            card.command().1,
            json!({"body": "b1", "normal": [1.0, 0.0, 0.0], "separate": true})
        );
    }
}
