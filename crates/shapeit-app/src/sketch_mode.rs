//! Sketch mode of the window (FR 4.1): drawing on a sketch's plane with
//! the mouse or the keyboard, snaps, dimensions edited in place and the
//! sketch's status shown with an icon and words, never by colour alone.
//!
//! Every change goes through the document's `sketch.*` commands, the same
//! as MCP and the chat use, so it is one undoable change and is solved and
//! checked the same way.

use eframe::egui;
use serde_json::{Value, json};
use shapeit_document::StepId;
use shapeit_i18n::{Language, Localizer};
use shapeit_render::camera::Camera;
use shapeit_render::glam::{DVec2, DVec3};
use shapeit_settings::SnapSettings;
use shapeit_sketch::regions::{self, segments_of};
use shapeit_sketch::{
    CurveId, DimensionId, Geometry, Measure, PointId, Sketch, Solved, SplineKind, Status, snap,
};
use shapeit_ui_kit::Palette;

use crate::sketch_gizmo::{self, Drag, Grip};

/// What a click does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tool {
    Select,
    Line,
    Rectangle,
    Circle,
    Arc,
    Polygon,
    Point,
    /// Writes text as outlines.
    Text,
    Dimension,
    Trim,
    Construction,
    /// Copies an edge of a body into the sketch.
    Project,
    /// An ellipse: its middle, an end of the long axis, its width.
    Ellipse,
    /// A smooth curve through the points clicked.
    Spline,
}

impl Tool {
    pub const ALL: [Tool; 14] = [
        Tool::Select,
        Tool::Line,
        Tool::Rectangle,
        Tool::Circle,
        Tool::Ellipse,
        Tool::Arc,
        Tool::Spline,
        Tool::Polygon,
        Tool::Point,
        Tool::Text,
        Tool::Dimension,
        Tool::Trim,
        Tool::Construction,
        Tool::Project,
    ];

    pub fn label_key(self) -> &'static str {
        match self {
            Tool::Select => "sketch-tool-select",
            Tool::Line => "sketch-tool-line",
            Tool::Rectangle => "sketch-tool-rectangle",
            Tool::Circle => "sketch-tool-circle",
            Tool::Arc => "sketch-tool-arc",
            Tool::Polygon => "sketch-tool-polygon",
            Tool::Point => "sketch-tool-point",
            Tool::Text => "sketch-tool-text",
            Tool::Dimension => "sketch-tool-dimension",
            Tool::Trim => "sketch-tool-trim",
            Tool::Construction => "sketch-tool-construction",
            Tool::Project => "sketch-tool-project",
            Tool::Ellipse => "sketch-tool-ellipse",
            Tool::Spline => "sketch-tool-spline",
        }
    }

    /// The key that takes the tool.
    pub fn key(self) -> egui::Key {
        match self {
            Tool::Select => egui::Key::S,
            Tool::Line => egui::Key::L,
            Tool::Rectangle => egui::Key::R,
            Tool::Circle => egui::Key::C,
            Tool::Arc => egui::Key::A,
            Tool::Polygon => egui::Key::G,
            Tool::Point => egui::Key::P,
            Tool::Text => egui::Key::W,
            Tool::Dimension => egui::Key::D,
            Tool::Trim => egui::Key::T,
            Tool::Construction => egui::Key::X,
            Tool::Project => egui::Key::J,
            Tool::Ellipse => egui::Key::I,
            Tool::Spline => egui::Key::B,
        }
    }

    /// Tools that place points, and take numbers typed on the keyboard.
    pub fn draws(self) -> bool {
        matches!(
            self,
            Tool::Line
                | Tool::Rectangle
                | Tool::Circle
                | Tool::Arc
                | Tool::Polygon
                | Tool::Point
                | Tool::Ellipse
                | Tool::Spline
        )
    }

    /// Clicks that make one shape.
    fn clicks(self) -> usize {
        match self {
            Tool::Point => 1,
            Tool::Arc | Tool::Ellipse => 3,
            // As many as are clicked: it is ended by hand.
            Tool::Spline => usize::MAX,
            _ => 2,
        }
    }
}

/// A clicked spot: a point of the sketch it snapped to, or coordinates.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Spot {
    At([f64; 2]),
    Point(PointId),
}

impl Spot {
    fn at(self, sketch: &Sketch) -> [f64; 2] {
        match self {
            Spot::At(p) => p,
            Spot::Point(id) => sketch.at(id),
        }
    }

    fn arg(self) -> Value {
        match self {
            Spot::At(p) => json!(p),
            Spot::Point(id) => json!(id.to_string()),
        }
    }
}

/// What sketch mode asks the window to do.
#[derive(Clone, Debug, PartialEq)]
pub enum SketchAction {
    /// Run a document command; `after` is told how it went.
    Run(&'static str, Value),
    /// Leave sketch mode.
    Exit,
    /// A click on nothing of the sketch: what is there in 3D is meant.
    Outside(egui::Pos2),
    /// Leave sketch mode and sweep the chosen regions (all when none):
    /// extrude, or revolve about the chosen line if one is.
    /// A tube along the curves of this sketch.
    Tube,
    Sweep {
        revolve: bool,
        regions: Vec<[f64; 2]>,
        axis: Option<String>,
    },
}

/// A pasted list of values as the keys that would have typed it: one to a
/// line, Enter after each.
fn typed_out(text: &str) -> impl Iterator<Item = egui::Event> {
    let enter = egui::Event::Key {
        key: egui::Key::Enter,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers: egui::Modifiers::NONE,
    };
    let lines = text.split('\n').map(str::trim).enumerate();
    lines.flat_map(move |(n, line)| {
        // Enter before every line but the first; an empty line in the
        // middle ends a curve, as Enter twice does.
        let after = (n > 0).then(|| enter.clone());
        after
            .into_iter()
            .chain((!line.is_empty()).then(|| egui::Event::Text(line.to_owned())))
    })
}

/// What a plane button says of its plane.
fn plane_key(name: &str) -> &'static str {
    match name {
        "xy" => "sketch-plane-xy",
        "xz" => "sketch-plane-xz",
        _ => "sketch-plane-yz",
    }
}

/// Edges offered for projection are dashed up to this many.
const DASHED_EDGES: usize = 400;

/// Sketch mode while it is on.
pub struct SketchMode {
    pub step: StepId,
    pub tool: Tool,
    spots: Vec<Spot>,
    /// Numbers typed for the shape being drawn.
    pub typed: String,
    /// Keys not taken yet: a value waits for the one before it to be drawn.
    waiting: Vec<egui::Event>,
    /// Ids of selected points and curves (`p3`, `c4`).
    pub selected: Vec<String>,
    /// A point being dragged and where it is now.
    dragging: Option<(PointId, [f64; 2])>,
    /// A dimension being edited and its text.
    pub editing: Option<(DimensionId, String)>,
    /// Text being written: where it starts, what it says, how tall.
    pub lettering: Option<([f64; 2], String, String)>,
    /// The last sketch solved, and how.
    solved: Option<(Sketch, Solved)>,
    /// The last refusal of a command, shown until the next change.
    pub refusal: Option<String>,
    /// Chosen regions, by a point inside each.
    pub regions: Vec<[f64; 2]>,
    /// The document's units: lengths are shown and typed in them.
    pub units: shapeit_document::Units,
    /// A shape being dragged out with the button held.
    stretching: bool,
    /// Where on screen the box that chooses curves was started.
    boxing: Option<egui::Pos2>,
    /// The curves made last, which show their sizes to be typed over.
    fresh: Vec<String>,
    /// What the pointer lands on; the window keeps it between sketches.
    pub snapping: SnapSettings,
    /// A handle of the chosen curves being dragged.
    shifting: Option<Drag>,
    /// What the array of chosen curves is asked for.
    pattern: PatternForm,
    /// The size and thickness of the handles, from the settings.
    pub handle_look: crate::handles::Look,
}

/// The fields of the array menu, as typed.
#[derive(Clone, Debug)]
pub struct PatternForm {
    pub circular: bool,
    pub count: String,
    pub step: String,
    pub rows: String,
    pub row_step: String,
    pub centre_x: String,
    pub centre_y: String,
    pub degrees: String,
}

impl Default for PatternForm {
    fn default() -> Self {
        Self {
            circular: false,
            count: "4".to_owned(),
            step: "20".to_owned(),
            rows: "1".to_owned(),
            row_step: "20".to_owned(),
            centre_x: "0".to_owned(),
            centre_y: "0".to_owned(),
            degrees: "360".to_owned(),
        }
    }
}

/// Millimetres per unit shown for `measure`: angles are in degrees
/// whatever the units.
fn per(measure: &Measure, units: shapeit_document::Units) -> f64 {
    if matches!(measure, Measure::Angle { .. }) {
        1.0
    } else {
        units.millimetres()
    }
}

/// A dimension's new value as typed, for `sketch.set`: a plain number is
/// turned into millimetres; an expression is left to the document.
fn typed_value(text: &str, per: f64) -> String {
    match shapeit_numbers::evaluate_plain(text) {
        Ok(v) => shapeit_numbers::format(v * per, 9, false),
        Err(_) => text.trim().to_owned(),
    }
}

const SNAP_POINTS: f64 = 10.0;

fn sub(a: [f64; 2], b: [f64; 2]) -> [f64; 2] {
    [a[0] - b[0], a[1] - b[1]]
}

fn length(v: [f64; 2]) -> f64 {
    v[0].hypot(v[1])
}

/// The plane of a sketch as the view sees it.
#[derive(Clone, Copy)]
pub struct Frame<'a> {
    pub camera: &'a Camera,
    pub rect: egui::Rect,
    pub sketch: &'a Sketch,
    /// Places of the bodies on the sketch's plane.
    pub places: &'a [(snap::Reference, [f64; 2])],
    /// The bodies' edges as they fall on the plane.
    pub edges: &'a [crate::sketch_places::Projected],
}

impl Frame<'_> {
    fn width(self) -> f64 {
        f64::from(self.rect.width())
    }

    fn height(self) -> f64 {
        f64::from(self.rect.height())
    }

    /// The point of the sketch's plane under a screen position.
    pub fn to_sketch(self, at: egui::Pos2) -> Option<[f64; 2]> {
        let d = at - self.rect.center();
        let (origin, direction) = self.camera.ray(
            DVec2::new(f64::from(d.x), f64::from(d.y)),
            self.width(),
            self.height(),
        );
        let plane = &self.sketch.plane;
        let normal = DVec3::from(plane.normal());
        let across = direction.dot(normal);
        if across.abs() < 1e-9 {
            return None;
        }
        let t = (DVec3::from(plane.origin) - origin).dot(normal) / across;
        let hit = origin + direction * t;
        Some(plane.to_sketch(hit.to_array()))
    }

    /// Where a sketch point is on the screen.
    pub fn to_screen(self, p: [f64; 2]) -> Option<egui::Pos2> {
        self.world_to_screen(DVec3::from(self.sketch.plane.to_world(p)))
    }

    pub(crate) fn world_to_screen(&self, world: DVec3) -> Option<egui::Pos2> {
        self.camera
            .project(world, self.width(), self.height())
            .map(|s| self.rect.center() + egui::vec2(s.x as f32, s.y as f32))
    }

    /// Sketch units per screen point near the plane's origin.
    fn units_per_point(self) -> f64 {
        let o = self.sketch.plane.origin;
        let (Some(a), Some(b)) = (
            self.to_screen(self.sketch.plane.to_sketch(o)),
            self.to_screen({
                let p = self.sketch.plane.to_sketch(o);
                [p[0] + 1.0, p[1]]
            }),
        ) else {
            return self.camera.units_per_point(self.height());
        };
        1.0 / f64::from((b - a).length()).max(1e-9)
    }
}

