//! What a document is: a list of steps. Geometry is never stored as the
//! truth; it is rebuilt from the steps (see `regen`).

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use shapeit_core::{Boolean, Primitive};

/// The schema of `document.json`. Raised whenever its meaning changes;
/// `file::migrate` brings older files up to it.
pub const SCHEMA: u32 = 1;

/// Step ids stay below 2⁵³, so every JSON reader gets them exact.
pub const MAX_ID: u64 = 1 << 53;

/// A step of the history. A body is known by the id of the step that made
/// it, so steps can refer to bodies made before them.
/// A number that was not given, and is not written to the file.
pub(crate) fn none(value: &f64) -> bool {
    *value == 0.0
}

/// Scaling is even unless told otherwise.
pub(crate) fn every_axis() -> [bool; 3] {
    [true; 3]
}

fn is_every_axis(axes: &[bool; 3]) -> bool {
    *axes == every_axis()
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct StepId(pub u64);

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "op", rename_all = "snake_case")]
pub enum Operation {
    /// Makes a new body.
    Primitive { primitive: Primitive, at: [f64; 3] },
    /// Changes `target`; the tools are used up unless `keep_tools`.
    Boolean {
        operation: Boolean,
        target: StepId,
        tools: Vec<StepId>,
        #[serde(default)]
        keep_tools: bool,
    },
    /// Moves bodies.
    Move {
        bodies: Vec<StepId>,
        offset: [f64; 3],
    },
    /// Turns bodies by `degrees` about the line through `about` along
    /// `axis` (right-hand rule).
    Rotate {
        bodies: Vec<StepId>,
        about: [f64; 3],
        axis: [f64; 3],
        degrees: f64,
    },
    /// Makes bodies `factor` times larger about the point `about`.
    Scale {
        bodies: Vec<StepId>,
        about: [f64; 3],
        factor: f64,
        /// The axes scaled; the others stay as they are.
        #[serde(default = "every_axis", skip_serializing_if = "is_every_axis")]
        axes: [bool; 3],
    },
    /// A copy of `body` moved by `offset`: a new body.
    Copy {
        body: StepId,
        offset: [f64; 3],
        /// The copy keeps the shape of `body` when that changes later.
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        linked: bool,
    },
    /// Cuts `body` by the plane through `origin` with `normal`: the body
    /// keeps the side the normal points to, the other side is a new body.
    Split {
        body: StepId,
        origin: [f64; 3],
        normal: [f64; 3],
    },
    /// Removes bodies.
    Delete { bodies: Vec<StepId> },
    /// A construction plane; makes no body.
    Plane { plane: shapeit_sketch::SketchPlane },
    /// A construction axis through `origin` along `direction` (unit);
    /// makes no body.
    Axis {
        origin: [f64; 3],
        direction: [f64; 3],
    },
    /// A sketch on a plane; makes no body. Its sketch commands change this
    /// step in place.
    Sketch { sketch: shapeit_sketch::Sketch },
    /// A sketch in space (lines, arcs and splines anywhere).
    SpaceSketch {
        sketch: shapeit_sketch::space::Sketch3,
    },
    /// Regions of a sketch pulled along its normal.
    Extrude {
        sketch: StepId,
        /// A point inside each region; empty: every region.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        regions: Vec<[f64; 2]>,
        extent: shapeit_core::Extent,
        /// How far from the sketch plane, along its normal, the sweep
        /// begins.
        #[serde(default, skip_serializing_if = "no_offset")]
        offset: f64,
        #[serde(default)]
        combine: crate::features::Combine,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        target: Option<StepId>,
    },
    /// Regions of a sketch carried along the curves of another sketch.
    Sweep {
        sketch: StepId,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        regions: Vec<[f64; 2]>,
        /// A sketch (on a plane or in space) whose curves make one chain.
        path: StepId,
        /// Above zero: a round tube of this outer diameter runs along the
        /// path, and no profile of a sketch is carried.
        #[serde(default, skip_serializing_if = "crate::model::none")]
        diameter: f64,
        /// The wall of that tube; zero makes a rod.
        #[serde(default, skip_serializing_if = "crate::model::none")]
        wall: f64,
        #[serde(default)]
        combine: crate::features::Combine,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        target: Option<StepId>,
    },
    /// A region of a sketch joined through one region of each sketch in
    /// `sections`, in order.
    Loft {
        sketch: StepId,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        regions: Vec<[f64; 2]>,
        sections: Vec<StepId>,
        #[serde(default)]
        combine: crate::features::Combine,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        target: Option<StepId>,
    },
    /// Regions of a sketch turned about an axis in it.
    Revolve {
        sketch: StepId,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        regions: Vec<[f64; 2]>,
        axis: crate::features::Axis,
        degrees: f64,
        #[serde(default)]
        combine: crate::features::Combine,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        target: Option<StepId>,
    },
    /// Edges of a body rounded or bevelled; each edge by a point on it.
    Fillet {
        body: StepId,
        edges: Vec<[f64; 3]>,
        /// The radius, or for a chamfer the setback along each face.
        radius: f64,
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        chamfer: bool,
    },
    /// `body` replaced by a mesh made from it: a lattice or a relief.
    Process {
        body: StepId,
        #[serde(flatten)]
        process: crate::process::Process,
    },
    /// A body hollowed to walls of `thickness`, open at the faces nearest
    /// the points of `open`.
    Shell {
        body: StepId,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        open: Vec<[f64; 3]>,
        thickness: f64,
    },
    /// Parts moved to where their mates put them (plan phase 13).
    Mate {
        bodies: Vec<StepId>,
        mates: Vec<crate::assembly::MateRef>,
    },
    /// A pipe or cable along points (plan Д-27).
    Route {
        points: Vec<[f64; 3]>,
        diameter: f64,
        #[serde(default)]
        wall: f64,
        #[serde(default)]
        bend: f64,
    },
    /// A smooth body from a cage of faces (plan phase 16).
    Subd { cage: shapeit_subd::Cage },
    /// A wall on the line from `from` to `to`, standing on `from[2]`
    /// (plan phase 14).
    Wall {
        from: [f64; 3],
        to: [f64; 3],
        height: f64,
        thickness: f64,
    },
    /// A door or window: cut out of the wall step `wall`, its leaf or pane
    /// being the body of this step.
    Opening {
        wall: StepId,
        door: bool,
        offset: f64,
        width: f64,
        height: f64,
        #[serde(default)]
        sill: f64,
    },
    /// A floor slab under the outline.
    Slab {
        points: Vec<[f64; 3]>,
        thickness: f64,
    },
    /// A gable roof over the rectangle between two corners.
    Roof {
        from: [f64; 3],
        to: [f64; 3],
        pitch: f64,
        overhang: f64,
    },
    /// A straight flight of stairs.
    Stair {
        from: [f64; 3],
        to: [f64; 3],
        width: f64,
        riser: f64,
    },
    /// The flat face of `body` at `at` moved along its outward normal by
    /// `distance`: pulled out (positive) or pushed in (negative).
    PushPull {
        body: StepId,
        at: [f64; 3],
        distance: f64,
    },
    /// Faces of `body`, each by a point on it, moved along their outward
    /// normals by `distance`; a round face changes its radius.
    OffsetFaces {
        body: StepId,
        faces: Vec<[f64; 3]>,
        distance: f64,
    },
    /// Round holes of `body`, each by a point on its wall, filled.
    DeleteFaces { body: StepId, faces: Vec<[f64; 3]> },
    /// The round hole of `body` with a point of its wall at `face`, moved
    /// across its axis.
    MoveHole {
        body: StepId,
        face: [f64; 3],
        by: [f64; 3],
    },
    /// A face, edge or corner of `body` found at `at`, moved by itself
    /// with what touches it.
    MoveElement {
        body: StepId,
        element: shapeit_core::reshape::Element,
        at: [f64; 3],
        by: [f64; 3],
    },
    /// Flat faces of `body` standing along `pull`, tilted inwards by
    /// `degrees` about their lowest edge (or highest, with `top`).
    Draft {
        body: StepId,
        faces: Vec<[f64; 3]>,
        degrees: f64,
        pull: [f64; 3],
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        top: bool,
    },
    /// A hole drilled square into the flat face of `body` at `at`.
    Hole {
        body: StepId,
        at: [f64; 3],
        hole: shapeit_core::Hole,
    },
    /// A metric thread on the wall of a hole or on a rod of `body`, named
    /// by a point on it.
    Thread {
        body: StepId,
        face: [f64; 3],
        diameter: f64,
        pitch: f64,
        /// How far it runs; none: the whole face.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        length: Option<f64>,
        /// Starts at the other end of the face.
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        flip: bool,
        /// The turns are cut into the body; else the thread is only noted.
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        real: bool,
        /// Play left across real turns, for printed parts.
        #[serde(default, skip_serializing_if = "no_gap")]
        gap: f64,
    },
    /// A body reflected in a plane: joined to the body, or a new body.
    Mirror {
        body: StepId,
        origin: [f64; 3],
        normal: [f64; 3],
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        separate: bool,
    },
    /// Copies of a body joined into it.
    Pattern {
        body: StepId,
        pattern: crate::features::Pattern,
    },
    /// A new body: an engineering part of the library by its id, with its
    /// parameters as given (the rest take their defaults), moved to `at`.
    Part {
        part: String,
        #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
        params: BTreeMap<String, serde_json::Value>,
        at: [f64; 3],
    },
    /// A new body: a blank of the user (plan Д-4) with its parameters set.
    /// `source` is the blank's document as it was when put in.
    Blank {
        name: String,
        #[serde(deserialize_with = "crate::blanks::embedded")]
        source: Box<Document>,
        params: BTreeMap<String, f64>,
        at: [f64; 3],
    },
    /// A new body: a Rhai script (plan Д-15) run with its parameters set;
    /// `declared` keeps the parameters it asked for, for the card.
    Script {
        name: String,
        code: String,
        params: BTreeMap<String, f64>,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        declared: Vec<crate::scripts::ParamDecl>,
        api: u32,
    },
    /// A new body: bars of profile `section` along the lines of the sketch
    /// in space `sketch`, mitred where two meet (plan Д-21).
    Frame {
        sketch: StepId,
        section: String,
        /// Turn of the section about each bar, degrees.
        #[serde(default, skip_serializing_if = "no_turn")]
        rotation: f64,
    },
    /// A body as it was built, in place of the steps that built it.
    Fixed {
        /// [`shapeit_core::body::Body::to_bytes`] in base64.
        data: String,
    },
    /// A new body read from a file and kept in the document (phase 7).
    Import {
        name: String,
        data: crate::import::Imported,
    },
    /// Points of a scan shown under the model (Д-37); no body, no mass.
    /// `points` are packed as in [`crate::import::pack_points`].
    Scan { name: String, points: String },
    /// A new body: the box (or, `lid`, its lid) of an enclosure around a
    /// printed circuit board (Д-3).
    Enclosure {
        board: shapeit_library::enclosure::BoardShape,
        params: shapeit_library::enclosure::Params,
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        lid: bool,
    },
    /// A new sheet metal body: its base wall from regions of a sketch on
    /// the side of the sketch's normal (phase 8).
    SheetBase {
        sketch: StepId,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        regions: Vec<[f64; 2]>,
        gauge: shapeit_sheetmetal::Gauge,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        material: Option<String>,
    },
    /// A flange (or, at 180°, a hem) on the sheet edge nearest `at`.
    Flange {
        body: StepId,
        at: [f64; 3],
        flange: shapeit_sheetmetal::Flange,
    },
    /// A wall of the sheet folded along the line `from` → `to`.
    Fold {
        body: StepId,
        from: [f64; 3],
        to: [f64; 3],
        degrees: f64,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        radius: Option<f64>,
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        flip: bool,
    },
    /// Regions of a sketch on a wall cut through the sheet.
    SheetCut {
        body: StepId,
        sketch: StepId,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        regions: Vec<[f64; 2]>,
    },
}

#[allow(clippy::trivially_copy_pass_by_ref)]
fn no_turn(v: &f64) -> bool {
    *v == 0.0
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Step {
    pub id: StepId,
    pub operation: Operation,
    /// Skipped when the model is rebuilt.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub suppressed: bool,
    /// The command the step was made from, when an argument of it is an
    /// expression with variables; the step is made again from it when a
    /// variable changes.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source: Option<crate::variables::Source>,
    /// Why the command no longer works with the variables as they are;
    /// worked out again on loading.
    #[serde(skip)]
    pub binding_error: Option<String>,
}

/// How a body is shown; kept apart from the steps so hiding one is not a
/// step of the history.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct BodyLook {
    /// Empty: the default name, "Body N".
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub name: String,
    /// The number of a copy in its family, kept so that deleting another
    /// copy does not rename this one; 0: not a copy.
    #[serde(default, skip_serializing_if = "no_copy")]
    pub copy: u32,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub hidden: bool,
    /// Not picked in the view and not changed, until thawed.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub frozen: bool,
    /// Fixed where it is: not moved, turned or scaled.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub pinned: bool,
    /// Drawn half clear, so that what is inside or behind shows through.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub see_through: bool,
    /// Group in the list of objects; empty: none.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub folder: String,
    /// The body this one goes along with when that is moved.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub parent: Option<StepId>,
    /// The material's id (plan phase 9); empty: the default one.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub material: String,
    /// An sRGB colour painted over the material's own.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub colour: Option<[u8; 3]>,
    /// The printer's extruder, 1-based; 0: the first (plan Д-17).
    #[serde(default, skip_serializing_if = "no_extruder")]
    pub extruder: u8,
    /// What the body does in a print (plan Д-18).
    #[serde(default, skip_serializing_if = "PrintRole::is_part")]
    pub print: PrintRole,
}