/// Points along a curve, ends included.
pub(crate) fn curve_points(sketch: &Sketch, curve: &shapeit_sketch::Curve) -> Vec<[f64; 2]> {
    let mut points = Vec::new();
    if let Geometry::Point { point } = curve.geometry {
        points.push(sketch.at(point));
    }
    let segments = segments_of(sketch, curve);
    for segment in &segments {
        segment.tessellate(&mut points);
    }
    if let Some(last) = segments.last() {
        points.push(last.end());
    }
    points
}

/// Whether `id` names a line of `sketch`.
fn sketch_line(sketch: Option<&Sketch>, id: &str) -> bool {
    sketch.is_some_and(|s| {
        s.curves
            .iter()
            .any(|c| c.id.to_string() == id && matches!(c.geometry, Geometry::Line { .. }))
    })
}

/// Fills a region, holes left open, by horizontal strips: right for any
/// outline, concave or not.
fn fill_region(
    painter: &egui::Painter,
    frame: Frame<'_>,
    region: &regions::Region,
    colour: egui::Color32,
) {
    let loops: Vec<Vec<egui::Pos2>> = std::iter::once(&region.outer)
        .chain(&region.holes)
        .map(|l| {
            l.polygon()
                .iter()
                .filter_map(|p| frame.to_screen(*p))
                .collect()
        })
        .filter(|l: &Vec<egui::Pos2>| l.len() >= 3)
        .collect();
    let Some(first) = loops.first() else {
        return;
    };
    let clip = painter.clip_rect();
    let top = first
        .iter()
        .map(|p| p.y)
        .fold(f32::INFINITY, f32::min)
        .max(clip.top());
    let bottom = first
        .iter()
        .map(|p| p.y)
        .fold(f32::NEG_INFINITY, f32::max)
        .min(clip.bottom());
    const STRIP: f32 = 2.0;
    let mut y = top;
    let mut xs = Vec::new();
    let mut mesh = egui::Mesh::default();
    while y < bottom {
        let mid = y + STRIP / 2.0;
        xs.clear();
        for l in &loops {
            for i in 0..l.len() {
                let (a, b) = (l[i], l[(i + 1) % l.len()]);
                if (a.y <= mid) != (b.y <= mid) {
                    xs.push(a.x + (mid - a.y) / (b.y - a.y) * (b.x - a.x));
                }
            }
        }
        xs.sort_by(f32::total_cmp);
        for pair in xs.as_chunks::<2>().0 {
            let rect = egui::Rect::from_min_max(
                egui::pos2(pair[0].max(clip.left()), y),
                egui::pos2(pair[1].min(clip.right()), (y + STRIP).min(bottom)),
            );
            if rect.width() > 0.0 {
                mesh.add_colored_rect(rect, colour);
            }
        }
        y += STRIP;
    }
    painter.add(mesh);
}

/// The curve nearest `p` within `radius`.
pub fn nearest_curve(sketch: &Sketch, p: [f64; 2], radius: f64) -> Option<CurveId> {
    let mut best: Option<(f64, CurveId)> = None;
    for curve in &sketch.curves {
        let points = curve_points(sketch, curve);
        let d = if points.len() == 1 {
            length(sub(points[0], p))
        } else {
            points
                .windows(2)
                .map(|w| distance_to_segment(p, w[0], w[1]))
                .fold(f64::INFINITY, f64::min)
        };
        if d <= radius && best.is_none_or(|(b, _)| d < b) {
            best = Some((d, curve.id));
        }
    }
    best.map(|(_, c)| c)
}

fn distance_to_segment(p: [f64; 2], a: [f64; 2], b: [f64; 2]) -> f64 {
    let ab = sub(b, a);
    let l2 = ab[0] * ab[0] + ab[1] * ab[1];
    let t = if l2 > 0.0 {
        (((p[0] - a[0]) * ab[0] + (p[1] - a[1]) * ab[1]) / l2).clamp(0.0, 1.0)
    } else {
        0.0
    };
    length(sub(p, [a[0] + t * ab[0], a[1] + t * ab[1]]))
}

/// The point of the sketch nearest `p` within `radius`.
fn nearest_point(sketch: &Sketch, p: [f64; 2], radius: f64) -> Option<PointId> {
    sketch
        .points
        .iter()
        .map(|q| (length(sub(q.at, p)), q.id))
        .filter(|(d, _)| *d <= radius)
        .min_by(|a, b| a.0.total_cmp(&b.0))
        .map(|(_, id)| id)
}

/// What a click at `p` takes: a point, else a curve. A circle too small to
/// be told from its centre is taken as the circle, and one clicked nearer
/// its rim than its centre is too: the centre is still dragged by hand.
fn picked_at(sketch: &Sketch, p: [f64; 2], radius: f64) -> Option<String> {
    let circle = sketch.curves.iter().find(|c| match c.geometry {
        Geometry::Circle { center, radius: r } => sketch.point(center).is_some_and(|q| {
            let from_centre = length(sub(q.at, p));
            let from_rim = (from_centre - r).abs();
            if r <= radius * 1.5 {
                from_centre <= radius || from_rim <= radius
            } else {
                from_rim <= radius && from_rim < from_centre
            }
        }),
        _ => false,
    });
    circle
        .map(|c| c.id.to_string())
        .or_else(|| nearest_point(sketch, p, radius).map(|id| id.to_string()))
        .or_else(|| nearest_curve(sketch, p, radius).map(|c| c.to_string()))
}

/// The curves a box from `from` to `to` on screen takes: drawn left to
/// right those wholly inside, right to left also those it touches.
fn boxed(frame: Frame<'_>, from: egui::Pos2, to: egui::Pos2) -> Vec<CurveId> {
    let area = egui::Rect::from_two_pos(from, to);
    let touching = to.x < from.x;
    frame
        .sketch
        .curves
        .iter()
        .filter(|curve| {
            let points: Vec<egui::Pos2> = curve_points(frame.sketch, curve)
                .into_iter()
                .filter_map(|p| frame.to_screen(p))
                .collect();
            if points.is_empty() {
                false
            } else if touching {
                points.iter().any(|p| area.contains(*p))
                    || points.windows(2).any(|w| crosses(area, w[0], w[1]))
            } else {
                points.iter().all(|p| area.contains(*p))
            }
        })
        .map(|c| c.id)
        .collect()
}

/// Whether the stretch from `a` to `b` passes through `area`.
fn crosses(area: egui::Rect, a: egui::Pos2, b: egui::Pos2) -> bool {
    let d = b - a;
    let mut span = (0.0_f32, 1.0_f32);
    for (from, step, low, high) in [
        (a.x, d.x, area.min.x, area.max.x),
        (a.y, d.y, area.min.y, area.max.y),
    ] {
        if step == 0.0 {
            if from < low || from > high {
                return false;
            }
        } else {
            let (first, last) = ((low - from) / step, (high - from) / step);
            span = (span.0.max(first.min(last)), span.1.min(first.max(last)));
        }
    }
    span.0 <= span.1
}

/// A square button with the tool's picture; its name and key are in the
/// tooltip and are what a screen reader says.
fn tool_button(
    ui: &mut egui::Ui,
    tool: Tool,
    on: bool,
    palette: &Palette,
    tr: &Localizer,
) -> egui::Response {
    let (rect, response) = ui.allocate_exact_size(egui::vec2(32.0, 32.0), egui::Sense::click());
    let name = tr.tr(tool.label_key());
    response.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, on, name.clone()));
    let painter = ui.painter();
    if on {
        painter.rect_filled(rect, 6.0, palette.accent.gamma_multiply(0.22));
        painter.rect_stroke(
            rect,
            6.0,
            egui::Stroke::new(1.0, palette.accent),
            egui::StrokeKind::Inside,
        );
    } else if response.hovered() {
        painter.rect_filled(rect, 6.0, palette.border.gamma_multiply(0.5));
    }
    let ink = egui::Stroke::new(1.6, if on { palette.accent } else { palette.text });
    draw_tool(painter, tool, rect.shrink(7.0), ink);
    response.on_hover_text(format!("{name}  ({})", tool.key().name()))
}

/// The picture of a tool inside `r`.
fn draw_tool(painter: &egui::Painter, tool: Tool, r: egui::Rect, ink: egui::Stroke) {
    let p = |x: f32, y: f32| r.min + egui::vec2(x * r.width(), y * r.height());
    let line = |a: egui::Pos2, b: egui::Pos2| {
        painter.line_segment([a, b], ink);
    };
    let dot = |a: egui::Pos2| {
        painter.circle_filled(a, 2.2, ink.color);
    };
    let path = |points: Vec<egui::Pos2>| {
        painter.add(egui::Shape::line(points, ink));
    };
    match tool {
        // An arrow pointer.
        Tool::Select => path(vec![
            p(0.2, 0.0),
            p(0.2, 0.85),
            p(0.42, 0.65),
            p(0.56, 1.0),
            p(0.72, 0.93),
            p(0.58, 0.6),
            p(0.86, 0.6),
            p(0.2, 0.0),
        ]),
        Tool::Line => {
            line(p(0.05, 0.95), p(0.95, 0.05));
            dot(p(0.05, 0.95));
            dot(p(0.95, 0.05));
        }
        Tool::Rectangle => {
            path(vec![
                p(0.0, 0.15),
                p(1.0, 0.15),
                p(1.0, 0.85),
                p(0.0, 0.85),
                p(0.0, 0.15),
            ]);
            dot(p(0.0, 0.15));
            dot(p(1.0, 0.85));
        }
        Tool::Circle => {
            painter.circle_stroke(r.center(), r.width() / 2.0, ink);
            dot(r.center());
        }
        Tool::Arc => {
            let points = (0..=16)
                .map(|i| {
                    let a = std::f32::consts::PI * (1.0 + i as f32 / 16.0);
                    p(0.5 + 0.5 * a.cos(), 0.75 + 0.6 * a.sin())
                })
                .collect();
            path(points);
            dot(p(0.0, 0.75));
            dot(p(1.0, 0.75));
        }
        Tool::Ellipse => {
            let points = (0..=32)
                .map(|i| {
                    let a = std::f32::consts::TAU * i as f32 / 32.0;
                    p(0.5 + 0.5 * a.cos(), 0.5 + 0.3 * a.sin())
                })
                .collect();
            path(points);
            dot(r.center());
        }
        // A wave through three points.
        Tool::Spline => {
            let points = (0..=24)
                .map(|i| {
                    let t = i as f32 / 24.0;
                    p(t, 0.5 - 0.35 * (std::f32::consts::TAU * t).sin())
                })
                .collect();
            path(points);
            dot(p(0.0, 0.5));
            dot(p(0.5, 0.5));
            dot(p(1.0, 0.5));
        }
        Tool::Polygon => {
            let points = (0..=6)
                .map(|i| {
                    let a = std::f32::consts::TAU * i as f32 / 6.0;
                    p(0.5 + 0.5 * a.cos(), 0.5 + 0.5 * a.sin())
                })
                .collect();
            path(points);
        }
        Tool::Text => {
            line(p(0.15, 0.15), p(0.85, 0.15));
            line(p(0.5, 0.15), p(0.5, 0.9));
            line(p(0.35, 0.9), p(0.65, 0.9));
        }
        Tool::Point => {
            line(p(0.5, 0.15), p(0.5, 0.85));
            line(p(0.15, 0.5), p(0.85, 0.5));
            dot(r.center());
        }
        // A measured span.
        Tool::Dimension => {
            line(p(0.0, 0.2), p(0.0, 1.0));
            line(p(1.0, 0.2), p(1.0, 1.0));
            line(p(0.0, 0.5), p(1.0, 0.5));
            line(p(0.0, 0.5), p(0.2, 0.35));
            line(p(0.0, 0.5), p(0.2, 0.65));
            line(p(1.0, 0.5), p(0.8, 0.35));
            line(p(1.0, 0.5), p(0.8, 0.65));
        }
        // Scissors.
        Tool::Trim => {
            line(p(0.1, 0.05), p(0.75, 0.7));
            line(p(0.9, 0.05), p(0.25, 0.7));
            painter.circle_stroke(p(0.2, 0.82), r.width() * 0.16, ink);
            painter.circle_stroke(p(0.8, 0.82), r.width() * 0.16, ink);
        }
        // An edge dropping onto a line.
        Tool::Project => {
            painter.extend(egui::Shape::dashed_line(
                &[p(0.1, 0.1), p(0.9, 0.1)],
                ink,
                3.0,
                2.0,
            ));
            line(p(0.5, 0.25), p(0.5, 0.7));
            line(p(0.5, 0.7), p(0.33, 0.52));
            line(p(0.5, 0.7), p(0.67, 0.52));
            line(p(0.0, 0.95), p(1.0, 0.95));
        }
        // A dashed line.
        Tool::Construction => {
            painter.extend(egui::Shape::dashed_line(
                &[p(0.0, 1.0), p(1.0, 0.0)],
                ink,
                4.0,
                3.0,
            ));
        }
    }
}

/// How far `p` lies from the line through `centre` and `major`: the
/// half width of an ellipse with that long axis.
fn off_axis(centre: [f64; 2], major: [f64; 2], p: [f64; 2]) -> f64 {
    let (axis, to) = (sub(major, centre), sub(p, centre));
    let long = length(axis);
    if long < 1e-9 {
        return 0.0;
    }
    ((axis[0] * to[1] - axis[1] * to[0]) / long).abs()
}

/// The outline of an ellipse, for the preview.
fn ellipse_points(centre: [f64; 2], major: [f64; 2], minor: f64) -> Vec<[f64; 2]> {
    let axis = sub(major, centre);
    let long = length(axis);
    if long < 1e-9 {
        return Vec::new();
    }
    let across = [-axis[1] / long * minor, axis[0] / long * minor];
    (0..=64)
        .map(|i| {
            let (s, c) = (std::f64::consts::TAU * f64::from(i) / 64.0).sin_cos();
            [0, 1].map(|k| centre[k] + axis[k] * c + across[k] * s)
        })
        .collect()
}

/// Reads typed numbers: one, or two separated by `;` (the comma is the
/// decimal separator). Expressions work: `40/2;10`.
pub fn read_typed(text: &str) -> Option<Vec<f64>> {
    let parts: Vec<&str> = text.split(';').map(str::trim).collect();
    if parts.is_empty() || parts.len() > 2 || parts.iter().any(|p| p.is_empty()) {
        return None;
    }
    parts
        .iter()
        .map(|p| shapeit_numbers::evaluate_plain(p).ok())
        .collect()
}

impl SketchMode {
    pub fn new(step: StepId) -> Self {
        Self {
            handle_look: Default::default(),
            step,
            tool: Tool::Line,
            spots: Vec::new(),
            typed: String::new(),
            waiting: Vec::new(),
            selected: Vec::new(),
            pattern: PatternForm::default(),
            dragging: None,
            editing: None,
            lettering: None,
            solved: None,
            refusal: None,
            regions: Vec::new(),
            units: shapeit_document::Units::Mm,
            stretching: false,
            boxing: None,
            fresh: Vec::new(),
            snapping: SnapSettings::default(),
            shifting: None,
        }
    }

    /// Whether keys go to the sketch (numbers typed for a shape, the
    /// dimension being edited) rather than to shortcuts.
    pub fn wants_keys(&self) -> bool {
        self.takes_numbers() || self.editing.is_some() || self.lettering.is_some()
    }

    /// A tool placing points, and text before its place is known, take the
    /// coordinates typed.
    fn takes_numbers(&self) -> bool {
        self.tool.draws() || (self.tool == Tool::Text && self.lettering.is_none())
    }

    /// Escape: stops the shape being drawn, then clears the selection;
    /// returns false when there was nothing to stop.
    pub fn cancel(&mut self) -> bool {
        if self.editing.take().is_some() || self.lettering.take().is_some() {
            return true;
        }
        if !self.spots.is_empty() || !self.typed.is_empty() {
            self.spots.clear();
            self.typed.clear();
            return true;
        }
        if !self.selected.is_empty() || !self.regions.is_empty() {
            self.selected.clear();
            self.regions.clear();
            return true;
        }
        if self.tool != Tool::Select {
            self.tool = Tool::Select;
            return true;
        }
        false
    }

    pub fn set_tool(&mut self, tool: Tool) {
        self.tool = tool;
        self.spots.clear();
        self.typed.clear();
        self.stretching = false;
        self.boxing = None;
    }

    /// Delete: the selected points and curves.
    pub fn delete(&mut self) -> Option<SketchAction> {
        if self.selected.is_empty() {
            return None;
        }
        let items = std::mem::take(&mut self.selected);
        Some(self.run("sketch.delete", json!({ "items": items })))
    }

    fn run(&self, name: &'static str, mut args: Value) -> SketchAction {
        if let Some(map) = args.as_object_mut() {
            map.insert("sketch".into(), json!(format!("s{}", self.step.0)));
        }
        SketchAction::Run(name, args)
    }

    /// Told how a command went: a line goes on from its end, a new
    /// dimension opens for its value, a refusal is shown.
    pub fn after(
        &mut self,
        name: &str,
        outcome: Result<&Value, &str>,
        sketch: &Sketch,
        language: Language,
    ) {
        let details = match outcome {
            Ok(details) => details,
            Err(message) => {
                self.refusal = Some(message.to_owned());
                self.spots.clear();
                return;
            }
        };
        self.refusal = None;
        if matches!(
            name,
            "sketch.line" | "sketch.rectangle" | "sketch.circle" | "sketch.arc" | "sketch.polygon"
        ) {
            self.fresh = details["added"]["curves"]
                .as_array()
                .map(|a| {
                    a.iter()
                        .filter_map(|v| v.as_str().map(str::to_owned))
                        .collect()
                })
                .unwrap_or_default();
        }
        let added = |kind: &str| -> Vec<String> {
            details["added"][kind]
                .as_array()
                .map(|a| {
                    a.iter()
                        .filter_map(|v| v.as_str().map(str::to_owned))
                        .collect()
                })
                .unwrap_or_default()
        };
        match name {
            "sketch.line" => {
                let end = added("curves")
                    .first()
                    .and_then(|c| c.parse::<CurveId>().ok())
                    .and_then(|c| sketch.curve(c))
                    .and_then(|c| c.geometry.points().get(1).copied());
                // Ending on a point that was there closes the chain.
                let closed = self
                    .spots
                    .last()
                    .is_some_and(|s| matches!(s, Spot::Point(_)));
                let dragged = self.spots.is_empty();
                self.spots.clear();
                if let (Some(end), false, false) = (end, closed, dragged) {
                    self.spots.push(Spot::Point(end));
                }
            }
            "sketch.dimension" => {
                if let Some(d) = added("dimensions")
                    .first()
                    .and_then(|d| d.parse::<DimensionId>().ok())
                    && let Some(dimension) = sketch.dimensions.iter().find(|x| x.id == d)
                {
                    let comma = language == Language::Russian;
                    let shown = dimension.value / per(&dimension.measure, self.units);
                    self.editing = Some((d, shapeit_numbers::format(shown, 3, comma)));
                }
            }
            _ => self.spots.clear(),
        }
    }

    /// The shape made by the spots so far, once there are enough.
    fn complete(&mut self, sketch: &Sketch) -> Option<SketchAction> {
        if self.spots.len() < self.tool.clicks() {
            return None;
        }
        let s = &self.spots;
        let action = match self.tool {
            Tool::Line => self.run(
                "sketch.line",
                json!({ "from": s[0].arg(), "to": s[1].arg() }),
            ),
            Tool::Rectangle => self.run(
                "sketch.rectangle",
                json!({ "corner": s[0].at(sketch), "opposite": s[1].at(sketch) }),
            ),
            Tool::Circle => {
                let centre = s[0].at(sketch);
                let radius = length(sub(s[1].at(sketch), centre));
                self.run(
                    "sketch.circle",
                    json!({ "center": centre, "radius": radius }),
                )
            }
            Tool::Arc => self.run(
                "sketch.arc",
                json!({ "start": s[0].arg(), "end": s[1].arg(), "through": s[2].at(sketch) }),
            ),
            Tool::Polygon => self.run(
                "sketch.polygon",
                json!({ "center": s[0].at(sketch), "corner": s[1].at(sketch), "sides": 6 }),
            ),
            Tool::Point => self.run("sketch.point", json!({ "at": s[0].at(sketch) })),
            Tool::Ellipse => {
                let (centre, major) = (s[0].at(sketch), s[1].at(sketch));
                self.run(
                    "sketch.ellipse",
                    json!({
                        "center": centre,
                        "major": major,
                        "minor": off_axis(centre, major, s[2].at(sketch)),
                    }),
                )
            }
            _ => return None,
        };
        // A line keeps its spots until `after` knows where it ended.
        if self.tool != Tool::Line {
            self.spots.clear();
        }
        Some(action)
    }

    /// The smooth curve through the spots clicked, if there are enough.
    fn finish_spline(&mut self, sketch: &Sketch, closed: bool) -> Option<SketchAction> {
        let enough = if closed { 3 } else { 2 };
        if self.spots.len() < enough {
            return None;
        }
        let points: Vec<[f64; 2]> = self.spots.iter().map(|s| s.at(sketch)).collect();
        self.spots.clear();
        Some(self.run(
            "sketch.spline",
            json!({ "points": points, "closed": closed }),
        ))
    }

    fn take_typed(&mut self, text: &str) {
        self.typed.extend(
            text.chars()
                .filter(|c| c.is_ascii_digit() || ",.;-+*/()".contains(*c)),
        );
    }

    /// Numbers typed and Enter: the next spot, as far along the pointer's
    /// direction as typed (a length, a radius, `width;height`), or at the
    /// coordinates typed (`x;y`). A sign before a width or a height says
    /// the way itself, wherever the pointer is.
    fn apply_typed(&mut self, sketch: &Sketch, pointer: Option<[f64; 2]>) -> Option<SketchAction> {
        let scale = self.units.millimetres();
        let numbers: Vec<f64> = read_typed(&self.typed)?
            .into_iter()
            .map(|n| n * scale)
            .collect();
        let signed = (self.typed.split(';')).any(|part| part.trim_start().starts_with(['+', '-']));
        self.typed.clear();
        if self.tool == Tool::Text {
            if let [x, y] = numbers.as_slice() {
                self.lettering = Some(([*x, *y], String::new(), "10".to_owned()));
            }
            return None;
        }
        let last = self.spots.last().map(|s| s.at(sketch));
        let spot = match (numbers.as_slice(), last) {
            ([x, y], None) => [*x, *y],
            ([x, y], Some(_)) if self.tool != Tool::Rectangle => [*x, *y],
            ([w, h], Some(from)) if signed => [from[0] + w, from[1] + h],
            ([w, h], Some(from)) => {
                let toward = pointer.map_or([1.0, 1.0], |p| sub(p, from));
                [
                    from[0] + w * toward[0].signum(),
                    from[1] + h * toward[1].signum(),
                ]
            }
            ([d], Some(from)) => {
                let toward = pointer.map(|p| sub(p, from)).filter(|v| length(*v) > 1e-9);
                let dir = toward.map_or([1.0, 0.0], |v| [v[0] / length(v), v[1] / length(v)]);
                if self.tool == Tool::Rectangle {
                    let sx = if dir[0] < 0.0 { -1.0 } else { 1.0 };
                    let sy = if dir[1] < 0.0 { -1.0 } else { 1.0 };
                    [from[0] + d * sx, from[1] + d * sy]
                } else {
                    [from[0] + d * dir[0], from[1] + d * dir[1]]
                }
            }
            _ => return None,
        };
        // Typed back onto its first point a smooth curve closes, as a
        // click there does.
        if self.tool == Tool::Spline
            && self.spots.len() >= 3
            && self
                .spots
                .first()
                .is_some_and(|s| length(sub(spot, s.at(sketch))) < 1e-6)
        {
            return self.finish_spline(sketch, true);
        }
        self.spots.push(Spot::At(spot));
        self.complete(sketch)
    }