fn no_copy(copy: &u32) -> bool {
    *copy == 0
}

fn no_extruder(extruder: &u8) -> bool {
    *extruder == 0
}

/// A body is printed, or only tells the slicer something about what is.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PrintRole {
    #[default]
    Part,
    Modifier,
    SupportBlocker,
    SupportEnforcer,
}

impl PrintRole {
    pub const ALL: [PrintRole; 4] = [
        PrintRole::Part,
        PrintRole::Modifier,
        PrintRole::SupportBlocker,
        PrintRole::SupportEnforcer,
    ];

    pub fn is_part(&self) -> bool {
        *self == PrintRole::Part
    }
}

/// How the realistic view lights the model (plan phase 9).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Scene {
    /// A built-in environment ("studio") or a person's own ("user:name").
    pub environment: String,
    /// Exposure in stops: 0 as it is, +1 twice as bright.
    #[serde(default)]
    pub exposure: f32,
    /// Turns the environment about the vertical, degrees.
    #[serde(default)]
    pub rotation: f32,
}

impl Default for Scene {
    fn default() -> Self {
        Scene {
            environment: "studio".into(),
            exposure: 0.0,
            rotation: 0.0,
        }
    }
}

impl Scene {
    pub fn is_default(&self) -> bool {
        *self == Scene::default()
    }
}

/// Something a person can select and name in a selection set.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Reference {
    Body { body: StepId },
    Face { body: StepId, face: usize },
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Document {
    pub steps: Vec<Step>,
    #[serde(default)]
    pub looks: BTreeMap<StepId, BodyLook>,
    /// Names the user gave steps of the history.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub step_names: BTreeMap<StepId, String>,
    /// Named selection sets.
    #[serde(default)]
    pub selections: BTreeMap<String, Vec<Reference>>,
    /// The units sizes are shown and typed in; the model is always in
    /// millimetres.
    #[serde(default, skip_serializing_if = "Units::is_default")]
    pub units: Units,
    /// Sizes pinned to the model; like looks, not steps of the history.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub pins: Vec<Pin>,
    /// The history is rolled back to just after this step: the steps after
    /// it are kept but not built, and new steps go in after it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rollback: Option<StepId>,
    /// Configurations: rows of variable values (plan phase 5).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub table: Option<crate::design_table::DesignTable>,
    /// Design variants (Д-36); empty when there is only the history.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub variants: Vec<crate::variants::Variant>,
    /// The variant in use; 0 when there are none.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub variant: u32,
    /// Named snapshots of the document (plan phase 5).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub versions: Vec<crate::versions::Version>,
    /// Checks the model must pass (plan phase 5).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub requirements: Vec<crate::requirements::Requirement>,
    /// Named values steps can use (plan phase 5).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub variables: Vec<crate::variables::Variable>,
    /// Set when this document is a blank of the user (plan Д-4).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub blank: Option<crate::blanks::BlankInfo>,
    /// Copies of the person's own materials the bodies use, so the file
    /// looks the same on another computer (plan phase 9).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub materials: Vec<shapeit_materials::Material>,
    /// How the model is drawn (plan phase 11); the views follow it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub drawing: Option<shapeit_drawing::Spec>,
    /// How the part is machined (plan phase 15); the toolpaths follow it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub machining: Option<shapeit_cam::Job>,
    /// The strength study of one body (plan phase 17).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub study: Option<shapeit_topopt::Study>,
    /// The lighting of the realistic view.
    #[serde(default, skip_serializing_if = "Scene::is_default")]
    pub scene: Scene,
    next_id: u64,
}