    fn solved(&mut self, sketch: &Sketch) -> Solved {
        if let Some((s, solved)) = &self.solved
            && s == sketch
        {
            return solved.clone();
        }
        let mut copy = sketch.clone();
        let solved = copy.solve();
        self.solved = Some((sketch.clone(), solved.clone()));
        solved
    }

    /// Draws the sketch over the view and handles the pointer and keys on
    /// it. `response` is the view's.
    pub fn show(
        &mut self,
        ui: &mut egui::Ui,
        response: &egui::Response,
        frame: Frame<'_>,
        palette: &Palette,
        tr: &Localizer,
    ) -> Vec<SketchAction> {
        let mut actions = Vec::new();
        let sketch = frame.sketch;
        let radius = SNAP_POINTS * frame.units_per_point();
        // While the button is held the view is not hovered, only dragged.
        let at = response.hover_pos().or_else(|| {
            response
                .dragged()
                .then(|| response.interact_pointer_pos())
                .flatten()
        });
        let at = at.or_else(|| {
            response
                .drag_stopped()
                .then(|| ui.input(|i| i.pointer.latest_pos()))
                .flatten()
        });
        let pointer = at.and_then(|p| frame.to_sketch(p));
        let grid_step = f64::from(self.snapping.grid_step) / 1000.0;
        let options = snap::Options {
            radius,
            grid: self.snapping.grid.then_some(grid_step),
            objects: self.snapping.objects,
            guides: self.snapping.guides,
        };
        let angle = f64::from(self.snapping.angle);
        // A line being drawn leans to the round angles.
        let leans = |p: [f64; 2], from: Option<&Spot>| -> [f64; 2] {
            let Some(from) = from.map(|s| s.at(sketch)) else {
                return p;
            };
            let d = sub(p, from);
            let way = d[1].atan2(d[0]).to_degrees();
            let round = if angle > 0.0 {
                (way / angle).round() * angle
            } else {
                way
            };
            if (round - way).abs() > 4.0 {
                return p;
            }
            let (s, c) = round.to_radians().sin_cos();
            let far = length(d);
            [from[0] + far * c, from[1] + far * s]
        };
        let find = |p: [f64; 2]| snap::snap_with(sketch, p, options, &[], frame.places);
        let snapped = pointer.and_then(find);
        let pointer = match (self.tool, &snapped) {
            (Tool::Line, None) => pointer.map(|p| leans(p, self.spots.last())),
            _ => pointer,
        };
        let spot_at = |p: [f64; 2]| match &snapped {
            Some(s) => match s.target {
                snap::Target::Point(id) => Spot::Point(id),
                _ => Spot::At(s.at),
            },
            None => Spot::At(p),
        };

        if self.tool == Tool::Text
            && self.lettering.is_none()
            && response.clicked_by(egui::PointerButton::Primary)
            && let Some(p) = pointer
        {
            let at = spot_at(p).at(sketch);
            self.lettering = Some((at, String::new(), "10".to_owned()));
        }

        // A letter takes a tool.
        if self.editing.is_none() && self.lettering.is_none() {
            let chosen = ui.input_mut(|i| {
                Tool::ALL
                    .into_iter()
                    .find(|t| i.consume_key(egui::Modifiers::NONE, t.key()))
            });
            if let Some(tool) = chosen {
                self.set_tool(tool);
            }
        }

        // Keys typed for the shape.
        if self.editing.is_none() && self.takes_numbers() {
            // One key after another, in the order pressed: a slow frame
            // brings several values with their Enters at once.
            let mut events = std::mem::take(&mut self.waiting);
            for event in ui.input(|i| i.events.clone()) {
                match event {
                    egui::Event::Paste(text) => events.extend(typed_out(&text)),
                    event => events.push(event),
                }
            }
            let (mut escape, mut curve_ended) = (false, false);
            let mut events = events.into_iter();
            for event in events.by_ref() {
                match event {
                    egui::Event::Text(text) => self.take_typed(&text),
                    egui::Event::Key {
                        key, pressed: true, ..
                    } => match key {
                        egui::Key::Backspace => {
                            self.typed.pop();
                        }
                        // Tab goes to the second number.
                        egui::Key::Tab if !self.typed.is_empty() && !self.typed.contains(';') => {
                            self.typed.push(';');
                        }
                        // The Enter that takes typed numbers does not also
                        // end a curve; with nothing typed it ends one.
                        egui::Key::Enter if self.typed.is_empty() => curve_ended = true,
                        egui::Key::Enter => {
                            actions.extend(self.apply_typed(sketch, pointer));
                            // The next value builds on this one, which is
                            // not in the sketch until the next frame.
                            if !actions.is_empty() {
                                break;
                            }
                        }
                        egui::Key::Escape => escape = true,
                        _ => {}
                    },
                    _ => {}
                }
            }
            self.waiting = events.collect();
            if !self.waiting.is_empty() {
                ui.ctx().request_repaint();
            }
            // While a number is typed the keys stay with the drawing: Tab
            // would otherwise walk to a button and Enter press it.
            let typing = egui::Id::unique("sketch-typing");
            if self.typed.is_empty() {
                ui.memory_mut(|m| m.surrender_focus(typing));
            } else {
                ui.interact(
                    egui::Rect::NOTHING,
                    typing,
                    egui::Sense::focusable_noninteractive(),
                );
                ui.memory_mut(|m| {
                    m.request_focus(typing);
                    let keys = egui::EventFilter {
                        tab: true,
                        horizontal_arrows: false,
                        vertical_arrows: false,
                        escape: true,
                    };
                    m.set_focus_lock_filter(typing, keys);
                });
            }
            if !self.typed.is_empty() {
                ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Tab));
            }
            if escape && !self.cancel() {
                actions.push(SketchAction::Exit);
            }
            if curve_ended && self.tool == Tool::Spline {
                actions.extend(self.finish_spline(sketch, false));
            }
        }

        // The handles round what is chosen.
        let upp = frame.units_per_point();
        let targets = if self.tool == Tool::Select {
            sketch_gizmo::targets(sketch, &self.selected, &self.regions)
        } else {
            Vec::new()
        };
        let handles = sketch_gizmo::bounds(sketch, &targets)
            .and_then(|(min, max)| sketch_gizmo::handles(frame, min, max, upp))
            .map(|mut h| {
                h.look = self.handle_look;
                h
            });
        let screen = |p: DVec3| frame.world_to_screen(p);
        let on_handle = handles
            .as_ref()
            .zip(at)
            .and_then(|(h, at)| h.grip_at(at, &screen));

        // Twice on a curve takes all that is joined to it; Ctrl+A, all.
        if self.tool == Tool::Select
            && response.double_clicked_by(egui::PointerButton::Primary)
            && let Some(p) = pointer
            && let Some(c) = nearest_curve(sketch, p, radius)
        {
            self.selected = sketch_gizmo::joined(sketch, c)
                .iter()
                .map(ToString::to_string)
                .collect();
        } else if self.tool == Tool::Select
            && self.editing.is_none()
            && self.lettering.is_none()
            && ui.input_mut(|i| i.consume_key(egui::Modifiers::COMMAND, egui::Key::A))
        {
            self.selected = sketch.curves.iter().map(|c| c.id.to_string()).collect();
        }

        // Clicks.
        if response.clicked_by(egui::PointerButton::Primary)
            && !response.double_clicked_by(egui::PointerButton::Primary)
            && let Some(p) = pointer
            // A handle is for dragging: a click that lands on one inside a
            // region chooses the region, as if the handle were not there.
            && (on_handle.is_none() || regions::region_at(&regions::regions(sketch), p).is_some())
        {
            self.refusal = None;
            let add = ui.input(|i| i.modifiers.shift || i.modifiers.command);
            match self.tool {
                // Back on its first point a smooth curve closes.
                Tool::Spline
                    if self.spots.len() >= 3
                        && self
                            .spots
                            .first()
                            .is_some_and(|s| length(sub(p, s.at(sketch))) <= radius) =>
                {
                    actions.extend(self.finish_spline(sketch, true));
                }
                tool if tool.draws() => {
                    self.spots.push(spot_at(p));
                    if let Some(action) = self.complete(sketch) {
                        actions.push(action);
                    }
                }
                Tool::Select => {
                    let hit = picked_at(sketch, p, radius);
                    if !add {
                        self.selected.clear();
                    }
                    if let Some(hit) = hit {
                        if let Some(i) = self.selected.iter().position(|s| *s == hit) {
                            self.selected.remove(i);
                        } else {
                            self.selected.push(hit);
                        }
                    } else {
                        // Inside a region: it is chosen for a sweep. A click
                        // adds one and takes it back; outside every region,
                        // all are let go.
                        let found = regions::regions(sketch);
                        let index = regions::region_at(&found, p);
                        let already = self
                            .regions
                            .iter()
                            .position(|q| regions::region_at(&found, *q) == index);
                        match (index, already) {
                            (Some(_), Some(i)) => {
                                self.regions.remove(i);
                            }
                            (Some(_), None) => self.regions.push(p),
                            (None, _) => {
                                if let Some(at) = response.interact_pointer_pos()
                                    && !add
                                {
                                    self.regions.clear();
                                    actions.push(SketchAction::Outside(at));
                                }
                            }
                        }
                    }
                }
                Tool::Dimension => {
                    if let Some(c) = nearest_curve(sketch, p, radius)
                        && let Some(curve) = sketch.curve(c)
                    {
                        let measure = match curve.geometry {
                            Geometry::Line { .. } => {
                                Some(json!({ "kind": "length", "line": c.to_string() }))
                            }
                            Geometry::Circle { .. } | Geometry::Arc { .. } => {
                                Some(json!({ "kind": "radius", "curve": c.to_string() }))
                            }
                            _ => None,
                        };
                        if let Some(measure) = measure {
                            actions
                                .push(self.run("sketch.dimension", json!({ "measure": measure })));
                        }
                    }
                }
                Tool::Trim => {
                    if let Some(c) = nearest_curve(sketch, p, radius) {
                        actions.push(
                            self.run("sketch.trim", json!({ "curve": c.to_string(), "at": p })),
                        );
                    }
                }
                Tool::Construction => {
                    if let Some(c) = nearest_curve(sketch, p, radius) {
                        let on = !sketch.curve(c).is_some_and(|x| x.construction);
                        actions.push(self.run(
                            "sketch.construction",
                            json!({ "curves": [c.to_string()], "on": on }),
                        ));
                    }
                }
                _ => {}
            }
        }

        if self.tool == Tool::Spline && response.double_clicked_by(egui::PointerButton::Primary) {
            actions.extend(self.finish_spline(sketch, false));
        }

        // A shape dragged out: pressed where it starts, let go where it ends.
        if self.tool.draws() && !matches!(self.tool, Tool::Point | Tool::Ellipse | Tool::Spline) {
            if response.drag_started_by(egui::PointerButton::Primary)
                && self.spots.is_empty()
                && let Some(start) = ui
                    .input(|i| i.pointer.press_origin())
                    .and_then(|p| frame.to_sketch(p))
            {
                self.refusal = None;
                self.spots.push(match find(start) {
                    Some(s) => match s.target {
                        snap::Target::Point(id) => Spot::Point(id),
                        _ => Spot::At(s.at),
                    },
                    None => Spot::At(start),
                });
                self.stretching = true;
            } else if response.drag_started_by(egui::PointerButton::Primary)
                && !self.spots.is_empty()
            {
                self.stretching = true;
            }
            if response.drag_stopped()
                && std::mem::take(&mut self.stretching)
                && let Some(p) = pointer
            {
                self.spots.push(spot_at(p));
                if let Some(action) = self.complete(sketch) {
                    // A dragged line stands alone; clicked ones go on.
                    self.spots.clear();
                    actions.push(action);
                }
            }
        } else if self.tool == Tool::Point
            && response.drag_stopped()
            && let Some(p) = pointer
        {
            // A click that slipped is still a click.
            self.spots.push(spot_at(p));
            actions.extend(self.complete(sketch));
        }

        // Dragging a point with the select tool.
        if self.tool == Tool::Select {
            if response.drag_started_by(egui::PointerButton::Primary)
                && let Some(pressed) = ui.input(|i| i.pointer.press_origin())
                && let Some(start) = frame.to_sketch(pressed)
            {
                let held = handles.as_ref().and_then(|h| h.grip_at(pressed, &screen));
                let point = nearest_point(sketch, start, radius);
                let curve = nearest_curve(sketch, start, radius);
                // Inside the box of what is chosen it moves as one.
                let inside = sketch_gizmo::bounds(sketch, &targets)
                    .filter(|(min, max)| (0..2).all(|i| start[i] >= min[i] && start[i] <= max[i]));
                let taken = match (held, point, curve) {
                    (Some(grip), _, _) => Some((grip, targets.clone())),
                    (None, Some(id), _) => {
                        self.dragging = Some((id, start));
                        None
                    }
                    (None, None, Some(c)) if targets.contains(&c) => {
                        Some((Grip::Move, targets.clone()))
                    }
                    (None, None, Some(c)) => Some((Grip::Move, sketch_gizmo::joined(sketch, c))),
                    (None, None, None) => inside.map(|_| (Grip::Move, targets.clone())),
                };
                // Dragged over nothing: a box that chooses.
                if taken.is_none() && point.is_none() {
                    self.boxing = Some(pressed);
                }
                if let Some((grip, curves)) = taken
                    && let Some((min, max)) = sketch_gizmo::bounds(sketch, &curves)
                {
                    self.selected = curves.iter().map(ToString::to_string).collect();
                    self.shifting = Some(Drag {
                        grip,
                        curves,
                        from: start,
                        centre: [(min[0] + max[0]) / 2.0, (min[1] + max[1]) / 2.0],
                    });
                }
            }
            if let (Some((id, _)), Some(p)) = (self.dragging, pointer) {
                self.dragging = Some((id, p));
            }
            if response.drag_stopped()
                && let Some((id, to)) = self.dragging.take()
            {
                actions.push(self.run("sketch.drag", json!({ "point": id.to_string(), "to": to })));
            }
        }

        let box_to = ui.input(|i| i.pointer.latest_pos());
        if response.drag_stopped()
            && let Some(from) = self.boxing.take()
            && let Some(to) = box_to
        {
            if !ui.input(|i| i.modifiers.shift || i.modifiers.command) {
                self.selected.clear();
                self.regions.clear();
            }
            for curve in boxed(frame, from, to) {
                let id = curve.to_string();
                if !self.selected.contains(&id) {
                    self.selected.push(id);
                }
            }
        }

        let released = if response.drag_stopped() {
            self.shifting.take()
        } else {
            None
        };
        if let Some(drag) = &released
            && let Some(to) = pointer
            && let Some(a) = Some(self.amount(ui, drag, to))
            && (a.by != [0.0, 0.0] || a.degrees != 0.0 || a.factor != 1.0)
        {
            let curves: Vec<String> = drag.curves.iter().map(ToString::to_string).collect();
            actions.push(self.run(
                "sketch.transform",
                json!({
                    "curves": curves,
                    "move": a.by,
                    "degrees": a.degrees,
                    "factor": a.factor,
                    "about": a.about,
                }),
            ));
        }
        // The frame the button is let go in still shows where it went.
        let shown_drag = self.shifting.as_ref().or(released.as_ref());
        let amount = shown_drag
            .zip(pointer)
            .map(|(drag, to)| self.amount(ui, drag, to));
        let shifted = shown_drag.zip(amount).map(|(drag, a)| {
            let mut copy = sketch.clone();
            // A refusal shows when the button is let go.
            let _ = copy.transform_curves(&drag.curves, a.by, a.degrees, a.factor, Some(a.about));
            copy
        });
        let preview = shifted.or_else(|| {
            self.dragging.map(|(id, to)| {
                let mut copy = sketch.clone();
                copy.drag(&[(id, to)]);
                copy
            })
        });
        let shown = preview.as_ref().unwrap_or(sketch);
        let solved = self.solved(sketch);
        let painter = ui.painter_at(frame.rect);
        let shown_frame = Frame {
            sketch: shown,
            ..frame
        };
        self.draw(&painter, shown_frame, &solved, palette);
        if self.tool == Tool::Select
            && let Some((min, max)) = sketch_gizmo::bounds(shown, &targets)
            && let Some(h) = sketch_gizmo::handles(shown_frame, min, max, upp)
        {
            h.draw(&painter, palette, &|p| shown_frame.world_to_screen(p));
        }
        self.draw_dimensions(ui, shown_frame, palette, tr, &mut actions);
        if let (Some(from), Some(to)) = (self.boxing, box_to) {
            // Right to left takes what it touches, and is filled.
            let area = egui::Rect::from_two_pos(from, to);
            if to.x < from.x {
                painter.rect_filled(area, 0.0, palette.accent.gamma_multiply(0.15));
            }
            painter.rect_stroke(
                area,
                0.0,
                egui::Stroke::new(1.0, palette.accent),
                egui::StrokeKind::Inside,
            );
        }
        // The shape being drawn, up to the pointer.
        let to = pointer.map(|p| snapped.as_ref().map_or(p, |s| s.at));
        if let (Some(last), Some(to)) = (self.spots.last(), to)
            && let (Some(a), Some(b)) = (frame.to_screen(last.at(sketch)), frame.to_screen(to))
        {
            let stroke = egui::Stroke::new(1.5, palette.accent);
            match self.tool {
                Tool::Circle => {
                    painter.circle_stroke(a, (b - a).length(), stroke);
                    painter.line_segment([a, b], egui::Stroke::new(1.0, palette.accent));
                }
                Tool::Rectangle => {
                    let p = last.at(sketch);
                    let corners: Vec<egui::Pos2> = [p, [to[0], p[1]], to, [p[0], to[1]], p]
                        .into_iter()
                        .filter_map(|c| frame.to_screen(c))
                        .collect();
                    painter.add(egui::Shape::line(corners, stroke));
                }
                Tool::Ellipse | Tool::Spline => {}
                _ => {
                    painter.line_segment([a, b], stroke);
                }
            }
            let smooth: Vec<[f64; 2]> = match (self.tool, self.spots.as_slice()) {
                (Tool::Spline, spots) => {
                    let mut through: Vec<[f64; 2]> = spots.iter().map(|s| s.at(sketch)).collect();
                    through.push(to);
                    regions::spline_points(&through, SplineKind::Through, false)
                }
                (Tool::Ellipse, [centre]) => vec![centre.at(sketch), to],
                (Tool::Ellipse, [centre, major]) => {
                    let (centre, major) = (centre.at(sketch), major.at(sketch));
                    ellipse_points(centre, major, off_axis(centre, major, to))
                }
                _ => Vec::new(),
            };
            if smooth.len() > 1 {
                let line = smooth.iter().filter_map(|c| frame.to_screen(*c)).collect();
                painter.add(egui::Shape::line(line, stroke));
            }
        }
        if self.tool == Tool::Project {
            actions.extend(self.project(ui, &painter, frame, response, radius, palette));
        }
        // Every spot clicked so far shows.
        for spot in &self.spots {
            if let Some(at) = frame.to_screen(spot.at(sketch)) {
                painter.circle(
                    at,
                    4.0,
                    palette.surface_raised,
                    egui::Stroke::new(2.0, palette.accent),
                );
            }
        }
        if let Some(s) = snapped.as_ref()
            && let Some(at) = frame.to_screen(s.at)
        {
            if let snap::Target::Aligned { level, upright } = s.target {
                for from in [level, upright].into_iter().flatten() {
                    if let Some(from) = frame.to_screen(from) {
                        painter.extend(egui::Shape::dashed_line(
                            &[from, at],
                            egui::Stroke::new(1.0, palette.accent),
                            5.0,
                            4.0,
                        ));
                        painter.circle_stroke(from, 3.0, egui::Stroke::new(1.0, palette.accent));
                    }
                }
            }
            painter.circle_stroke(at, 5.0, egui::Stroke::new(1.5, palette.accent));
            painter.text(
                at + egui::vec2(8.0, -8.0),
                egui::Align2::LEFT_BOTTOM,
                tr.tr(s.label_key()),
                egui::FontId::proportional(12.0),
                palette.text_muted,
            );
        }
        // What is typed, or else how large the shape is so far.
        let shift_badge = self.shifting.as_ref().zip(amount).map(|(drag, a)| {
            let unit = self.units.millimetres();
            match drag.grip {
                Grip::Move | Grip::Slide { .. } => {
                    format!("{:.2}; {:.2}", a.by[0] / unit, a.by[1] / unit)
                }
                Grip::Turn => format!("{:.0}°", a.degrees),
                Grip::Scale { .. } => format!("×{:.2}", a.factor),
            }
        });
        let badge = if shift_badge.is_some() {
            shift_badge
        } else if !self.typed.is_empty() {
            Some(self.typed.clone())
        } else {
            to.and_then(|to| self.live_size(sketch, to, tr))
        };
        if let (Some(badge), Some(at)) = (badge, at) {
            let galley = painter.layout_no_wrap(badge, egui::FontId::monospace(14.0), palette.text);
            let rect = egui::Rect::from_min_size(at + egui::vec2(16.0, 16.0), galley.size());
            painter.rect_filled(rect.expand(5.0), 4.0, palette.surface_raised);
            painter.rect_stroke(
                rect.expand(5.0),
                4.0,
                egui::Stroke::new(1.0, palette.accent),
                egui::StrokeKind::Outside,
            );
            painter.galley(rect.min, galley, palette.text);
        }
        self.draw_fresh(ui, shown_frame, palette, tr, &mut actions);
        self.letter_card(ui, shown_frame, tr, &mut actions);
        self.toolbar(ui, frame.rect, palette, tr, &mut actions);
        // Nothing drawn yet: there is nothing to say about it.
        if !sketch.curves.is_empty() {
            self.status(ui, frame.rect, &solved, palette, tr);
        }
        actions
    }

    /// Shows the bodies' edges; a click copies the one under the pointer
    /// into the sketch.
    fn project(
        &mut self,
        ui: &egui::Ui,
        painter: &egui::Painter,
        frame: Frame<'_>,
        response: &egui::Response,
        radius: f64,
        palette: &Palette,
    ) -> Option<SketchAction> {
        use crate::sketch_places::Projected;
        let pointer = ui
            .input(|i| i.pointer.latest_pos())
            .filter(|p| frame.rect.contains(*p))
            .and_then(|p| frame.to_sketch(p));
        let hot = pointer.and_then(|p| {
            frame
                .edges
                .iter()
                .map(|e| {
                    let d = e
                        .points()
                        .windows(2)
                        .map(|w| distance_to_segment(p, w[0], w[1]))
                        .fold(f64::INFINITY, f64::min);
                    (d, *e)
                })
                .filter(|(d, _)| *d <= radius)
                .min_by(|a, b| a.0.total_cmp(&b.0))
                .map(|(_, e)| e)
        });
        for edge in frame.edges {
            let line: Vec<egui::Pos2> = edge
                .points()
                .into_iter()
                .filter_map(|p| frame.to_screen(p))
                .collect();
            let width = if hot == Some(*edge) { 4.0 } else { 1.5 };
            let stroke = egui::Stroke::new(width, palette.accent);
            // Dashes are a shape each: with many edges they are drawn whole,
            // and those outside the view not at all.
            if frame.edges.len() <= DASHED_EDGES {
                painter.extend(egui::Shape::dashed_line(&line, stroke, 7.0, 4.0));
            } else if frame.rect.intersects(egui::Rect::from_points(&line)) {
                painter.add(egui::Shape::line(line, stroke));
            }
        }
        let edge = hot.filter(|_| response.clicked_by(egui::PointerButton::Primary))?;
        // An end that is a point of the sketch already joins it.
        let spot = |p: [f64; 2]| match nearest_point(frame.sketch, p, 1e-6) {
            Some(id) => Spot::Point(id),
            None => Spot::At(p),
        };
        Some(match edge {
            Projected::Line([a, b]) => self.run(
                "sketch.line",
                json!({ "from": spot(a).arg(), "to": spot(b).arg() }),
            ),
            Projected::Circle { centre, radius } => self.run(
                "sketch.circle",
                json!({ "center": centre, "radius": radius }),
            ),
            Projected::Arc {
                start,
                through,
                end,
            } => self.run(
                "sketch.arc",
                json!({ "start": spot(start).arg(), "end": spot(end).arg(), "through": through }),
            ),
        })
    }

    /// The size of the shape from the last spot to `to`, in the document's
    /// units.
    pub(crate) fn live_size(
        &self,
        sketch: &Sketch,
        to: [f64; 2],
        tr: &Localizer,
    ) -> Option<String> {
        let from = self.spots.last()?.at(sketch);
        let comma = tr.language() == Language::Russian;
        let scale = self.units.millimetres();
        let show = |v: f64| shapeit_numbers::format(v / scale, 2, comma);
        let d = sub(to, from);
        Some(match self.tool {
            Tool::Rectangle => format!("{} × {}", show(d[0].abs()), show(d[1].abs())),
            Tool::Circle => format!("R {}  Ø {}", show(length(d)), show(2.0 * length(d))),
            Tool::Polygon => format!("R {}", show(length(d))),
            Tool::Spline => show(length(d)),
            Tool::Ellipse => match self.spots.as_slice() {
                [centre, major] => {
                    let (centre, major) = (centre.at(sketch), major.at(sketch));
                    format!(
                        "{} × {}",
                        show(length(sub(major, centre))),
                        show(off_axis(centre, major, to))
                    )
                }
                _ => show(length(d)),
            },
            Tool::Line | Tool::Arc => {
                let angle = d[1].atan2(d[0]).to_degrees();
                format!(
                    "{}  ∠ {}°",
                    show(length(d)),
                    shapeit_numbers::format(angle, 1, comma)
                )
            }
            _ => return None,
        })
    }

    /// The sizes of the shape just drawn and of what is selected, where no
    /// dimension holds them yet. A click makes one and opens it to type in.
    fn draw_fresh(
        &self,
        ui: &mut egui::Ui,
        frame: Frame<'_>,
        palette: &Palette,
        tr: &Localizer,
        actions: &mut Vec<SketchAction>,
    ) {
        if !self.spots.is_empty() || self.editing.is_some() {
            return;
        }
        let sketch = frame.sketch;
        let comma = tr.language() == Language::Russian;
        let scale = self.units.millimetres();
        let mut shown = 0;
        for curve in &sketch.curves {
            let id = curve.id.to_string();
            if !self.fresh.contains(&id) && !self.selected.contains(&id) {
                continue;
            }
            let held = sketch.dimensions.iter().any(|d| match d.measure {
                Measure::Length { line } => line == curve.id,
                Measure::Radius { curve: c } | Measure::Diameter { curve: c } => c == curve.id,
                _ => false,
            });
            if held {
                continue;
            }
            let (anchor, value, prefix, measure) = match curve.geometry {
                Geometry::Line { a, b } => {
                    let (p, q) = (sketch.at(a), sketch.at(b));
                    (
                        [(p[0] + q[0]) / 2.0, (p[1] + q[1]) / 2.0],
                        length(sub(q, p)),
                        "",
                        json!({ "kind": "length", "line": id }),
                    )
                }
                Geometry::Circle { center, radius } => {
                    let c = sketch.at(center);
                    let s = std::f64::consts::FRAC_1_SQRT_2 * radius;
                    (
                        [c[0] + s, c[1] + s],
                        2.0 * radius,
                        "Ø",
                        json!({ "kind": "diameter", "curve": id }),
                    )
                }
                Geometry::Arc { center, start, .. } => {
                    let (c, p) = (sketch.at(center), sketch.at(start));
                    (
                        p,
                        length(sub(p, c)),
                        "R",
                        json!({ "kind": "radius", "curve": id }),
                    )
                }
                _ => continue,
            };
            // Two sides say what a rectangle is; a long chain needs no more.
            shown += 1;
            if shown > 2 {
                break;
            }
            let Some(at) = frame.to_screen(anchor) else {
                continue;
            };
            let text = format!(
                "{prefix}{}",
                shapeit_numbers::format(value / scale, 2, comma)
            );
            let galley = ui.painter().layout_no_wrap(
                text.clone(),
                egui::FontId::proportional(13.0),
                palette.text_muted,
            );
            let rect = egui::Align2::CENTER_CENTER
                .anchor_size(at + egui::vec2(0.0, -14.0), galley.size())
                .expand(3.0);
            let response = ui
                .interact(
                    rect,
                    ui.scope_id().with(("size", curve.id.0)),
                    egui::Sense::click(),
                )
                .on_hover_cursor(egui::CursorIcon::Text)
                .on_hover_text(tr.tr("sketch-size-hint"));
            // Named apart from a dimension showing the same number.
            let spoken = format!("{}: {text}", tr.tr("sketch-size-hint"));
            response.widget_info(|| {
                egui::WidgetInfo::labeled(egui::Role::Button, true, spoken.clone())
            });
            let painter = ui.painter_at(frame.rect);
            painter.rect_filled(rect, 3.0, palette.surface_raised);
            painter.extend(egui::Shape::dashed_line(
                &[
                    rect.left_top(),
                    rect.right_top(),
                    rect.right_bottom(),
                    rect.left_bottom(),
                    rect.left_top(),
                ],
                egui::Stroke::new(1.0, palette.border),
                3.0,
                2.0,
            ));
            painter.galley(rect.min + egui::vec2(3.0, 3.0), galley, palette.text_muted);
            if response.clicked() {
                actions.push(self.run("sketch.dimension", json!({ "measure": measure })));
            }
        }
    }

    fn draw(&self, painter: &egui::Painter, frame: Frame<'_>, solved: &Solved, palette: &Palette) {
        let sketch = frame.sketch;
        // The regions, faintly, so a closed profile shows as one; chosen
        // ones stronger.
        let found = regions::regions(sketch);
        let chosen: Vec<usize> = self
            .regions
            .iter()
            .filter_map(|p| regions::region_at(&found, *p))
            .collect();
        for (i, region) in found.iter().enumerate() {
            let strength = if chosen.contains(&i) { 0.35 } else { 0.08 };
            fill_region(
                painter,
                frame,
                region,
                palette.accent.gamma_multiply(strength),
            );
        }
        let conflict = solved.status == Status::Conflict;
        for curve in &sketch.curves {
            let free = solved.free_curves.contains(&curve.id);
            let selected = self.selected.contains(&curve.id.to_string());
            let colour = if selected {
                palette.viewport.selection
            } else if conflict {
                palette.danger
            } else if curve.construction {
                palette.text_muted
            } else if free {
                palette.accent
            } else {
                palette.text
            };
            let points = curve_points(sketch, curve);
            let screen: Vec<egui::Pos2> =
                points.iter().filter_map(|p| frame.to_screen(*p)).collect();
            let stroke = egui::Stroke::new(if selected { 3.0 } else { 2.0 }, colour);
            if curve.construction {
                painter.extend(egui::Shape::dashed_line(&screen, stroke, 6.0, 4.0));
            } else {
                painter.add(egui::Shape::line(screen, stroke));
            }
        }
        for point in &sketch.points {
            let Some(at) = frame.to_screen(point.at) else {
                continue;
            };
            let selected = self.selected.contains(&point.id.to_string());
            let free = solved.free_points.contains(&point.id);
            let fill = if selected {
                palette.viewport.selection
            } else if free {
                palette.accent
            } else {
                palette.text
            };
            painter.circle(
                at,
                if selected { 4.5 } else { 3.0 },
                fill,
                egui::Stroke::NONE,
            );
        }
    }

    /// Dimension values beside what they measure; double-click edits one.
    /// The card of the text tool: the words and the height of capitals.
    fn letter_card(
        &mut self,
        ui: &mut egui::Ui,
        frame: Frame<'_>,
        tr: &Localizer,
        actions: &mut Vec<SketchAction>,
    ) {
        let Some((at, text, height)) = &mut self.lettering else {
            return;
        };
        let at = *at;
        let Some(screen) = frame.to_screen(at) else {
            return;
        };
        let mut done = None;
        egui::Area::new(egui::Id::unique("letter-card"))
            .fixed_pos(screen + egui::vec2(8.0, 8.0))
            .order(egui::Order::Foreground)
            .show(ui.ctx(), |ui| {
                egui::Frame::popup(ui.style()).show(ui, |ui| {
                    ui.horizontal(|ui| {
                        let label = ui.label(tr.tr("sketch-text"));
                        let words = ui
                            .add(
                                egui::TextEdit::singleline(text)
                                    .desired_width(160.0)
                                    .align(egui::Align2::LEFT_CENTER),
                            )
                            .labelled_by(label.id);
                        if ui.memory(|m| m.focused().is_none()) {
                            words.request_focus();
                        }
                    });
                    ui.horizontal(|ui| {
                        let label = ui.label(tr.tr("sketch-text-height"));
                        ui.add(
                            egui::TextEdit::singleline(height)
                                .desired_width(60.0)
                                .align(egui::Align2::LEFT_CENTER),
                        )
                        .labelled_by(label.id);
                    });
                    ui.horizontal(|ui| {
                        if ui.button(tr.tr("sketch-text-add")).clicked() {
                            done = Some(true);
                        }
                        if ui.button(tr.tr("feature-cancel")).clicked() {
                            done = Some(false);
                        }
                    });
                    if ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                        done = Some(true);
                    }
                });
            });
        match done {
            Some(true) if !text.trim().is_empty() => {
                let height = typed_value(height, self.units.millimetres());
                let args = json!({ "at": at, "text": text.trim(), "height": height });
                self.lettering = None;
                actions.push(self.run("sketch.text", args));
            }
            Some(false) => self.lettering = None,
            _ => {}
        }
    }

    fn draw_dimensions(
        &mut self,
        ui: &mut egui::Ui,
        frame: Frame<'_>,
        palette: &Palette,
        tr: &Localizer,
        actions: &mut Vec<SketchAction>,
    ) {
        let sketch = frame.sketch;
        let comma = tr.language() == Language::Russian;
        for dimension in &sketch.dimensions {
            let (anchor, prefix, suffix) = match &dimension.measure {
                Measure::Length { line } => match sketch.curve(*line).map(|c| &c.geometry) {
                    Some(Geometry::Line { a, b }) => {
                        let (p, q) = (sketch.at(*a), sketch.at(*b));
                        ([(p[0] + q[0]) / 2.0, (p[1] + q[1]) / 2.0], "", "")
                    }
                    _ => continue,
                },
                Measure::Distance { a, b, .. } => {
                    let (p, q) = (sketch.at(*a), sketch.at(*b));
                    ([(p[0] + q[0]) / 2.0, (p[1] + q[1]) / 2.0], "", "")
                }
                Measure::PointLine { point, .. } => (sketch.at(*point), "", ""),
                Measure::Radius { curve } | Measure::Diameter { curve } => {
                    let Some(c) = sketch.curve(*curve) else {
                        continue;
                    };
                    let centre = match c.geometry {
                        Geometry::Circle { center, .. } | Geometry::Arc { center, .. } => {
                            sketch.at(center)
                        }
                        _ => continue,
                    };
                    let r = sketch
                        .measure(&Measure::Radius { curve: *curve })
                        .unwrap_or(0.0);
                    let s = std::f64::consts::FRAC_1_SQRT_2 * r;
                    let prefix = if matches!(dimension.measure, Measure::Radius { .. }) {
                        "R"
                    } else {
                        "Ø"
                    };
                    ([centre[0] + s, centre[1] + s], prefix, "")
                }
                Measure::Angle { a, .. } => match sketch.curve(*a).map(|c| &c.geometry) {
                    Some(Geometry::Line { a, b }) => {
                        let (p, q) = (sketch.at(*a), sketch.at(*b));
                        ([(p[0] + q[0]) / 2.0, (p[1] + q[1]) / 2.0], "", "°")
                    }
                    _ => continue,
                },
            };
            let Some(at) = frame.to_screen(anchor) else {
                continue;
            };
            let at = at + egui::vec2(0.0, -14.0);
            if let Some((id, text)) = &mut self.editing
                && *id == dimension.id
            {
                let id = *id;
                let mut done = None;
                egui::Area::new(egui::Id::unique(("dimension-edit", id.0)))
                    .fixed_pos(at - egui::vec2(40.0, 12.0))
                    .order(egui::Order::Foreground)
                    .show(ui.ctx(), |ui| {
                        egui::Frame::popup(ui.style()).show(ui, |ui| {
                            let label = ui.label(tr.tr("sketch-dimension-value"));
                            let edit = ui
                                .add(
                                    egui::TextEdit::singleline(text)
                                        .desired_width(80.0)
                                        .align(egui::Align2::LEFT_CENTER),
                                )
                                .labelled_by(label.id);
                            edit.request_focus();
                            if ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                                done = Some(true);
                            } else if ui.input(|i| i.key_pressed(egui::Key::Escape)) {
                                done = Some(false);
                            }
                        });
                    });
                match done {
                    Some(true) => {
                        let value = typed_value(text, per(&dimension.measure, self.units));
                        self.editing = None;
                        actions.push(self.run(
                            "sketch.set",
                            json!({ "dimension": id.to_string(), "value": value }),
                        ));
                    }
                    Some(false) => self.editing = None,
                    None => {}
                }
                continue;
            }
            let shown = dimension.value / per(&dimension.measure, self.units);
            let text = match &dimension.expression {
                Some(expression) => format!(
                    "{prefix}{}{suffix} = {expression}",
                    shapeit_numbers::format(shown, 2, comma)
                ),
                None => format!(
                    "{prefix}{}{suffix}",
                    shapeit_numbers::format(shown, 2, comma)
                ),
            };
            let galley = ui.painter().layout_no_wrap(
                text.clone(),
                egui::FontId::proportional(13.0),
                palette.text,
            );
            let rect = egui::Align2::CENTER_CENTER
                .anchor_size(at, galley.size())
                .expand(3.0);
            let response = ui
                .interact(
                    rect,
                    ui.scope_id().with(("dimension", dimension.id.0)),
                    egui::Sense::click(),
                )
                .on_hover_cursor(egui::CursorIcon::Text);
            response
                .widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, text.clone()));
            let painter = ui.painter_at(frame.rect);
            painter.rect_filled(rect, 3.0, palette.surface_raised);
            painter.rect_stroke(
                rect,
                3.0,
                egui::Stroke::new(
                    1.0,
                    if dimension.driving {
                        palette.border
                    } else {
                        palette.text_muted
                    },
                ),
                egui::StrokeKind::Inside,
            );
            painter.galley(rect.min + egui::vec2(3.0, 3.0), galley, palette.text);
            if response.double_clicked() || response.clicked() && self.tool == Tool::Dimension {
                let value = dimension.expression.clone().unwrap_or_else(|| {
                    let shown = dimension.value / per(&dimension.measure, self.units);
                    shapeit_numbers::format(shown, 3, comma)
                });
                self.editing = Some((dimension.id, value));
            }
        }
    }

    fn toolbar(
        &mut self,
        ui: &mut egui::Ui,
        rect: egui::Rect,
        palette: &Palette,
        tr: &Localizer,
        actions: &mut Vec<SketchAction>,
    ) {
        egui::Area::new(egui::Id::unique("sketch-toolbar"))
            .fixed_pos(rect.left_top() + egui::vec2(12.0, 8.0))
            .order(egui::Order::Foreground)
            .show(ui.ctx(), |ui| {
                egui::Frame::popup(ui.style())
                    .fill(palette.surface_raised)
                    .show(ui, |ui| {
                        ui.set_max_width((rect.width() - 48.0).max(200.0));
                        ui.horizontal_wrapped(|ui| {
                            ui.spacing_mut().item_spacing.x = 3.0;
                            for tool in Tool::ALL {
                                if tool_button(ui, tool, self.tool == tool, palette, tr).clicked() {
                                    self.set_tool(tool);
                                }
                            }
                            ui.separator();
                            self.plane_buttons(ui, tr, actions);
                            self.snap_menu(ui, palette, tr);
                            ui.spacing_mut().item_spacing.x = 6.0;
                            ui.separator();
                            let line = self.selected.iter().find(|id| {
                                id.starts_with('c')
                                    && sketch_line(self.solved.as_ref().map(|s| &s.0), id)
                            });
                            if ui
                                .button(tr.tr("cmd-extrude"))
                                .on_hover_text(tr.tr("sketch-sweep-hint"))
                                .clicked()
                            {
                                actions.push(SketchAction::Sweep {
                                    revolve: false,
                                    regions: self.regions.clone(),
                                    axis: None,
                                });
                            }
                            if ui
                                .button(tr.tr("cmd-revolve"))
                                .on_hover_text(tr.tr("sketch-revolve-hint"))
                                .clicked()
                            {
                                actions.push(SketchAction::Sweep {
                                    revolve: true,
                                    regions: self.regions.clone(),
                                    axis: line.cloned(),
                                });
                            }
                            if ui
                                .button(tr.tr("cmd-tube"))
                                .on_hover_text(tr.tr("sketch-tube-hint"))
                                .clicked()
                            {
                                actions.push(SketchAction::Tube);
                            }
                            ui.separator();
                            let done = egui::RichText::new(tr.tr("sketch-done"))
                                .color(palette.on_accent)
                                .strong();
                            if ui
                                .add(egui::Button::new(done).fill(palette.accent))
                                .on_hover_text(tr.tr("sketch-done-hint"))
                                .clicked()
                            {
                                actions.push(SketchAction::Exit);
                            }
                            // Last, so that what a selection adds moves
                            // nothing else.
                            self.copy_menus(ui, tr, palette, actions);
                        });
                    });
            });
    }

    /// The arguments of an array of `curves`, if the fields are numbers.
    fn pattern_args(&self, curves: &[String]) -> Option<Value> {
        let form = &self.pattern;
        let number = |text: &str| shapeit_numbers::evaluate_plain(text).ok();
        let length = |text: &str| Some(number(text)? * self.units.millimetres());
        let count = number(&form.count)?;
        let mut args = json!({ "curves": curves, "count": count });
        if form.circular {
            args["center"] = json!([length(&form.centre_x)?, length(&form.centre_y)?]);
            args["degrees"] = json!(number(&form.degrees)?);
            return Some(args);
        }
        let rows = number(&form.rows)?;
        let (step, row_step) = (length(&form.step)?, length(&form.row_step)?);
        if count < 2.0 {
            // Only rows: one column going up.
            args["count"] = json!(rows);
            args["step"] = json!([0.0, row_step]);
        } else {
            args["step"] = json!([step, 0.0]);
            if rows >= 2.0 {
                args["count2"] = json!(rows);
                args["step2"] = json!([0.0, row_step]);
            }
        }
        Some(args)
    }

    /// Array and mirror, for the chosen curves.
    fn copy_menus(
        &mut self,
        ui: &mut egui::Ui,
        tr: &Localizer,
        palette: &Palette,
        actions: &mut Vec<SketchAction>,
    ) {
        let curves: Vec<String> = self
            .selected
            .iter()
            .filter(|id| id.starts_with('c'))
            .cloned()
            .collect();
        if curves.is_empty() {
            return;
        }
        ui.separator();
        let config = || {
            egui::containers::menu::MenuConfig::new()
                .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
        };
        let unit = crate::units::unit_name(tr, self.units);
        egui::containers::menu::MenuButton::new(tr.tr("sketch-array"))
            .config(config())
            .ui(ui, |ui| {
                let form = &mut self.pattern;
                ui.horizontal(|ui| {
                    ui.selectable_value(&mut form.circular, false, tr.tr("sketch-array-rows"));
                    ui.selectable_value(&mut form.circular, true, tr.tr("sketch-array-round"));
                });
                let field = |ui: &mut egui::Ui, name: String, unit: &str, text: &mut String| {
                    ui.horizontal(|ui| {
                        let label = ui.label(name);
                        ui.add(
                            egui::TextEdit::singleline(text)
                                .desired_width(70.0)
                                .align(egui::Align2::LEFT_CENTER),
                        )
                        .labelled_by(label.id);
                        ui.label(unit);
                    });
                };
                field(ui, tr.tr("sketch-array-count"), "", &mut form.count);
                if form.circular {
                    field(
                        ui,
                        tr.tr("sketch-array-centre-x"),
                        &unit,
                        &mut form.centre_x,
                    );
                    field(
                        ui,
                        tr.tr("sketch-array-centre-y"),
                        &unit,
                        &mut form.centre_y,
                    );
                    field(ui, tr.tr("feature-degrees"), "°", &mut form.degrees);
                } else {
                    field(ui, tr.tr("sketch-array-step-x"), &unit, &mut form.step);
                    field(ui, tr.tr("sketch-array-rows-count"), "", &mut form.rows);
                    field(ui, tr.tr("sketch-array-step-y"), &unit, &mut form.row_step);
                }
                let make = egui::RichText::new(tr.tr("sketch-array-make")).color(palette.on_accent);
                if ui
                    .add(egui::Button::new(make).fill(palette.accent))
                    .clicked()
                    && let Some(args) = self.pattern_args(&curves)
                {
                    actions.push(self.run("sketch.pattern", args));
                    ui.close();
                }
            });
        // The line among the chosen ones that the others are turned over.
        let line = curves
            .iter()
            .rev()
            .find(|id| sketch_line(self.solved.as_ref().map(|s| &s.0), id))
            .cloned();
        egui::containers::menu::MenuButton::new(tr.tr("cmd-mirror")).ui(ui, |ui| {
            for (name, axis) in [
                (tr.tr("sketch-mirror-x"), "x"),
                (tr.tr("sketch-mirror-y"), "y"),
            ] {
                if ui.button(name).clicked() {
                    actions
                        .push(self.run("sketch.mirror", json!({ "curves": curves, "axis": axis })));
                    ui.close();
                }
            }
            if let Some(line) = &line
                && curves.len() > 1
                && ui.button(tr.tr("sketch-mirror-line")).clicked()
            {
                let others: Vec<&String> = curves.iter().filter(|c| *c != line).collect();
                actions.push(self.run("sketch.mirror", json!({ "curves": others, "axis": line })));
                ui.close();
            }
        });
    }

    /// What a drag of a handle has come to; Alt lets it go anywhere.
    fn amount(&self, ui: &egui::Ui, drag: &Drag, to: [f64; 2]) -> sketch_gizmo::Amount {
        let free = ui.input(|i| i.modifiers.alt);
        let step = if self.snapping.grid && !free {
            f64::from(self.snapping.grid_step) / 1000.0
        } else {
            0.0
        };
        let angle = if free {
            0.0
        } else {
            f64::from(self.snapping.angle)
        };
        drag.amount(to, step, angle)
    }

    /// The three world planes; the one the sketch lies on is pressed.
    fn plane_buttons(&self, ui: &mut egui::Ui, tr: &Localizer, actions: &mut Vec<SketchAction>) {
        use shapeit_sketch::PlaneSource;
        let now = self.solved.as_ref().map(|s| s.0.plane.source.clone());
        ui.spacing_mut().item_spacing.x = 2.0;
        for (name, label, source) in [
            ("xy", "XY", PlaneSource::Xy),
            ("xz", "XZ", PlaneSource::Xz),
            ("yz", "YZ", PlaneSource::Yz),
        ] {
            let on = now.as_ref() == Some(&source);
            if ui
                .selectable_label(on, label)
                .on_hover_text(tr.tr(plane_key(name)))
                .clicked()
                && !on
            {
                actions.push(self.run("sketch.plane", json!({ "plane": name })));
            }
        }
        ui.spacing_mut().item_spacing.x = 3.0;
    }

    /// What the pointer lands on, in a menu under one button.
    fn snap_menu(&mut self, ui: &mut egui::Ui, palette: &Palette, tr: &Localizer) {
        let name = tr.tr("snap-menu");
        let button = egui::Button::new("").min_size(egui::vec2(32.0, 32.0));
        let config = egui::containers::menu::MenuConfig::new()
            .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside);
        let (response, _) = egui::containers::menu::MenuButton::from_button(button)
            .config(config)
            .ui(ui, |ui| {
                ui.set_min_width(250.0);
                let s = &mut self.snapping;
                ui.checkbox(&mut s.objects, tr.tr("snap-objects"));
                ui.checkbox(&mut s.guides, tr.tr("snap-guides"));
                ui.checkbox(&mut s.grid, tr.tr("snap-to-grid"));
                ui.horizontal(|ui| {
                    ui.add_space(24.0);
                    ui.label(egui::RichText::new(tr.tr("snap-step")).color(palette.text_muted));
                    let mut step = f64::from(s.grid_step) / 1000.0;
                    let field = egui::DragValue::new(&mut step)
                        .range(0.001..=1000.0)
                        .speed(0.1)
                        .suffix(" mm");
                    if ui.add(field).changed() {
                        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
                        {
                            s.grid_step = (step * 1000.0).round() as u32;
                        }
                    }
                });
                ui.separator();
                ui.label(tr.tr("snap-angle"));
                ui.horizontal(|ui| {
                    for degrees in [0, 5, 15, 30, 45, 90] {
                        let label = if degrees == 0 {
                            tr.tr("snap-angle-any")
                        } else {
                            format!("{degrees}°")
                        };
                        ui.selectable_value(&mut s.angle, degrees, label);
                    }
                });
                ui.separator();
                ui.checkbox(&mut s.show_grid, tr.tr("snap-show-grid"));
                ui.label(
                    egui::RichText::new(tr.tr("snap-alt-hint"))
                        .small()
                        .color(palette.text_muted),
                );
            });
        response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, name.clone()));
        let icon = response.rect.shrink(6.0);
        crate::icons::paint(ui.painter(), crate::icons::Icon::Magnet, icon, palette.text);
        response.on_hover_text(name);
    }

    /// The sketch's status: an icon and words, and what can still move.
    fn status(
        &self,
        ui: &mut egui::Ui,
        rect: egui::Rect,
        solved: &Solved,
        palette: &Palette,
        tr: &Localizer,
    ) {
        let card = egui::Area::new(egui::Id::unique("sketch-status"))
            .pivot(egui::Align2::LEFT_BOTTOM)
            .fixed_pos(egui::pos2(
                rect.left() + 12.0,
                crate::islands::above(ui.ctx(), rect),
            ))
            .order(egui::Order::Foreground)
            .show(ui.ctx(), |ui| {
                egui::Frame::popup(ui.style()).show(ui, |ui| {
                    ui.horizontal(|ui| {
                        let (icon, _) =
                            ui.allocate_exact_size(egui::vec2(14.0, 14.0), egui::Sense::hover());
                        let c = icon.center();
                        let painter = ui.painter();
                        match solved.status {
                            Status::Defined => {
                                painter.circle_filled(c, 7.0, palette.success);
                                painter.line(
                                    vec![
                                        c + egui::vec2(-3.5, 0.0),
                                        c + egui::vec2(-1.0, 3.0),
                                        c + egui::vec2(4.0, -3.0),
                                    ],
                                    egui::Stroke::new(2.0, palette.surface),
                                );
                            }
                            Status::Under => {
                                painter.circle_stroke(
                                    c,
                                    6.0,
                                    egui::Stroke::new(2.0, palette.accent),
                                );
                            }
                            Status::Conflict => {
                                let s = egui::Stroke::new(2.5, palette.danger);
                                painter.line_segment(
                                    [c + egui::vec2(-5.0, -5.0), c + egui::vec2(5.0, 5.0)],
                                    s,
                                );
                                painter.line_segment(
                                    [c + egui::vec2(-5.0, 5.0), c + egui::vec2(5.0, -5.0)],
                                    s,
                                );
                            }
                        }
                        ui.label(tr.tr(solved.status.label_key()));
                        if solved.status == Status::Under {
                            ui.label(
                                egui::RichText::new(tr.tr_count(
                                    "sketch-freedom",
                                    "count",
                                    solved.dof as f64,
                                ))
                                .color(palette.text_muted),
                            );
                        }
                    });
                    if let Some(refusal) = &self.refusal {
                        ui.label(egui::RichText::new(refusal).color(palette.danger));
                    } else if self.tool.draws() {
                        ui.label(
                            egui::RichText::new(tr.tr("sketch-typing-hint"))
                                .small()
                                .color(palette.text_muted),
                        );
                    }
                });
            });
        // The step hint stands clear of it.
        ui.ctx()
            .data_mut(|d| d.insert_temp(status_id(), card.response.rect));
    }
}