/// A size left on the model: of one part, or the gap between two.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Pin {
    pub parts: Vec<PinPart>,
}

/// A part a pinned size is of: found again after a rebuild as the part of
/// this kind of the body nearest to `at`.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct PinPart {
    pub body: StepId,
    pub kind: PartKind,
    pub at: [f64; 3],
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PartKind {
    Face,
    Edge,
    Vertex,
}

/// Units of length a document is shown in.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Units {
    #[default]
    Mm,
    Cm,
    M,
    In,
}

impl Units {
    pub const ALL: [Units; 4] = [Units::Mm, Units::Cm, Units::M, Units::In];

    fn is_default(&self) -> bool {
        *self == Units::Mm
    }

    /// Millimetres in one unit.
    pub fn millimetres(self) -> f64 {
        match self {
            Units::Mm => 1.0,
            Units::Cm => 10.0,
            Units::M => 1000.0,
            Units::In => 25.4,
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Units::Mm => "mm",
            Units::Cm => "cm",
            Units::M => "m",
            Units::In => "in",
        }
    }

    pub fn parse(text: &str) -> Option<Units> {
        Units::ALL.into_iter().find(|u| u.name() == text.trim())
    }
}

impl Default for Document {
    fn default() -> Self {
        Self {
            steps: Vec::new(),
            looks: BTreeMap::new(),
            step_names: BTreeMap::new(),
            selections: BTreeMap::new(),
            units: Units::Mm,
            pins: Vec::new(),
            variables: Vec::new(),
            rollback: None,
            requirements: Vec::new(),
            versions: Vec::new(),
            variants: Vec::new(),
            variant: 0,
            table: None,
            blank: None,
            materials: Vec::new(),
            drawing: None,
            machining: None,
            study: None,
            scene: Scene::default(),
            next_id: 1,
        }
    }
}

/// What a step that made a new body was copied from.
fn copied_from(operation: &Operation) -> Option<StepId> {
    match operation {
        Operation::Copy { body, .. }
        | Operation::Mirror {
            body,
            separate: true,
            ..
        } => Some(*body),
        _ => None,
    }
}