/// Where the card saying how far the sketch is defined was last drawn.
pub(crate) fn status_id() -> egui::Id {
    egui::Id::unique("sketch-status-rect")
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::panic)]
mod tests {
    use super::*;

    #[test]
    fn dimensions_are_typed_in_the_document_units() {
        let line = Measure::Length {
            line: shapeit_sketch::CurveId(1),
        };
        let cm = shapeit_document::Units::Cm;
        assert_eq!(per(&line, cm), 10.0);
        assert_eq!(typed_value("2,5", per(&line, cm)), "25");
        // Angles stay in degrees; expressions go to the document as typed.
        let angle = Measure::Angle {
            a: shapeit_sketch::CurveId(1),
            b: shapeit_sketch::CurveId(2),
        };
        assert_eq!(typed_value("30", per(&angle, cm)), "30");
        assert_eq!(typed_value("w / 2", per(&line, cm)), "w / 2");
    }

    #[test]
    fn typed_numbers_take_a_comma_and_expressions() {
        assert_eq!(read_typed("12,5"), Some(vec![12.5]));
        assert_eq!(read_typed("40/2; 10"), Some(vec![20.0, 10.0]));
        assert_eq!(read_typed("1;2;3"), None);
        assert_eq!(read_typed(";"), None);
        assert_eq!(read_typed("abc"), None);
    }