impl Document {
    pub fn new() -> Self {
        Self::default()
    }

    /// Appends a step and returns its id.
    pub fn push(&mut self, operation: Operation) -> StepId {
        self.push_from(operation, None)
    }

    /// Appends a step that keeps the command it came from, if any.
    pub fn push_from(
        &mut self,
        operation: Operation,
        source: Option<crate::variables::Source>,
    ) -> StepId {
        let id = self.fresh_id();
        let step = Step {
            id,
            operation,
            suppressed: false,
            source,
            binding_error: None,
        };
        match self.built_until() {
            Some(at) if at < self.steps.len() => {
                self.steps.insert(at, step);
                self.rollback = Some(id);
            }
            _ => {
                self.steps.push(step);
                self.rollback = None;
            }
        }
        self.number_copies();
        id
    }

    /// The body that the copy `id` is named after: what it was copied from,
    /// back to the first one that is no copy or has a name of its own.
    pub fn copy_root(&self, mut id: StepId) -> StepId {
        let named = |id: StepId| self.looks.get(&id).is_some_and(|l| !l.name.is_empty());
        let mut first = true;
        while (first || !named(id))
            && let Some(body) = self.step(id).and_then(|s| copied_from(&s.operation))
        {
            if body == id {
                break;
            }
            id = body;
            first = false;
        }
        id
    }

    /// Gives each copy that has none the next number of its family. A copy
    /// with a name of its own shows no number, so it takes none up.
    pub fn number_copies(&mut self) {
        let copies: Vec<StepId> = self
            .steps
            .iter()
            .filter(|s| copied_from(&s.operation).is_some())
            .map(|s| s.id)
            .filter(|id| self.looks.get(id).is_none_or(|l| l.name.is_empty()))
            .collect();
        let mut last: BTreeMap<StepId, u32> = BTreeMap::new();
        for &id in &copies {
            let number = self.looks.get(&id).map_or(0, |l| l.copy);
            let most = last.entry(self.copy_root(id)).or_insert(1);
            *most = (*most).max(number);
        }
        for id in copies {
            if self.looks.get(&id).is_some_and(|l| l.copy != 0) {
                continue;
            }
            let most = last.entry(self.copy_root(id)).or_insert(1);
            *most += 1;
            let number = *most;
            self.look_mut(id).copy = number;
        }
    }

    /// A step id not used yet.
    pub(crate) fn fresh_id(&mut self) -> StepId {
        let id = StepId(self.next_id.max(1));
        self.next_id = id.0 + 1;
        id
    }

    pub(crate) fn next_step_id(&self) -> u64 {
        self.next_id
    }

    /// Makes the next step id at least `at_least`.
    pub(crate) fn bump_next_id(&mut self, at_least: u64) {
        self.next_id = self.next_id.max(at_least);
    }

    /// How many steps from the start are built: all, unless rolled back.
    pub fn built_until(&self) -> Option<usize> {
        let marker = self.rollback?;
        self.steps
            .iter()
            .position(|s| s.id == marker)
            .map(|i| i + 1)
    }

    /// Rolls the history back to just after step `id`; `None` or the last
    /// step: all steps are built.
    pub fn roll_back_to(&mut self, id: Option<StepId>) {
        self.rollback = id
            .filter(|id| self.steps.last().map(|s| s.id) != Some(*id) && self.step(*id).is_some());
    }

    /// Removes step `id`. Later steps that used what it made fail until it
    /// is back; returns false if there is no such step.
    pub fn delete_step(&mut self, id: StepId) -> bool {
        let Some(at) = self.steps.iter().position(|s| s.id == id) else {
            return false;
        };
        self.steps.remove(at);
        self.step_names.remove(&id);
        if self.rollback == Some(id) {
            let before = at
                .checked_sub(1)
                .and_then(|i| self.steps.get(i))
                .map(|s| s.id);
            self.roll_back_to(before);
        }
        true
    }