    #[test]
    fn a_line_goes_on_from_its_end_until_it_closes() {
        let mut sketch = Sketch::new(shapeit_sketch::SketchPlane::xy());
        let mut mode = SketchMode::new(StepId(1));
        mode.spots.push(Spot::At([0.0, 0.0]));
        mode.spots.push(Spot::At([10.0, 0.0]));
        let action = mode.complete(&sketch).unwrap();
        let SketchAction::Run(name, args) = action else {
            panic!()
        };
        assert_eq!(name, "sketch.line");
        assert_eq!(args["sketch"], "s1");
        let line = sketch.add_line([0.0, 0.0], [10.0, 0.0]);
        let details = json!({ "added": { "curves": [line.to_string()] } });
        mode.after("sketch.line", Ok(&details), &sketch, Language::English);
        assert_eq!(
            mode.spots,
            vec![Spot::Point(
                sketch.curve(line).unwrap().geometry.points()[1]
            )]
        );
        // Typing a length goes on along the pointer.
        mode.typed = "5".into();
        let SketchAction::Run(_, args) = mode.apply_typed(&sketch, Some([10.0, 20.0])).unwrap()
        else {
            panic!()
        };
        assert_eq!(args["to"], json!([10.0, 5.0]));
        // A refusal is kept to show.
        mode.after("sketch.line", Err("conflict"), &sketch, Language::English);
        assert_eq!(mode.refusal.as_deref(), Some("conflict"));
        assert!(mode.spots.is_empty());
    }

    #[test]
    fn escape_steps_back_one_thing_at_a_time() {
        let mut mode = SketchMode::new(StepId(1));
        mode.spots.push(Spot::At([0.0, 0.0]));
        mode.selected.push("c1".into());
        assert!(mode.cancel());
        assert!(mode.spots.is_empty());
        assert!(mode.cancel());
        assert!(mode.selected.is_empty());
        assert!(mode.cancel());
        assert_eq!(mode.tool, Tool::Select);
        assert!(!mode.cancel());
    }

    #[test]
    fn curves_are_found_near_the_pointer() {
        let mut sketch = Sketch::new(shapeit_sketch::SketchPlane::xy());
        let line = sketch.add_line([0.0, 0.0], [10.0, 0.0]);
        let circle = sketch.add_circle([30.0, 0.0], 5.0).unwrap();
        assert_eq!(nearest_curve(&sketch, [5.0, 0.4], 1.0), Some(line));
        assert_eq!(nearest_curve(&sketch, [35.2, 0.0], 1.0), Some(circle));
        assert_eq!(nearest_curve(&sketch, [20.0, 10.0], 1.0), None);
    }
}