    /// Takes step `id` to the place where `onto` stands. Returns false if
    /// either is missing or nothing moves.
    pub fn move_step(&mut self, id: StepId, onto: StepId) -> bool {
        let place = |id| self.steps.iter().position(|s| s.id == id);
        let (Some(from), Some(to)) = (place(id), place(onto)) else {
            return false;
        };
        if from == to {
            return false;
        }
        let step = self.steps.remove(from);
        self.steps.insert(to, step);
        true
    }

    /// The bodies step `id` makes or works on.
    pub fn touched(&self, id: StepId) -> Vec<StepId> {
        fn collect(value: &serde_json::Value, named: bool, out: &mut Vec<StepId>) {
            match value {
                serde_json::Value::Object(fields) => {
                    for (key, v) in fields {
                        let named = matches!(key.as_str(), "body" | "bodies" | "target" | "tools");
                        collect(v, named, out);
                    }
                }
                serde_json::Value::Array(all) => {
                    for v in all {
                        collect(v, named, out);
                    }
                }
                _ => {
                    if let Some(n) = value.as_u64().filter(|_| named) {
                        out.push(StepId(n));
                    }
                }
            }
        }
        let mut out = vec![id];
        if let Some(step) = self.step(id)
            && let Ok(value) = serde_json::to_value(&step.operation)
        {
            collect(&value, false, &mut out);
        }
        out
    }

    /// Suppresses or brings back step `id`.
    pub fn set_suppressed(&mut self, id: StepId, suppressed: bool) -> bool {
        match self.steps.iter_mut().find(|s| s.id == id) {
            Some(step) => {
                step.suppressed = suppressed;
                true
            }
            None => false,
        }
    }

    /// Puts `operation` in place of step `id`'s; false if there is none.
    pub fn replace(&mut self, id: StepId, operation: Operation) -> bool {
        let Some(step) = self.steps.iter_mut().find(|s| s.id == id) else {
            return false;
        };
        let before = std::mem::replace(&mut step.operation, operation);
        if let Operation::Sketch { sketch: old } = before
            && let Operation::Sketch { sketch: new } = &step.operation
            && old != *new
        {
            let new = new.clone();
            self.follow_regions(id, &old, &new);
        }
        true
    }

    /// A step names a region of sketch `id` by a point inside it. When the
    /// curves move, the point goes with the region the same curves bound.
    fn follow_regions(
        &mut self,
        id: StepId,
        old: &shapeit_sketch::Sketch,
        new: &shapeit_sketch::Sketch,
    ) {
        use shapeit_sketch::regions::{self, Region};
        let around = |region: &Region| {
            let mut curves: Vec<_> = region.outer.segments.iter().map(|s| s.curve()).collect();
            curves.sort_unstable();
            curves.dedup();
            curves
        };
        let (was, now) = (regions::regions(old), regions::regions(new));
        for step in &mut self.steps {
            let points = match &mut step.operation {
                Operation::Extrude {
                    sketch, regions, ..
                }
                | Operation::Sweep {
                    sketch, regions, ..
                }
                | Operation::Loft {
                    sketch, regions, ..
                }
                | Operation::Revolve {
                    sketch, regions, ..
                }
                | Operation::SheetBase {
                    sketch, regions, ..
                }
                | Operation::SheetCut {
                    sketch, regions, ..
                } if *sketch == id => regions,
                _ => continue,
            };
            for point in points {
                let Some(curves) = regions::region_at(&was, *point).map(|i| around(&was[i])) else {
                    continue;
                };
                let Some(j) = now.iter().position(|r| around(r) == curves) else {
                    continue;
                };
                if regions::region_at(&now, *point) != Some(j) {
                    *point = now[j].interior_point();
                }
            }
        }
    }

    /// Puts `operation` made from `source` in place of step `id`'s.
    pub fn replace_from(
        &mut self,
        id: StepId,
        operation: Operation,
        source: Option<crate::variables::Source>,
    ) -> bool {
        match self.steps.iter_mut().find(|s| s.id == id) {
            Some(step) => {
                step.operation = operation;
                step.source = source;
                step.binding_error = None;
                true
            }
            None => false,
        }
    }

    pub fn step(&self, id: StepId) -> Option<&Step> {
        self.steps.iter().find(|s| s.id == id)
    }

    /// The name a body is shown with.
    pub fn body_name(&self, body: StepId) -> String {
        match self.looks.get(&body) {
            Some(look) if !look.name.is_empty() => look.name.clone(),
            _ => format!("Body {}", body.0),
        }
    }

    pub fn look_mut(&mut self, body: StepId) -> &mut BodyLook {
        self.looks.entry(body).or_default()
    }

    /// The material of `body`: its own, or the default one.
    pub fn material_of(&self, body: StepId) -> &shapeit_materials::Material {
        let id = self
            .looks
            .get(&body)
            .map(|l| l.material.as_str())
            .filter(|m| !m.is_empty())
            .unwrap_or(shapeit_materials::DEFAULT);
        shapeit_materials::resolve(id, &self.materials)
    }

    /// How `body` looks: its material's look, with the colour painted
    /// over it if there is one.
    pub fn appearance(&self, body: StepId) -> shapeit_materials::Look {
        let mut look = self.material_of(body).look;
        if let Some(colour) = self.looks.get(&body).and_then(|l| l.colour) {
            look.colour = colour;
        }
        look
    }

    /// Gives `body` the material `id`, keeping a copy of a person's own
    /// material in the document. A material that does not exist is an
    /// error.
    pub fn set_material(
        &mut self,
        body: StepId,
        id: &str,
        own: &[shapeit_materials::Material],
    ) -> Result<(), String> {
        let id = id.trim();
        if id.is_empty() || id == shapeit_materials::DEFAULT {
            self.look_mut(body).material.clear();
            self.forget_unused_materials();
            return Ok(());
        }
        if shapeit_materials::find(id, &self.materials).is_none() {
            let Some(material) = own.iter().find(|m| m.id == id) else {
                return Err(format!("there is no material \"{id}\""));
            };
            self.materials.push(material.clone());
        }
        self.look_mut(body).material = id.to_string();
        self.forget_unused_materials();
        Ok(())
    }

    /// Drops copies of materials no body uses any more.
    fn forget_unused_materials(&mut self) {
        let used: std::collections::BTreeSet<String> =
            self.looks.values().map(|l| l.material.clone()).collect();
        self.materials.retain(|m| used.contains(&m.id));
    }

    /// Makes `next_id` larger than every step id: a hand-edited or migrated
    /// file must not reuse an id.
    /// Checks a document read from a file and sets the next id past the
    /// largest: step ids are unique, positive and below [`MAX_ID`].
    pub(crate) fn checked(mut self) -> Result<Self, String> {
        let mut seen = std::collections::BTreeSet::new();
        for step in &self.steps {
            if step.id.0 == 0 || step.id.0 >= MAX_ID {
                return Err(format!(
                    "step id {} is outside 1 to {}",
                    step.id.0,
                    MAX_ID - 1
                ));
            }
            if !seen.insert(step.id) {
                return Err(format!("step id {} is used twice", step.id.0));
            }
        }
        let largest = seen.last().map_or(0, |id| id.0);
        self.next_id = self.next_id.clamp(largest + 1, MAX_ID);
        crate::variables::refresh(&mut self);
        Ok(self)
    }
}

#[allow(clippy::trivially_copy_pass_by_ref)]
fn is_zero(n: &u32) -> bool {
    *n == 0
}
/// Whether an offset is not worth writing.
fn no_offset(v: &f64) -> bool {
    *v == 0.0
}

fn no_gap(value: &f64) -> bool {
    *value == 0.0
}
