//! The 3D view in the window: the drawn texture, the camera under mouse,
//! touchpad and touch, the orientation cube, and the note shown when the
//! picture comes from software rendering.

use eframe::egui;
use eframe::egui::Color32;
use eframe::egui_wgpu;
use shapeit_commands::CommandId;
use shapeit_commands::Navigation;
use shapeit_document::StepId;
use shapeit_document::commands::Part;
use shapeit_i18n::Localizer;
use shapeit_render::camera::{Camera, StandardView};
use shapeit_render::glam::{DVec2, DVec3};
#[cfg(test)]
use shapeit_render::viewport::MeshData;
use shapeit_render::viewport::{
    PLAIN_LOOK, Pattern, Scene, Style, Viewport, linear_colour, patterned,
};
use shapeit_ui_kit::Palette;

use crate::canvas::{self, Canvas, Coat};
use crate::document::Workspace;
use crate::picking::{self, Filter, View};

/// The texture handed to egui and the renderer that draws it.
struct Gpu {
    viewport: Viewport,
    /// The `content` of the meshes uploaded.
    uploaded: u64,
    /// The key of the environment uploaded.
    environment: u64,
    texture: Option<(egui::TextureId, u64)>,
    software: bool,
}

/// The most scan points drawn; more are thinned evenly.
const SCAN_DOTS: usize = 40_000;

#[derive(Default)]
pub struct ViewportPanel {
    pub camera: Camera,
    /// The bodies as they are drawn.
    pub(crate) canvas: Canvas,
    /// The user's saved scripts, offered in the context menu (plan Д-15).
    pub scripts: Vec<(String, std::path::PathBuf)>,
    /// A standard view was chosen since the app last looked.
    pub view_chosen: bool,
    /// Which drags turn and move the view.
    pub navigation: Navigation,
    /// Moving, turning or scaling was chosen for a body: its handles.
    pub body_tool: Option<(shapeit_commands::CommandId, shapeit_document::StepId)>,
    /// A primitive waiting for a click on the grid to be placed there.
    pub placing: Option<shapeit_core::Primitive>,
    /// The corners of a line in space being drawn.
    pub path: Option<Vec<[f64; 3]>>,
    /// A click picks a point of a scan to fit a surface to (Д-37).
    pub fitting: bool,
    /// Ctrl is held: an object dragged by its arrow leaves a copy behind.
    pub copy_held: bool,
    /// The point of a body the last press was on.
    clicked: Option<DVec3>,
    /// The middle of the wheel of the right button.
    wheel_at: egui::Pos2,
    /// Views turn smoothly to where they are sent.
    pub animate: bool,
    /// The size and thickness of the handles, from the settings.
    pub handle_look: crate::handles::Look,
    /// The plane the grid is drawn on: that of the sketch being drawn.
    pub grid_plane: Option<shapeit_render::viewport::GridPlane>,
    /// The flight in progress: from, to, and when it began.
    flight: Option<(Camera, Camera, Option<f64>)>,
    /// The point of a body the view turns round while it is dragged.
    pivot: Option<DVec3>,
    gpu: Option<Gpu>,
    /// The software-rendering note was closed for this session.
    software_note_closed: bool,
    /// Where a box selection started, while the left button drags.
    box_from: Option<egui::Pos2>,
    /// Shift or Ctrl was held when the left button went down: a click
    /// adds to the selection even if the key is let go before the button.
    add_on_press: bool,
    /// A size being changed in a field by its label, the text typed, and
    /// where the field is.
    size_edit: Option<(crate::size_edit::Editable, String, egui::Pos2)>,
    /// A handle being dragged: the handle as it was when the drag began,
    /// where along it the pointer took it, and the value so far (mm).
    grip: Option<(crate::handles::Handle, f64, f64)>,
    /// Moves along the dragged axis that would line the body up with
    /// another, found when the drag began.
    snap_to: Vec<f64>,
    /// The press being held has already opened the list of what is under it.
    held: bool,
    /// The arrow of an open card, shown instead of the selection's grips.
    pub card_handles: Vec<crate::handles::Handle>,
    /// Curves an open card can follow, the chosen one among them; a click
    /// on one chooses it.
    pub path_picks: Vec<(CurvePick, Vec<[f64; 3]>, bool)>,
    /// An open card keeps the body's own handles away.
    pub body_held: bool,
    /// The manipulator is on: the button by the cube.
    pub manipulator: bool,
    /// Faces, edges and corners are taken hold of and moved by themselves.
    pub elements: bool,
    /// No card is open that the manipulator would cut across.
    pub manipulator_free: bool,
    /// The picture of a body dragged and where it is drawn meanwhile.
    pub moved: Option<(u64, [[f32; 4]; 4])>,
    /// The view's area and its response in the last frame, for sketch
    /// mode, which draws over it.
    pub last: Option<(egui::Rect, egui::Response)>,
    /// Materials lit by the environment (plan phase 9).
    pub realistic: bool,
    /// The lighting environment of the realistic view and a key that
    /// changes with it; set by the window.
    pub environment: Option<std::sync::Arc<(u64, shapeit_render::env::EnvImage)>>,
}

/// How long a still press takes to list what lies under it.
const HOLD_SECONDS: f64 = 0.6;

/// What the panel asks the window to do.
#[derive(Debug, PartialEq)]
pub enum ViewportAction {
    /// Open help about the viewport.
    Help,
    /// A click picked this, or empty space; `add` when Shift or Ctrl was
    /// held.
    Pick {
        hit: Option<(StepId, Part)>,
        add: bool,
    },
    /// A box picked these.
    PickMany {
        hits: Vec<(StepId, Part)>,
        add: bool,
    },
    /// Run a command, from the context menu.
    Command(CommandId),
    /// Run a saved script on the document, from the context menu.
    Script(std::path::PathBuf),
    /// Hide the selected bodies.
    HideSelected,
    /// Show every body.
    ShowAll,
    /// Pick with this filter from now on.
    Filter(Filter),
    /// Change a size where it is shown; the value in millimetres, as
    /// shown (a diameter for a radius).
    SetSize(crate::size_edit::Target, f64),
    /// Several things lie under the pointer: offer them all.
    ListUnder {
        at: egui::Pos2,
        hits: Vec<(StepId, Part)>,
    },
    /// Pin the sizes of what is selected to the model.
    PinSizes,
    /// Remove pinned size `n`.
    Unpin(usize),
    /// Fit to the points of `scan` round `at`.
    FitScan { scan: StepId, at: [f64; 3] },
    /// Remove every pinned size.
    UnpinAll,
    /// A handle on the selection.
    Handle(HandleEvent),
    /// Put the primitive being placed with its base centre here, standing
    /// along this normal: a face's, or +z on the grid.
    Place([f64; 3], [f64; 3]),
    /// The next corner of the line in space.
    PathPoint([f64; 3]),
    /// The curve of this sketch was clicked for an open card.
    PickCurve(CurvePick),
}

/// What a drag of a handle does, in order: one start, drags, one end or
/// cancel.
#[derive(Debug, PartialEq)]
pub enum HandleEvent {
    Start(crate::handles::Grip),
    /// The value so far, in millimetres from where the drag began.
    Drag(f64),
    End,
    Cancel,
}

/// How near, in millimetres, a dragged body's face comes to another's
/// before it lines up with it.
const SNAP: f64 = 2.0;

/// The size of the scene shown when there is nothing to frame.
const EMPTY_RADIUS: f64 = 100.0;

impl ViewportPanel {
    pub fn set_view(&mut self, view: StandardView) {
        let mut to = self.destination();
        to.set_view(view);
        self.fly(to);
        self.view_chosen = true;
    }

    /// Turns the view to face a plane with `normal`.
    pub fn look_along(&mut self, normal: [f64; 3]) {
        let mut to = self.destination();
        to.look_along(DVec3::from_array(normal));
        self.fly(to);
        self.view_chosen = true;
    }

    /// Fits `bounds` (or an empty scene) into the view.
    pub fn frame_all(&mut self, bounds: Option<(DVec3, DVec3)>) {
        let mut to = self.destination();
        match bounds {
            Some((lo, hi)) => to.frame((lo + hi) / 2.0, ((hi - lo).length() / 2.0).max(1.0)),
            None => to.frame(DVec3::ZERO, EMPTY_RADIUS),
        }
        self.fly(to);
    }

    /// Where the view will stand once it stops moving.
    fn destination(&self) -> Camera {
        self.flight.map_or(self.camera, |(_, to, _)| to)
    }

    fn fly(&mut self, to: Camera) {
        if self.animate {
            self.flight = Some((self.camera, to, None));
        } else {
            self.camera = to;
        }
    }

    /// Moves a flight on by the time of this frame.
    fn step_flight(&mut self, ctx: &egui::Context) {
        const SECONDS: f64 = 0.25;
        let Some((from, to, began)) = self.flight else {
            return;
        };
        let now = ctx.input(|i| i.time);
        let began = began.unwrap_or(now);
        let t = (now - began) / SECONDS;
        if t >= 1.0 {
            self.camera = to;
            self.flight = None;
        } else {
            // Starts and stops gently.
            self.camera = from.toward(&to, t * t * (3.0 - 2.0 * t));
            self.flight = Some((from, to, Some(began)));
        }
        ctx.request_repaint();
    }

    /// A key that changes whenever the meshes would look different.
    fn mesh_key(workspace: &Workspace, palette: &Palette, realistic: bool) -> u64 {
        use std::hash::{Hash, Hasher};
        let document = workspace.document();
        let mut key = std::collections::hash_map::DefaultHasher::new();
        workspace.content.hash(&mut key);
        workspace.selection.hash(&mut key);
        workspace.parts.hash(&mut key);
        let v = &palette.viewport;
        let (added, changed, removed) = (
            palette.diff_added,
            palette.diff_changed,
            palette.diff_removed,
        );
        for colour in [v.faces, v.edges, v.selection, added, changed, removed] {
            colour.hash(&mut key);
        }
        let hidden = |id: &StepId| document.looks.get(id).is_some_and(|l| l.hidden);
        realistic.hash(&mut key);
        workspace.xray.hash(&mut key);
        workspace.touched.hash(&mut key);
        if let Some(heat) = &workspace.heat {
            (heat.body, heat.run).hash(&mut key);
        }
        if let Some(isolation) = &workspace.isolation {
            isolation.keep.hash(&mut key);
            isolation.ghost.hash(&mut key);
        }
        for id in workspace.built.meshes.keys() {
            hidden(id).hash(&mut key);
            if let Some(look) = document.looks.get(id) {
                look.material.hash(&mut key);
                look.colour.hash(&mut key);
                look.print.is_part().hash(&mut key);
                look.see_through.hash(&mut key);
            }
        }
        for m in &document.materials {
            format!("{m:?}").hash(&mut key);
        }
        key.finish()
    }

    /// The meshes of `workspace` as the viewport draws them, painted, and
    /// their key.
    #[cfg(test)]
    pub(crate) fn meshes(
        workspace: &Workspace,
        palette: &Palette,
        realistic: bool,
    ) -> (Vec<MeshData>, u64) {
        let coats = Self::coats(workspace, palette, realistic);
        let meshes = coats.iter().map(crate::canvas::painted).collect();
        (meshes, Self::mesh_key(workspace, palette, realistic))
    }

    /// How every body in view is to look. A frame asks only when the key of
    /// what is seen has changed.
    fn coats<'a>(workspace: &'a Workspace, palette: &'a Palette, realistic: bool) -> Vec<Coat<'a>> {
        let document = workspace.document();
        let v = &palette.viewport;
        let (added, changed, removed) = (
            palette.diff_added,
            palette.diff_changed,
            palette.diff_removed,
        );
        let hidden = |id: &StepId| document.looks.get(id).is_some_and(|l| l.hidden);
        // A body's colour: in the realistic view its material's, in
        // modelling the theme's unless it was given a material or colour.
        let appearance = |id: &StepId| -> (Color32, [f32; 4], f32) {
            let look = document.appearance(*id);
            let own = document
                .looks
                .get(id)
                .is_some_and(|l| !l.material.is_empty() || l.colour.is_some());
            let colour = if realistic || own {
                shapeit_ui_kit::material_colour(look.colour)
            } else {
                v.faces
            };
            let opacity = if realistic { look.opacity } else { 1.0 };
            let clear = document.looks.get(id).is_some_and(|l| l.see_through);
            let opacity = if clear { opacity.min(0.3) } else { opacity };
            // Under X-rays every body is glass with all its edges.
            let opacity = if workspace.xray {
                opacity.min(0.16)
            } else {
                opacity
            };
            (colour, look.shader(), opacity)
        };
        let mut out = Vec::new();

        // A proposal shows what it makes over the bodies as they are now:
        // new faces plain in the "added" colour, changed ones hatched in
        // the "changed" colour, and the old body seen through, the faces
        // it loses cross-hatched in the "removed" colour.
        if let Some(after) = &workspace.proposal_built {
            for (id, mesh) in &after.meshes {
                if hidden(id) {
                    continue;
                }
                let diff = workspace.diff.get(id);
                out.push(Coat {
                    key: canvas::key(*id, canvas::AFTER),
                    mesh,
                    material: PLAIN_LOOK,
                    heat: None,
                    ghost: false,
                    face: Box::new(move |face| match diff {
                        Some(d) if d.added.contains(&face) => linear_colour(added),
                        Some(d) if d.changed.contains(&face) => {
                            patterned(linear_colour(changed), Pattern::Hatched)
                        }
                        _ => linear_colour(v.faces),
                    }),
                    edge: Box::new(move |_| linear_colour(v.edges)),
                });
            }
            for (id, mesh) in &workspace.built.meshes {
                let Some(diff) = workspace.diff.get(id) else {
                    continue;
                };
                if hidden(id) || diff.removed.is_empty() {
                    continue;
                }
                out.push(Coat {
                    key: canvas::key(*id, canvas::BEFORE),
                    mesh,
                    material: PLAIN_LOOK,
                    heat: None,
                    ghost: true,
                    face: Box::new(move |face| {
                        if diff.removed.contains(&face) {
                            let mut c = linear_colour(removed);
                            c[3] = 0.6;
                            patterned(c, Pattern::CrossHatched)
                        } else {
                            let mut c = linear_colour(v.faces);
                            c[3] = 0.15;
                            c
                        }
                    }),
                    edge: Box::new(move |_| linear_colour(v.edges)),
                });
            }
            return out;
        }

        for (id, mesh) in &workspace.built.meshes {
            // Left out of an isolation: hidden, or seen through.
            let left_out = workspace.left_out(*id);
            if hidden(id) || (left_out && workspace.isolation.as_ref().is_some_and(|i| !i.ghost)) {
                continue;
            }
            let selected = workspace.selection.contains(id);
            let (colour, look, opacity) = appearance(id);
            let base = if workspace.touched.contains(id) {
                colour.lerp_to_gamma(changed, 0.6)
            } else if selected {
                // The realistic view keeps the material readable: the
                // selection shows mostly by its edges.
                colour.lerp_to_gamma(v.selection, if realistic { 0.18 } else { 0.45 })
            } else {
                colour
            };
            // In the realistic view only what is picked keeps its edges.
            let edges_shown = (!realistic || selected) && !left_out;
            let id = *id;
            let picked = move |part: Part| workspace.parts.contains(&(id, part));
            let body_edge = if selected && !workspace.parts.iter().any(|(b, _)| *b == id) {
                v.selection
            } else {
                v.edges
            };
            // A modifier or a support body only tells the slicer something:
            // it is seen through (plan Д-18).
            let helper = document.looks.get(&id).is_some_and(|l| !l.print.is_part());
            let opacity = if helper { opacity.min(0.35) } else { opacity };
            let opacity = if left_out { 0.14 } else { opacity };
            let glass = opacity < 0.999;
            let heat = workspace.heat.as_ref().filter(|h| h.body == id);
            out.push(Coat {
                key: canvas::key(id, canvas::BODY),
                mesh,
                material: look,
                heat,
                ghost: glass && heat.is_none(),
                face: Box::new(move |face| {
                    let mut c = linear_colour(if picked(Part::Face(mesh.face_root(face))) {
                        v.selection
                    } else {
                        base
                    });
                    c[3] = opacity;
                    c
                }),
                edge: Box::new(move |edge| {
                    if heat.is_some() {
                        linear_colour(v.edges)
                    } else if picked(Part::Edge(edge)) {
                        linear_colour(v.selection)
                    } else if edges_shown {
                        linear_colour(body_edge)
                    } else {
                        [0.0; 4]
                    }
                }),
            });
        }
        out
    }

    pub fn toggle_projection(&mut self) {
        self.camera.toggle_projection();
    }

    fn style(&self, palette: &Palette, scene: &shapeit_document::Scene) -> Style {
        let v = palette.viewport;
        let realistic = self.realistic && self.environment.is_some();
        Style {
            background_top: v.background_top,
            background_bottom: v.background_bottom,
            grid_minor: v.grid_minor,
            grid_major: v.grid_major,
            axis_x: v.axis_x,
            axis_y: v.axis_y,
            axis_z: v.axis_z,
            high_contrast: palette.high_contrast,
            realistic,
            exposure: scene.exposure,
            rotation: scene.rotation,
            environment: self.environment.as_ref().map_or(0, |e| e.0),
            transparent: false,
        }
    }

    // The window's parts a frame of the view draws from.
    #[allow(clippy::too_many_arguments)]
    pub fn show(
        &mut self,
        ui: &mut egui::Ui,
        render: Option<&egui_wgpu::RenderState>,
        palette: &Palette,
        tr: &Localizer,
        workspace: &Workspace,
        sketching: bool,
        sizes: Option<&crate::units::Sizes<'_>>,
    ) -> Vec<ViewportAction> {
        let rect = ui.available_rect_before_wrap();
        let response = ui
            .allocate_rect(rect, egui::Sense::click_and_drag())
            .on_hover_cursor(egui::CursorIcon::Default);
        let label = tr.tr("viewport-label");
        response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Canvas, true, label.clone()));
        // A panel that opens or closes beside the view must not move the
        // model from under the pointer.
        if let Some((before, _)) = &self.last
            && *before != rect
        {
            let by = before.center() - rect.center();
            // In perspective, near things move more than far ones: keep
            // still what the last click was on.
            let depth = self.clicked.map_or(1.0, |at| {
                let eye = self.camera.eye();
                let ahead = (self.camera.target - eye).normalize_or_zero();
                match self.camera.projection {
                    shapeit_render::camera::Projection::Perspective { .. } => {
                        ((at - eye).dot(ahead) / self.camera.distance).max(0.05)
                    }
                    shapeit_render::camera::Projection::Orthographic => 1.0,
                }
            });
            self.camera.pan(
                DVec2::new(f64::from(by.x), f64::from(by.y)) * depth,
                f64::from(rect.height()),
            );
        }
        if ui.input(|i| i.pointer.primary_pressed())
            && let Some(p) = ui.input(|i| i.pointer.press_origin())
            && rect.contains(p)
        {
            let camera = self.camera;
            let view = View {
                camera: &camera,
                width: f64::from(rect.width()),
                height: f64::from(rect.height()),
            };
            let d = p - rect.center();
            let (o, direction) = view.ray_of(DVec2::new(f64::from(d.x), f64::from(d.y)));
            self.clicked = workspace
                .hit(o, direction)
                .map(|(distance, _, _)| o + direction * distance);
        }
        self.step_flight(ui.ctx());
        self.copy_held = ui.input(|i| i.modifiers.command);
        if response.drag_started() {
            // Turning goes round what the drag began on.
            // Where the button went down, not where the pointer is by now.
            self.pivot = ui.input(|i| i.pointer.press_origin()).and_then(|p| {
                let camera = self.camera;
                let view = View {
                    camera: &camera,
                    width: f64::from(rect.width()),
                    height: f64::from(rect.height()),
                };
                let d = p - rect.center();
                let (o, direction) = view.ray_of(DVec2::new(f64::from(d.x), f64::from(d.y)));
                workspace
                    .hit(o, direction)
                    .map(|(distance, _, _)| o + direction * distance)
            });
        }
        self.navigate(ui, &response, rect);
        let mut actions = Vec::new();
        let camera = self.camera;
        let view = View {
            camera: &camera,
            width: f64::from(rect.width()),
            height: f64::from(rect.height()),
        };
        let local = |p: egui::Pos2| {
            let d = p - rect.center();
            DVec2::new(f64::from(d.x), f64::from(d.y))
        };
        self.last = Some((rect, response.clone()));
        let held = crate::keys::clicked_with(ui);
        let held = held.shift || held.command;
        if ui.input(|i| i.pointer.primary_pressed()) {
            self.add_on_press = held;
        }
        let add = held || self.add_on_press;
        let screen = |p: DVec3| {
            view.project(p)
                .map(|s| rect.center() + egui::vec2(s.x as f32, s.y as f32))
        };
        // The curve under the pointer, of those an open card can follow.
        let over_path = response.hover_pos().filter(|_| !sketching).and_then(|at| {
            self.path_picks
                .iter()
                .filter_map(|(step, line, _)| {
                    let points: Vec<egui::Pos2> =
                        line.iter().filter_map(|p| screen((*p).into())).collect();
                    let near = points
                        .windows(2)
                        .map(|w| from_segment(at, w[0], w[1]))
                        .fold(f32::INFINITY, f32::min);
                    (near < 8.0).then_some((near, step.clone()))
                })
                .min_by(|a, b| a.0.total_cmp(&b.0))
                .map(|(_, step)| step)
        });
        if let Some(step) = &over_path {
            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
            if response.clicked_by(egui::PointerButton::Primary) {
                actions.push(ViewportAction::PickCurve(step.clone()));
            }
        }
        // A primitive being placed: its outline follows the pointer on
        // the grid, a click puts it there.
        let placing = self.placing.clone().filter(|_| !sketching);
        let ground = |at: egui::Pos2| -> Option<DVec3> {
            let (o, d) = view.ray_of(local(at));
            if d.z.abs() < 1e-9 {
                return None;
            }
            let t = -o.z / d.z;
            let step = crate::handles::step(workspace.document().units);
            (t > 0.0).then(|| {
                let p = o + d * t;
                DVec3::new(
                    (p.x / step).round() * step,
                    (p.y / step).round() * step,
                    0.0,
                )
            })
        };
        // A face under the pointer, nearer than the grid, takes the shape.
        let face = |at: egui::Pos2| -> Option<(DVec3, DVec3)> {
            let (o, d) = view.ray_of(local(at));
            let (distance, body, _) = workspace.hit(o, d)?;
            if d.z.abs() >= 1e-9 && -o.z / d.z > 0.0 && -o.z / d.z < distance - 1e-6 {
                return None;
            }
            let mesh = workspace.built.meshes.get(&body)?;
            let normal = mesh
                .indices
                .as_chunks::<3>()
                .0
                .iter()
                .filter_map(|t| {
                    let [a, b, c] = [0, 1, 2].map(|k| {
                        let p = mesh.positions[t[k] as usize];
                        DVec3::new(f64::from(p[0]), f64::from(p[1]), f64::from(p[2]))
                    });
                    let t = crate::document::hit(o, d, [a, b, c])?;
                    ((t - distance).abs() < 1e-9).then(|| (b - a).cross(c - a).normalize_or_zero())
                })
                .next()?;
            let normal = if normal.dot(d) > 0.0 { -normal } else { normal };
            let step = crate::handles::step(workspace.document().units);
            let mut p = o + d * distance;
            // Whole steps across the face; the height is the face's own.
            for axis in 0..3 {
                if normal[axis].abs() < 0.5 {
                    p[axis] = (p[axis] / step).round() * step;
                }
            }
            (normal != DVec3::ZERO).then_some((p, normal))
        };
        // A line in space: the next corner snaps to a corner of a body,
        // else lies on a face or the grid; with Shift it rises straight
        // up from the last one.
        let next_corner = self.path.as_ref().filter(|_| !sketching).and_then(|path| {
            ui.input(|i| i.pointer.latest_pos())
                .filter(|p| rect.contains(*p))
                .and_then(|at| {
                    let step = crate::handles::step(workspace.document().units);
                    if let Some(&[x, y, z]) = path.last()
                        && ui.input(|i| i.modifiers.shift)
                    {
                        // The point of the upright line nearest the ray.
                        let (o, d) = view.ray_of(local(at));
                        let flat = d.x * d.x + d.y * d.y;
                        let t = ((x - o.x) * d.x + (y - o.y) * d.y) / flat.max(1e-9);
                        let up = (o.z + d.z * t - z) / step;
                        return Some(DVec3::new(x, y, z + up.round() * step));
                    }
                    let corner = workspace
                        .built
                        .meshes
                        .values()
                        .flat_map(|m| m.corners())
                        .map(|p| DVec3::new(p[0].into(), p[1].into(), p[2].into()))
                        .filter_map(|p| {
                            let near = screen(p)?.distance(at);
                            (near < 10.0).then_some((near, p))
                        })
                        .min_by(|a, b| a.0.total_cmp(&b.0))
                        .map(|(_, p)| p);
                    corner
                        .or_else(|| face(at).map(|(p, _)| p))
                        .or_else(|| ground(at))
                })
        });
        if let Some(p) = next_corner {
            ui.ctx().set_cursor_icon(egui::CursorIcon::Crosshair);
            if response.clicked_by(egui::PointerButton::Primary) {
                actions.push(ViewportAction::PathPoint(p.to_array()));
            }
        }
        let ghost = placing.as_ref().and_then(|_| {
            let at = ui
                .input(|i| i.pointer.latest_pos())
                .filter(|p| rect.contains(*p))?;
            face(at).or_else(|| ground(at).map(|p| (p, DVec3::Z)))
        });
        if let Some((p, n)) = ghost {
            ui.ctx().set_cursor_icon(egui::CursorIcon::Crosshair);
            if response.clicked_by(egui::PointerButton::Primary) {
                actions.push(ViewportAction::Place(p.to_array(), n.to_array()));
            }
        }
        let drawing = placing.is_some() || self.path.is_some();
        let handles = if sketching || drawing || self.body_held || self.size_edit.is_some() {
            Vec::new()
        } else if !self.card_handles.is_empty() {
            self.card_handles.clone()
        } else {
            // A tool stays in hand while its body is what is selected.
            let picked = crate::handles::body_of_selection(workspace);
            self.body_tool = self.body_tool.filter(|(_, body)| picked == Some(*body));
            let elements = if self.elements {
                crate::handles::element_handles(workspace)
            } else {
                Vec::new()
            };
            if !elements.is_empty() {
                elements
            } else {
                crate::handles::shown(
                    workspace,
                    self.manipulator && self.manipulator_free,
                    self.body_tool.map(|(tool, _)| tool),
                )
            }
        };
        let pointer = ui.input(|i| i.pointer.latest_pos());
        let hot = match &self.grip {
            Some(_) => None,
            None => pointer
                .filter(|p| rect.contains(*p))
                .and_then(|p| crate::handles::hit(&handles, p, self.handle_look, &screen)),
        };
        if hot.is_some() {
            ui.ctx().set_cursor_icon(egui::CursorIcon::Grab);
        }
        // A press on a grip starts a drag of it instead of a pick or a box.
        if let (Some(i), true) = (hot, ui.input(|i| i.pointer.primary_pressed()))
            && let Some(at) = pointer
        {
            let (o, d) = view.ray_of(local(at));
            if let Some(handle) = handles.get(i)
                && let handle = &Self::measuring(handle, &view)
                && let Some(t) = if handle.ring {
                    crate::handles::turn(handle, o, d)
                } else {
                    crate::handles::along(handle, o, d)
                }
            {
                actions.push(ViewportAction::Handle(HandleEvent::Start(
                    handle.grip.clone(),
                )));
                self.snap_to = crate::handles::snap_offsets(workspace, &handle.grip);
                self.grip = Some((handle.clone(), t, 0.0));
            }
        }
        let gripping = self.grip.is_some();
        if let Some((handle, start, value)) = &mut self.grip {
            let (fine, free) = ui.input(|i| (i.modifiers.shift, i.modifiers.command));
            if ui.input(|i| i.key_pressed(egui::Key::Escape)) {
                actions.push(ViewportAction::Handle(HandleEvent::Cancel));
                self.grip = None;
            } else if ui.input(|i| i.pointer.primary_down()) {
                if let Some(at) = pointer {
                    let (o, d) = view.ray_of(local(at));
                    if handle.ring {
                        // Degrees round the ring, by 5° steps; the turn
                        // goes on past a half turn.
                        if let Some(t) = crate::handles::turn(handle, o, d) {
                            let last = handle.turned;
                            let raw = last + crate::handles::wrap(t - *start - last);
                            handle.turned = raw;
                            *value = crate::handles::snapped(raw, 5.0, fine, free);
                        }
                    } else if let Some(t) = crate::handles::along(handle, o, d) {
                        let step = crate::handles::step(workspace.document().units);
                        *value = crate::handles::snapped(t - *start, step, fine, free);
                        // A face lined up with another body's wins within
                        // 2 mm, unless Ctrl is held.
                        let raw = t - *start;
                        if !free
                            && let Some(&d) = self
                                .snap_to
                                .iter()
                                .filter(|d| (**d - raw).abs() < SNAP)
                                .min_by(|a, b| (**a - raw).abs().total_cmp(&(**b - raw).abs()))
                        {
                            *value = d;
                        }
                    }
                }
                ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
                actions.push(ViewportAction::Handle(HandleEvent::Drag(*value)));
            } else {
                actions.push(ViewportAction::Handle(HandleEvent::Drag(*value)));
                actions.push(ViewportAction::Handle(HandleEvent::End));
                self.grip = None;
            }
        }
        // Holding the button still does what Alt and a click do.
        let pressed = ui.input(|i| {
            let moved = i.pointer.latest_pos().zip(i.pointer.press_origin());
            let still = moved.is_some_and(|(now, then)| now.distance(then) < 6.0);
            i.pointer
                .press_start_time()
                .filter(|_| i.pointer.primary_down() && still)
                .map(|t| i.time - t)
        });
        if ui.input(|i| i.pointer.primary_pressed()) {
            self.held = false;
        }
        if !sketching
            && !drawing
            && !self.fitting
            && !gripping
            && hot.is_none()
            && !self.held
            && response.is_pointer_button_down_on()
            && let Some(time) = pressed
            && let Some(at) = response.interact_pointer_pos()
        {
            if time >= HOLD_SECONDS {
                self.held = true;
                let hits = picking::under(workspace, view, local(at));
                actions.push(ViewportAction::ListUnder { at, hits });
            } else {
                ui.ctx()
                    .request_repaint_after(std::time::Duration::from_secs_f64(HOLD_SECONDS - time));
            }
        }
        if !sketching
            && !drawing
            && !self.fitting
            && !gripping
            && hot.is_none()
            && !self.held
            && over_path.is_none()
            && response.clicked_by(egui::PointerButton::Primary)
            && let Some(at) = response.interact_pointer_pos()
        {
            if ui.input(|i| i.modifiers.alt) {
                actions.push(ViewportAction::ListUnder {
                    at,
                    hits: picking::under(workspace, view, local(at)),
                });
            } else {
                actions.push(ViewportAction::Pick {
                    hit: picking::at(workspace, view, local(at), workspace.filter),
                    add,
                });
            }
        }
        // A right click on something not selected selects it first, so the
        // menu acts on what is under the pointer.
        if !sketching
            && response.secondary_clicked()
            && let Some(at) = response.interact_pointer_pos()
        {
            let hit = picking::at(workspace, view, local(at), workspace.filter);
            let selected = hit.is_some_and(|(body, part)| match part {
                Part::Body => workspace.selection.contains(&body),
                _ => workspace.parts.contains(&(body, part)),
            });
            if hit.is_some() && !selected {
                actions.push(ViewportAction::Pick { hit, add: false });
            }
        }
        // Left drag draws a box.
        if !sketching && !gripping && response.drag_started_by(egui::PointerButton::Primary) {
            self.box_from = ui.input(|i| i.pointer.press_origin());
        }
        let box_to = ui.input(|i| i.pointer.latest_pos());
        if let (Some(from), Some(to)) = (self.box_from, box_to)
            && response.drag_stopped()
        {
            self.box_from = None;
            actions.push(ViewportAction::PickMany {
                hits: picking::in_box(workspace, view, local(from), local(to), workspace.filter),
                add,
            });
        }

        let style = self.style(palette, &workspace.document().scene);
        let content = Self::mesh_key(workspace, palette, style.realistic);
        if self.canvas.shows != Some(content) {
            let coats = Self::coats(workspace, palette, style.realistic);
            let built = &workspace.built.meshes;
            let proposed = workspace.proposal_built.as_ref();
            self.canvas
                .update(workspace.content, content, &coats, |id| {
                    built.contains_key(&id) || proposed.is_some_and(|p| p.meshes.contains_key(&id))
                });
        }
        let ppp = ui.ctx().pixels_per_point();
        let scene = Scene {
            camera: self.camera,
            style,
            width: (rect.width() * ppp).round().max(1.0) as u32,
            height: (rect.height() * ppp).round().max(1.0) as u32,
            pixels_per_point: ppp,
            section: workspace
                .section
                .map(|c| shapeit_render::viewport::Section {
                    normal: c.normal.to_array(),
                    offset: c.offset,
                }),
            shadows: Self::shadows(workspace),
            content,
            plane: self.grid_plane,
        };
        let texture = render.and_then(|r| self.texture(r, &scene));
        match texture {
            Some(id) => {
                egui::Image::new((id, rect.size())).paint_at(ui, rect);
            }
            // Without a GPU (tests, `serve` before its renderer exists) the
            // background alone is drawn.
            None => {
                ui.painter()
                    .rect_filled(rect, 0.0, palette.viewport.background_bottom);
            }
        }

        let painter = ui.painter_at(rect);
        let picked_scan = Self::draw_scans(
            &painter,
            workspace,
            palette,
            &screen,
            self.fitting.then_some(()).and(pointer),
        );
        if self.fitting {
            ui.ctx().set_cursor_icon(egui::CursorIcon::Crosshair);
            if response.clicked_by(egui::PointerButton::Primary)
                && let Some((scan, at)) = picked_scan
            {
                actions.push(ViewportAction::FitScan { scan, at });
            }
        }
        Self::draw_vertices(&painter, workspace, palette, screen);
        if !sketching {
            let mm_per_point = camera.units_per_point(f64::from(rect.height()));
            Self::draw_datums(&painter, workspace, palette, mm_per_point, screen);
        }
        if !sketching {
            for (step, line, chosen) in &self.path_picks {
                let stroke = if *chosen {
                    egui::Stroke::new(3.0, palette.accent)
                } else if over_path.as_ref() == Some(step) {
                    egui::Stroke::new(3.0, palette.text)
                } else {
                    egui::Stroke::new(1.5, palette.text_muted)
                };
                let points = line.iter().filter_map(|p| screen((*p).into())).collect();
                painter.add(egui::Shape::line(points, stroke));
            }
        }
        // The line in space so far, and where its next corner would be.
        if let Some(path) = self.path.as_ref().filter(|_| !sketching) {
            let stroke = egui::Stroke::new(2.0, palette.accent);
            let corners: Vec<egui::Pos2> = path
                .iter()
                .map(|p| DVec3::from(*p))
                .chain(next_corner)
                .filter_map(&screen)
                .collect();
            for p in &corners {
                painter.circle_filled(*p, 3.0, palette.accent);
            }
            painter.add(egui::Shape::line(corners, stroke));
            if let Some(p) = next_corner
                && let (Some(c), Some(sizes)) = (screen(p), sizes)
            {
                let text = sizes.point(p.to_array());
                Self::badge(&painter, palette, c + egui::vec2(12.0, 12.0), &text);
            }
        }
        // The outline of a primitive being placed, where it would go.
        if let (Some(primitive), Some((p, n))) = (&placing, ghost) {
            let stroke = egui::Stroke::new(2.0, palette.accent);
            let turn = shapeit_render::glam::DQuat::from_rotation_arc(DVec3::Z, n);
            let outline: Vec<egui::Pos2> = footprint(primitive)
                .into_iter()
                .filter_map(|[x, y]| screen(p + turn * DVec3::new(x, y, 0.0)))
                .collect();
            painter.add(egui::Shape::closed_line(outline, stroke));
            if let Some(c) = screen(p) {
                painter.circle_filled(c, 3.0, palette.accent);
                if let Some(sizes) = sizes {
                    let text = sizes.point(p.to_array());
                    Self::badge(&painter, palette, c + egui::vec2(12.0, 12.0), &text);
                }
            }
        }
        let mut hovered = None;
        if !sketching
            && self.box_from.is_none()
            && !response.dragged()
            && let Some(at) = response.hover_pos()
        {
            hovered = picking::at(workspace, view, local(at), workspace.filter);
            Self::draw_hover(&painter, workspace, hovered, palette, screen);
        }
        if let Some(sizes) = sizes.filter(|_| !sketching) {
            let scene = crate::size_labels::Scene {
                rect,
                workspace,
                hovered,
                palette,
                sizes,
                tr,
                avoid: crate::handles::chips(&handles, self.handle_look, &screen),
            };
            match crate::size_labels::draw(ui, &scene, screen) {
                Some(crate::size_labels::LabelEvent::Edit(editable, at)) => {
                    let shown = editable.value / sizes.units.millimetres();
                    let text = shapeit_numbers::format(
                        shown,
                        sizes.decimals.max(3),
                        tr.language() == shapeit_i18n::Language::Russian,
                    );
                    self.size_edit = Some((editable, text, at));
                }
                Some(crate::size_labels::LabelEvent::Unpin(n)) => {
                    actions.push(ViewportAction::Unpin(n));
                }
                None => {}
            }
            self.size_field(ui, tr, sizes, &mut actions);
        }
        let v = palette.viewport;
        let colours = [v.axis_x, v.axis_y, v.axis_z, palette.accent];
        let ink = (palette.on_accent, v.background_bottom.gamma_multiply(0.6));
        match &self.grip {
            // The handle follows the value; the badge shows it by the
            // pointer.
            Some((handle, _, value)) => {
                let mut moved = handle.clone();
                if moved.ring {
                    moved.turned = *value;
                } else {
                    moved.origin += moved.direction * *value;
                }
                // An edge's grip pushed outward is a bevel by now.
                if let Some((grip, _)) = handle.grip.edge(*value) {
                    moved.grip = grip;
                }
                let look = self.handle_look;
                crate::handles::draw_dragged(&painter, &moved, look, colours, ink, &screen);
                if let (Some(at), Some(sizes)) = (pointer, sizes) {
                    let text = if handle.ring {
                        sizes.angle(*value)
                    } else if let Some(f) = handle.grip.factor(*value) {
                        format!("×{}", shapeit_numbers::format(f, 2, false))
                    } else if let Some((edge, size)) = handle.grip.edge(*value) {
                        let sign = match edge {
                            crate::handles::Grip::Chamfer { .. } => "C",
                            _ => "R",
                        };
                        format!("{sign} {}", sizes.length(size))
                    } else if let crate::handles::Grip::Depth { start } = handle.grip {
                        sizes.length(start + *value)
                    } else {
                        sizes.length(*value)
                    };
                    Self::badge(&painter, palette, at + egui::vec2(16.0, 18.0), &text);
                }
            }
            None => {
                let look = self.handle_look;
                crate::handles::draw(&painter, &handles, hot, look, colours, ink, &screen);
                // What the edge's grip does both ways.
                if let (Some(at), Some(handle)) = (pointer, hot.and_then(|i| handles.get(i)))
                    && handle.grip.edge(0.0).is_some()
                {
                    let hint = tr.tr("handle-edge-hint");
                    Self::badge(&painter, palette, at + egui::vec2(16.0, 18.0), &hint);
                }
            }
        }
        if let (Some(from), Some(to)) = (self.box_from, box_to)
            && response.dragged_by(egui::PointerButton::Primary)
        {
            // Left to right takes what is wholly inside: an outline.
            // Right to left takes what it touches: a filled box.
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

        if !sketching {
            self.filter_bar(ui, rect, palette, tr, workspace.filter, &mut actions);
            let scripts = &self.scripts;
            if response.secondary_clicked()
                && let Some(at) = response.interact_pointer_pos()
            {
                self.wheel_at = crate::wheel::centre(at, rect);
            }
            let beside = crate::wheel::beside(self.wheel_at, rect);
            let open = egui::Popup::context_menu(&response)
                .at_position(beside)
                .show(|ui| {
                    Self::context_menu(ui, tr, workspace, scripts, &mut actions);
                })
                .is_some();
            if open {
                let offered = crate::wheel::commands(workspace);
                if let Some(id) = crate::wheel::show(ui.ctx(), tr, self.wheel_at, offered) {
                    actions.push(ViewportAction::Command(id));
                    egui::Popup::close_all(ui.ctx());
                }
            }
        }
        self.orientation_cube(ui, rect, palette, tr);
        let switches = [
            (CommandId::ViewManipulator, self.manipulator),
            (CommandId::ViewElements, self.elements),
            (CommandId::ViewSizes, sizes.is_some()),
            (CommandId::ViewIsolate, workspace.isolation.is_some()),
            (CommandId::ViewSection, workspace.section.is_some()),
        ];
        Self::island(ui, rect, palette, tr, &switches, &mut actions);
        if self.gpu.as_ref().is_some_and(|g| g.software)
            && !self.software_note_closed
            && self.software_note(ui, rect, palette, tr)
        {
            actions.push(ViewportAction::Help);
        }
        actions
    }

    /// The handle as its drag is measured: a scale grip of several axes
    /// grows up and to the right, wherever the body is seen from.
    fn measuring(handle: &crate::handles::Handle, view: &View<'_>) -> crate::handles::Handle {
        let mut handle = handle.clone();
        if crate::handles::measured_upright(&handle.grip) {
            let (from, ahead) = view.ray_of(DVec2::ZERO);
            let (to, other) = view.ray_of(DVec2::new(1.0, -1.0));
            // Where both rays are as deep as the grip.
            let depth = (handle.origin - from).dot(ahead);
            let way = (to + other * depth) - (from + ahead * depth);
            if let Some(way) = way.try_normalize() {
                handle.direction = way;
            }
        }
        handle
    }

    /// A value by the pointer during a drag.
    fn badge(painter: &egui::Painter, palette: &Palette, at: egui::Pos2, text: &str) {
        let galley = painter.layout_no_wrap(
            text.to_owned(),
            egui::FontId::proportional(13.0),
            palette.text,
        );
        let area = egui::Rect::from_min_size(at, galley.size()).expand2(egui::vec2(6.0, 3.0));
        painter.rect(
            area,
            4.0,
            palette.surface,
            egui::Stroke::new(1.0, palette.accent),
            egui::StrokeKind::Outside,
        );
        painter.galley(at, galley, palette.text);
    }

    /// Picked vertices, as dots.
    /// Construction planes as a square of the accent colour round their
    /// origin, axes as a long line; each named by its id. Their size is
    /// kept on screen, not in millimetres.
    fn draw_datums(
        painter: &egui::Painter,
        workspace: &Workspace,
        palette: &Palette,
        mm_per_point: f64,
        screen: impl Fn(DVec3) -> Option<egui::Pos2>,
    ) {
        use shapeit_document::Operation;
        let stroke = egui::Stroke::new(1.5, palette.accent);
        let fill = palette.accent.gamma_multiply(0.12);
        let font = egui::FontId::proportional(12.0);
        for (id, op) in shapeit_document::datums::live(workspace.document()) {
            if workspace
                .document()
                .looks
                .get(&id)
                .is_some_and(|l| l.hidden)
            {
                continue;
            }
            let name = shapeit_document::datums::datum_id(id);
            match op {
                Operation::Plane { plane } => {
                    let plane = workspace.built.planes.get(&id).unwrap_or(plane);
                    let half = 90.0 * mm_per_point;
                    let o = DVec3::from_array(plane.origin);
                    let x = DVec3::from_array(plane.x_axis) * half;
                    let y = DVec3::from_array(plane.y_axis) * half;
                    let corners: Option<Vec<egui::Pos2>> = [-x - y, x - y, x + y, -x + y]
                        .into_iter()
                        .map(|c| screen(o + c))
                        .collect();
                    if let Some(corners) = corners {
                        let label = corners[3];
                        painter.add(egui::Shape::convex_polygon(corners, fill, stroke));
                        painter.text(
                            label + egui::vec2(4.0, 2.0),
                            egui::Align2::LEFT_TOP,
                            &name,
                            font.clone(),
                            palette.accent,
                        );
                    }
                }
                Operation::Axis { origin, direction } => {
                    let reach = 250.0 * mm_per_point;
                    let o = DVec3::from_array(*origin);
                    let d = DVec3::from_array(*direction) * reach;
                    if let (Some(a), Some(b)) = (screen(o - d), screen(o + d)) {
                        painter.add(egui::Shape::dashed_line(&[a, b], stroke, 8.0, 5.0));
                        painter.text(
                            b + egui::vec2(4.0, -2.0),
                            egui::Align2::LEFT_BOTTOM,
                            &name,
                            font.clone(),
                            palette.accent,
                        );
                    }
                }
                _ => {}
            }
        }
    }

    /// The points of scans as small dots, at most [`SCAN_DOTS`] of them;
    /// returns the point nearest `pointer` within a few points of it.
    fn draw_scans(
        painter: &egui::Painter,
        workspace: &Workspace,
        palette: &Palette,
        screen: &impl Fn(DVec3) -> Option<egui::Pos2>,
        pointer: Option<egui::Pos2>,
    ) -> Option<(StepId, [f64; 3])> {
        let scans = workspace.scans();
        let total: usize = scans.iter().map(|s| s.1.len()).sum();
        if total == 0 {
            return None;
        }
        let step = total.div_ceil(SCAN_DOTS).max(1);
        let color = palette.viewport.edges.gamma_multiply(0.85);
        let mut mesh = egui::Mesh::default();
        let mut best: Option<(f32, StepId, [f64; 3])> = None;
        let r = 1.1;
        for (id, points) in &scans {
            for p in points.iter().step_by(step) {
                let Some(s) = screen(DVec3::from(*p)) else {
                    continue;
                };
                if !painter.clip_rect().contains(s) {
                    continue;
                }
                mesh.add_colored_rect(
                    egui::Rect::from_center_size(s, egui::vec2(2.0 * r, 2.0 * r)),
                    color,
                );
                if let Some(at) = pointer {
                    let d = s.distance(at);
                    if d < 10.0 && best.is_none_or(|b| d < b.0) {
                        best = Some((d, *id, *p));
                    }
                }
            }
        }
        painter.add(egui::Shape::mesh(mesh));
        if let Some((_, _, p)) = best
            && let Some(s) = screen(DVec3::from(p))
        {
            painter.circle_stroke(s, 7.0, egui::Stroke::new(2.0, palette.accent));
        }
        best.map(|b| (b.1, b.2))
    }

    fn draw_vertices(
        painter: &egui::Painter,
        workspace: &Workspace,
        palette: &Palette,
        screen: impl Fn(DVec3) -> Option<egui::Pos2>,
    ) {
        let mut corners: std::collections::HashMap<StepId, Vec<[f32; 3]>> = Default::default();
        for &(body, part) in &workspace.parts {
            let Part::Vertex(k) = part else { continue };
            let Some(mesh) = workspace.built.meshes.get(&body) else {
                continue;
            };
            let list = corners.entry(body).or_insert_with(|| mesh.corners());
            if let Some(p) = list
                .get(k)
                .and_then(|p| screen(DVec3::from(p.map(f64::from))))
            {
                painter.circle(
                    p,
                    4.5,
                    palette.viewport.selection,
                    egui::Stroke::new(1.5, palette.viewport.background_bottom),
                );
            }
        }
    }

    /// What a click would pick, outlined: an edge or a vertex near the
    /// pointer.
    /// The footprints of the bodies on view, the lowest first.
    fn shadows(workspace: &Workspace) -> [Option<[f64; 5]>; shapeit_render::viewport::SHADOWS] {
        let looks = &workspace.document().looks;
        let mut all: Vec<[f64; 5]> = workspace
            .built
            .mass
            .iter()
            .filter(|(id, _)| !looks.get(id).is_some_and(|l| l.hidden))
            .filter(|(id, _)| {
                workspace
                    .isolation
                    .as_ref()
                    .is_none_or(|i| i.keep.contains(id))
            })
            .map(|(_, m)| [m.min[0], m.min[1], m.max[0], m.max[1], m.min[2]])
            .collect();
        all.sort_by(|a, b| a[4].total_cmp(&b[4]));
        std::array::from_fn(|i| all.get(i).copied())
    }

    fn draw_hover(
        painter: &egui::Painter,
        workspace: &Workspace,
        under: Option<(StepId, Part)>,
        palette: &Palette,
        screen: impl Fn(DVec3) -> Option<egui::Pos2>,
    ) {
        let colour = palette.viewport.selection.gamma_multiply(0.7);
        match under {
            Some((body, Part::Edge(k))) => {
                let Some(line) = workspace.built.meshes.get(&body).map(|m| m.edge_line(k)) else {
                    return;
                };
                let points: Vec<egui::Pos2> = line
                    .iter()
                    .filter_map(|p| screen(DVec3::from(p.map(f64::from))))
                    .collect();
                painter.add(egui::Shape::line(points, egui::Stroke::new(3.0, colour)));
            }
            Some((body, Part::Vertex(k))) => {
                let Some(p) = workspace
                    .built
                    .meshes
                    .get(&body)
                    .and_then(|m| m.corners().get(k).copied())
                    .and_then(|p| screen(DVec3::from(p.map(f64::from))))
                else {
                    return;
                };
                painter.circle_stroke(p, 6.0, egui::Stroke::new(2.0, colour));
            }
            _ => {}
        }
    }

    /// The buttons along the top left that choose what a click picks.
    fn filter_bar(
        &mut self,
        ui: &mut egui::Ui,
        rect: egui::Rect,
        palette: &Palette,
        tr: &Localizer,
        current: Filter,
        actions: &mut Vec<ViewportAction>,
    ) {
        let bar = egui::Rect::from_min_size(
            rect.left_bottom() + egui::vec2(12.0, -44.0),
            egui::vec2((rect.width() - 24.0).max(0.0), 32.0),
        );
        if !rect.contains_rect(bar) {
            return;
        }
        let mut child = ui.new_child(egui::UiBuilder::new().max_rect(bar));
        let shown = crate::layout::bar_frame(palette).show(&mut child, |ui| {
            ui.horizontal(|ui| {
                ui.set_min_height(crate::layout::BAR_BUTTON);
                ui.spacing_mut().item_spacing.x = 2.0;
                for filter in Filter::ALL {
                    let name = tr.tr(filter.label_key());
                    let on = current == filter;
                    if filter_button(ui, palette, filter, on, &name)
                        .on_hover_text(format!("{}: {name}", tr.tr("pick-filter")))
                        .clicked()
                    {
                        actions.push(ViewportAction::Filter(filter));
                    }
                }
            });
        });
        ui.ctx().data_mut(|d| {
            d.insert_temp(
                egui::Id::unique(crate::layout::FILTER_BAR),
                shown.response.rect,
            );
        });
    }

    /// The field a size is changed in, by its label.
    fn size_field(
        &mut self,
        ui: &egui::Ui,
        tr: &Localizer,
        sizes: &crate::units::Sizes<'_>,
        actions: &mut Vec<ViewportAction>,
    ) {
        let Some((editable, text, at)) = &mut self.size_edit else {
            return;
        };
        let mut done = None;
        egui::Area::new(egui::Id::unique("size-edit"))
            .fixed_pos(*at)
            .order(egui::Order::Foreground)
            .show(ui.ctx(), |ui| {
                egui::Frame::popup(ui.style()).show(ui, |ui| {
                    ui.horizontal(|ui| {
                        let label = ui.label(tr.tr("size-new-value"));
                        let field = ui
                            .add(egui::TextEdit::singleline(text).desired_width(90.0))
                            .labelled_by(label.id);
                        field.request_focus();
                        ui.label(crate::units::unit_name(tr, sizes.units));
                    });
                    if ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                        done = Some(true);
                    } else if ui.input(|i| i.key_pressed(egui::Key::Escape)) {
                        done = Some(false);
                    }
                });
            });
        match done {
            Some(true) => {
                if let Ok(value) = shapeit_numbers::evaluate_plain(text) {
                    actions.push(ViewportAction::SetSize(
                        editable.target,
                        value * sizes.units.millimetres(),
                    ));
                }
                self.size_edit = None;
            }
            Some(false) => self.size_edit = None,
            None => {}
        }
    }

    fn context_menu(
        ui: &mut egui::Ui,
        tr: &Localizer,
        workspace: &Workspace,
        scripts: &[(String, std::path::PathBuf)],
        actions: &mut Vec<ViewportAction>,
    ) {
        let bodies = workspace.selection.len();
        let mut command = |ui: &mut egui::Ui, id: CommandId, enabled: bool| {
            let Some(found) = shapeit_commands::find(id) else {
                return;
            };
            if ui
                .add_enabled(enabled, egui::Button::new(tr.tr(found.label_key)))
                .clicked()
            {
                actions.push(ViewportAction::Command(id));
                ui.close();
            }
        };
        // Plan Д-41: what is offered follows what is picked.
        let picked_body = bodies == 1 && workspace.parts.is_empty();
        let faces: Vec<_> = workspace
            .parts
            .iter()
            .filter_map(|&(body, part)| match part {
                Part::Face(_) => workspace.measure(body, part),
                _ => None,
            })
            .collect();
        let edges = workspace
            .parts
            .iter()
            .any(|(_, part)| matches!(part, Part::Edge(_)));
        let round = faces.iter().any(|m| {
            matches!(
                m.measure,
                shapeit_core::measure::Measure::Face {
                    shape: shapeit_core::measure::FaceShape::Cylinder { .. },
                    ..
                }
            )
        });
        if !faces.is_empty() {
            command(ui, CommandId::PushPull, true);
            command(ui, CommandId::OffsetFaces, true);
            command(ui, CommandId::Draft, true);
            if round {
                command(ui, CommandId::Thread, true);
                command(ui, CommandId::DeleteFaces, true);
            }
            command(ui, CommandId::NewSketch, true);
            command(ui, CommandId::SelectSimilar, true);
            ui.separator();
        }
        if edges {
            command(ui, CommandId::Fillet, true);
            command(ui, CommandId::Chamfer, true);
            command(ui, CommandId::SelectSimilar, true);
            ui.separator();
        }
        if picked_body {
            for id in [
                CommandId::MoveBody,
                CommandId::RotateBody,
                CommandId::Scale,
                CommandId::Copy,
                CommandId::Mirror,
                CommandId::Pattern,
                CommandId::Shell,
                CommandId::Split,
            ] {
                command(ui, id, true);
            }
            ui.separator();
        }
        if bodies >= 2 {
            command(ui, CommandId::MoveBody, true);
            command(ui, CommandId::RotateBody, true);
            command(ui, CommandId::Copy, true);
            command(ui, CommandId::Mirror, true);
            command(ui, CommandId::Union, true);
            command(ui, CommandId::Subtract, true);
            command(ui, CommandId::Intersect, true);
            ui.separator();
        }
        if bodies == 0 && workspace.parts.is_empty() {
            for id in [
                CommandId::AddBox,
                CommandId::AddCylinder,
                CommandId::AddSphere,
                CommandId::NewSketch,
                CommandId::ConstructionPlane,
            ] {
                command(ui, id, true);
            }
            ui.separator();
            command(ui, CommandId::ViewFrame, true);
            ui.menu_button(tr.tr("menu-views"), |ui| {
                for id in [
                    CommandId::ViewIsometric,
                    CommandId::ViewFront,
                    CommandId::ViewTop,
                    CommandId::ViewRight,
                ] {
                    command(ui, id, true);
                }
            });
            ui.separator();
        }
        command(ui, CommandId::Delete, bodies >= 1);
        command(ui, CommandId::Material, bodies >= 1);
        if bodies >= 1 {
            ui.menu_button(tr.tr("menu-print"), |ui| {
                command(ui, CommandId::PrintOrientation, true);
                command(ui, CommandId::PrintEstimate, true);
                command(ui, CommandId::Lattice, true);
                command(
                    ui,
                    CommandId::Relief,
                    workspace
                        .parts
                        .iter()
                        .any(|(_, p)| matches!(p, shapeit_document::commands::Part::Face(_))),
                );
                command(ui, CommandId::Mold, true);
                command(ui, CommandId::SlicerExport, true);
            });
        }
        if ui
            .add_enabled(
                !workspace.parts.is_empty(),
                egui::Button::new(tr.tr("menu-pin-sizes")),
            )
            .clicked()
        {
            actions.push(ViewportAction::PinSizes);
            ui.close();
        }
        if ui
            .add_enabled(
                !workspace.document().pins.is_empty(),
                egui::Button::new(tr.tr("menu-unpin-sizes")),
            )
            .clicked()
        {
            actions.push(ViewportAction::UnpinAll);
            ui.close();
        }
        if ui
            .add_enabled(bodies >= 1, egui::Button::new(tr.tr("menu-hide-selected")))
            .clicked()
        {
            actions.push(ViewportAction::HideSelected);
            ui.close();
        }
        if ui.button(tr.tr("menu-show-all")).clicked() {
            actions.push(ViewportAction::ShowAll);
            ui.close();
        }
        if ui
            .add_enabled(
                bodies >= 1,
                egui::Button::new(tr.tr("menu-clear-selection")),
            )
            .clicked()
        {
            actions.push(ViewportAction::Pick {
                hit: None,
                add: false,
            });
            ui.close();
        }
        ui.separator();
        // The user's own commands next to the program's.
        if !scripts.is_empty() {
            ui.menu_button(tr.tr("menu-scripts"), |ui| {
                for (name, path) in scripts {
                    if ui.button(name).clicked() {
                        actions.push(ViewportAction::Script(path.clone()));
                        ui.close();
                    }
                }
            });
        }
        if ui.button(tr.tr("cmd-find-command")).clicked() {
            actions.push(ViewportAction::Command(CommandId::FindCommand));
            ui.close();
        }
        ui.menu_button(tr.tr("pick-filter"), |ui| {
            for filter in Filter::ALL {
                if ui
                    .radio(workspace.filter == filter, tr.tr(filter.label_key()))
                    .clicked()
                {
                    actions.push(ViewportAction::Filter(filter));
                    ui.close();
                }
            }
        });
        if ui.button(tr.tr("menu-viewport-help")).clicked() {
            actions.push(ViewportAction::Help);
            ui.close();
        }
    }

    fn texture(
        &mut self,
        render: &egui_wgpu::RenderState,
        scene: &Scene,
    ) -> Option<egui::TextureId> {
        let gpu = self.gpu.get_or_insert_with(|| Gpu {
            viewport: Viewport::new(&render.device),
            uploaded: 0,
            environment: 0,
            texture: None,
            software: render.adapter.get_info().device_type == egui_wgpu::wgpu::DeviceType::Cpu,
        });
        if gpu.uploaded != scene.content {
            for (key, made) in self.canvas.pending.drain() {
                gpu.viewport.upload(
                    &render.device,
                    key,
                    &made.vertices,
                    &made.indices,
                    &made.edges,
                );
            }
            gpu.viewport.retain(|key| self.canvas.keeps(key));
            gpu.viewport.paint(&render.device, &self.canvas.paints);
            gpu.uploaded = scene.content;
        }
        if let Some(env) = &self.environment
            && gpu.environment != env.0
        {
            gpu.viewport
                .set_environment(&render.device, &render.queue, &env.1);
            gpu.environment = env.0;
        }
        gpu.viewport.set_moved(&render.queue, self.moved);
        gpu.viewport.render(&render.device, &render.queue, scene);
        let generation = gpu.viewport.generation();
        let view = gpu.viewport.view()?;
        let filter = egui_wgpu::wgpu::FilterMode::Nearest;
        let mut renderer = render.renderer.write();
        match gpu.texture {
            Some((id, seen)) if seen == generation => Some(id),
            Some((id, _)) => {
                renderer.update_egui_texture_from_wgpu_texture(&render.device, view, filter, id);
                gpu.texture = Some((id, generation));
                Some(id)
            }
            None => {
                let id = renderer.register_native_texture(&render.device, view, filter);
                gpu.texture = Some((id, generation));
                Some(id)
            }
        }
    }

    /// The drags of the key preset turn and move the view (by default
    /// right drag turns it, middle drag or Shift + right drag moves it);
    /// the wheel and pinch zoom to the pointer.
    fn navigate(&mut self, ui: &egui::Ui, response: &egui::Response, rect: egui::Rect) {
        let height = f64::from(rect.height());
        let modifiers = ui.input(|i| i.modifiers);
        let delta = response.drag_delta();
        let delta = DVec2::new(f64::from(delta.x), f64::from(delta.y));
        let dragged = |drag: &shapeit_commands::Drag| {
            response.dragged_by(drag.button) && drag.is(drag.button, modifiers)
        };
        if self.navigation.pan.iter().any(dragged) {
            self.flight = None;
            self.camera.pan(delta, height);
        } else if dragged(&self.navigation.orbit) {
            self.flight = None;
            match self.pivot {
                Some(pivot) => self.camera.orbit_about(pivot, delta),
                None => self.camera.orbit(delta),
            }
        }

        if let Some(touch) = ui.input(|i| i.multi_touch()) {
            let t = touch.translation_delta;
            self.camera
                .pan(DVec2::new(f64::from(t.x), f64::from(t.y)), height);
            let centre = touch.start_pos - rect.center();
            self.zoom(f64::from(touch.zoom_delta), centre, height);
            return;
        }
        if response.hovered() {
            let (scroll, pinch, pointer) = ui.input(|i| {
                (
                    i.smooth_scroll_delta.y,
                    i.zoom_delta(),
                    i.pointer.hover_pos(),
                )
            });
            let at = pointer.map_or(egui::Vec2::ZERO, |p| p - rect.center());
            let factor = (f64::from(scroll) * 0.0015).exp() * f64::from(pinch);
            self.zoom(factor, at, height);
        }
    }

    fn zoom(&mut self, factor: f64, at: egui::Vec2, height: f64) {
        if (factor - 1.0).abs() > 1e-6 {
            self.flight = None;
            self.camera
                .zoom(factor, DVec2::new(f64::from(at.x), f64::from(at.y)), height);
        }
    }

    /// The island in the corner, above the pick filter: clear of the bar of
    /// actions in the middle of the bottom: what is switched over the view.
    fn island(
        ui: &mut egui::Ui,
        rect: egui::Rect,
        palette: &Palette,
        tr: &Localizer,
        switches: &[(CommandId, bool)],
        actions: &mut Vec<ViewportAction>,
    ) {
        let bar = egui::Rect::from_min_size(
            rect.left_bottom() + egui::vec2(12.0, -84.0),
            egui::vec2((rect.width() - 24.0).max(0.0), 32.0),
        );
        if !rect.contains_rect(bar) {
            return;
        }
        let mut child = ui.new_child(egui::UiBuilder::new().max_rect(bar));
        let shown = crate::layout::bar_frame(palette).show(&mut child, |ui| {
            ui.horizontal(|ui| {
                ui.set_min_height(crate::layout::BAR_BUTTON);
                ui.spacing_mut().item_spacing.x = 2.0;
                for &(id, on) in switches {
                    let Some(found) = shapeit_commands::find(id) else {
                        continue;
                    };
                    let name = tr.tr(found.label_key);
                    let (area, response) = ui.allocate_exact_size(
                        egui::Vec2::splat(crate::layout::BAR_BUTTON),
                        egui::Sense::click(),
                    );
                    response.widget_info(|| {
                        egui::WidgetInfo::selected(egui::Role::Button, true, on, name.clone())
                    });
                    let (fill, ink) = if on {
                        (palette.accent, palette.on_accent)
                    } else if response.hovered() {
                        (palette.surface_raised, palette.text)
                    } else {
                        (egui::Color32::TRANSPARENT, palette.text)
                    };
                    let painter = ui.painter();
                    painter.rect_filled(area, 6.0, fill);
                    crate::toolbar::paint(
                        painter,
                        id,
                        area.shrink(5.0),
                        ink,
                        fill,
                        palette.surface_raised,
                    );
                    let hint = if id == CommandId::ViewManipulator {
                        tr.tr("manipulator-hint")
                    } else {
                        name.clone()
                    };
                    if response.on_hover_text(hint).clicked() {
                        actions.push(ViewportAction::Command(id));
                    }
                }
            });
        });
        ui.ctx().data_mut(|d| {
            d.insert_temp(egui::Id::unique(crate::layout::ISLAND), shown.response.rect);
        });
    }

    /// The cube in the top right corner; a click on a face turns the view
    /// to it.
    fn orientation_cube(
        &mut self,
        ui: &mut egui::Ui,
        rect: egui::Rect,
        palette: &Palette,
        tr: &Localizer,
    ) {
        const SIZE: f32 = 128.0;
        let area = egui::Rect::from_min_size(
            egui::pos2(rect.right() - SIZE - 12.0, rect.top() + 12.0),
            egui::vec2(SIZE, SIZE),
        );
        if !rect.contains_rect(area) {
            return;
        }
        let response = ui.interact(
            area,
            ui.make_persistent_id("orientation-cube"),
            egui::Sense::click(),
        );
        let label = tr.tr("viewcube-label");
        response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, label.clone()));
        let (right, up) = self.camera.right_up();
        let back = self.camera.back();
        let centre = area.center();
        let scale = f64::from(SIZE) * 0.40;
        let project = |p: DVec3| {
            egui::pos2(
                centre.x + (p.dot(right) * scale) as f32,
                centre.y - (p.dot(up) * scale) as f32,
            )
        };
        let faces = [
            (DVec3::NEG_Y, StandardView::Front, "cmd-view-front"),
            (DVec3::Y, StandardView::Back, "cmd-view-back"),
            (DVec3::X, StandardView::Right, "cmd-view-right"),
            (DVec3::NEG_X, StandardView::Left, "cmd-view-left"),
            (DVec3::Z, StandardView::Top, "cmd-view-top"),
            (DVec3::NEG_Z, StandardView::Bottom, "cmd-view-bottom"),
        ];
        let pointer = response.hover_pos();
        let mut clicked = None;
        let mut hovered_name = None;
        let painter = ui.painter_at(area);
        // Axes from the cube's corner, coloured like the grid's; drawn
        // first so the cube hides what is behind it.
        let origin = DVec3::splat(-0.5);
        let v = palette.viewport;
        for (axis, color) in [
            (DVec3::X, v.axis_x),
            (DVec3::Y, v.axis_y),
            (DVec3::Z, v.axis_z),
        ] {
            painter.line_segment(
                [project(origin), project(origin + axis * 1.25)],
                egui::Stroke::new(2.0, color),
            );
        }
        for (normal, view, key) in faces {
            let facing = normal.dot(back);
            if facing <= 1e-3 {
                continue;
            }
            // Two axes across the face.
            let a = if normal.z.abs() > 0.5 {
                DVec3::X
            } else {
                DVec3::Z
            };
            let b = normal.cross(a);
            let c = normal * 0.5;
            let corners: Vec<egui::Pos2> = [(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)]
                .iter()
                .map(|(s, t)| project(c + a * (0.5 * s) + b * (0.5 * t)))
                .collect();
            let hovered = pointer.is_some_and(|p| inside(&corners, p));
            let fill = if hovered {
                hovered_name = Some(tr.tr(key));
                palette.accent
            } else {
                // Faces turned to the viewer are a little lighter.
                palette
                    .surface_raised
                    .lerp_to_gamma(palette.text, 0.04 + 0.10 * facing as f32)
            };
            painter.add(egui::Shape::convex_polygon(
                corners.clone(),
                fill,
                egui::Stroke::new(1.0, palette.border),
            ));
            if facing > 0.35 {
                let text = if hovered {
                    palette.on_accent
                } else {
                    palette.text
                };
                // The label must fit inside the face as it is seen: the
                // smaller font is tried, and no label beats an overlap.
                let room = width_through_centre(&corners, project(c)) * 0.85;
                for size in [12.0, 10.0] {
                    let galley =
                        painter.layout_no_wrap(tr.tr(key), egui::FontId::proportional(size), text);
                    if galley.size().x <= room {
                        let at = project(c) - galley.size() / 2.0;
                        painter.galley(at, galley, text);
                        break;
                    }
                }
            }
            if hovered && response.clicked() {
                clicked = Some(view);
            }
        }
        if let Some(name) = hovered_name {
            response.on_hover_text(name);
        }
        if let Some(view) = clicked {
            self.set_view(view);
        }
    }

    fn software_note(
        &mut self,
        ui: &mut egui::Ui,
        rect: egui::Rect,
        palette: &Palette,
        tr: &Localizer,
    ) -> bool {
        let mut help = false;
        let note = egui::Rect::from_min_size(
            rect.left_top() + egui::vec2(12.0, 12.0),
            egui::vec2((rect.width() - 140.0).clamp(200.0, 560.0), 0.0),
        );
        let mut child = ui.new_child(egui::UiBuilder::new().max_rect(note));
        egui::Frame::new()
            .fill(palette.surface_raised)
            .stroke(egui::Stroke::new(1.0, palette.border))
            .corner_radius(6.0)
            .inner_margin(10.0)
            .show(&mut child, |ui| {
                ui.label(tr.tr("render-software-note"));
                ui.horizontal(|ui| {
                    if ui.button(tr.tr("render-software-help")).clicked() {
                        help = true;
                    }
                    if ui.button(tr.tr("render-software-hide")).clicked() {
                        self.software_note_closed = true;
                    }
                });
            });
        help
    }
}

/// The horizontal width of the convex polygon `corners` on the line
/// through `centre`.
fn width_through_centre(corners: &[egui::Pos2], centre: egui::Pos2) -> f32 {
    let mut xs = Vec::new();
    for i in 0..corners.len() {
        let a = corners[i];
        let b = corners[(i + 1) % corners.len()];
        if (a.y - centre.y) * (b.y - centre.y) <= 0.0 && (a.y - b.y).abs() > f32::EPSILON {
            let t = (centre.y - a.y) / (b.y - a.y);
            xs.push(a.x + t * (b.x - a.x));
        }
    }
    let min = xs.iter().copied().fold(f32::INFINITY, f32::min);
    let max = xs.iter().copied().fold(f32::NEG_INFINITY, f32::max);
    if max > min { max - min } else { 0.0 }
}

/// Whether `p` is inside the convex polygon `corners`, in either winding.
fn inside(corners: &[egui::Pos2], p: egui::Pos2) -> bool {
    let mut sign = 0.0f32;
    for i in 0..corners.len() {
        let a = corners[i];
        let b = corners[(i + 1) % corners.len()];
        let cross = (b - a).x * (p - a).y - (b - a).y * (p - a).x;
        if cross.abs() < f32::EPSILON {
            continue;
        }
        if sign == 0.0 {
            sign = cross.signum();
        } else if cross.signum() != sign {
            return false;
        }
    }
    true
}

/// The outline of a primitive on the grid round its base centre, in
/// millimetres.
fn footprint(primitive: &shapeit_core::Primitive) -> Vec<[f64; 2]> {
    use shapeit_core::Primitive;
    let circle = |r: f64| {
        (0..48)
            .map(|i| {
                let a = f64::from(i) * std::f64::consts::TAU / 48.0;
                [r * a.cos(), r * a.sin()]
            })
            .collect()
    };
    match *primitive {
        Primitive::Box { size } => {
            let (x, y) = (size[0] / 2.0, size[1] / 2.0);
            vec![[-x, -y], [x, -y], [x, y], [-x, y]]
        }
        Primitive::Cylinder { radius, .. } | Primitive::Cone { radius, .. } => circle(radius),
        Primitive::Sphere { radius } => circle(radius),
        Primitive::Torus { major, minor } => circle(major + minor),
    }
}

/// A choice of what a click picks: a box for whole objects, a filled face,
/// a marked edge, a marked corner, or the pointer for whatever is under it.
fn filter_button(
    ui: &mut egui::Ui,
    palette: &Palette,
    filter: Filter,
    on: bool,
    name: &str,
) -> egui::Response {
    let side = crate::layout::BAR_BUTTON;
    let (rect, response) = ui.allocate_exact_size(egui::Vec2::splat(side), egui::Sense::click());
    response.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, on, name));
    let p = ui.painter();
    if on {
        p.rect_filled(rect, 4.0, palette.accent.gamma_multiply(0.35));
    } else if response.hovered() {
        p.rect_filled(rect, 4.0, palette.surface_sunken);
    }
    let at = |x: f32, y: f32| rect.min + egui::vec2(x, y) * side;
    let line = egui::Stroke::new(1.4, palette.text);
    let marked = egui::Stroke::new(2.6, palette.accent);
    let face = palette.accent.gamma_multiply(0.7);
    if filter == Filter::Auto {
        // The pointer.
        let arrow = [
            (0.3, 0.2),
            (0.74, 0.56),
            (0.52, 0.59),
            (0.63, 0.8),
            (0.53, 0.84),
        ];
        let mut points: Vec<egui::Pos2> = arrow.iter().map(|&(x, y)| at(x, y)).collect();
        points.extend([at(0.42, 0.63), at(0.3, 0.74)]);
        p.add(egui::Shape::closed_line(points, line));
        return response;
    }
    let front = egui::Rect::from_min_max(at(0.22, 0.38), at(0.62, 0.78));
    if filter == Filter::Bodies {
        p.rect_filled(front, 0.0, face);
    }
    if filter == Filter::Faces {
        p.add(egui::Shape::convex_polygon(
            vec![
                at(0.22, 0.38),
                at(0.38, 0.22),
                at(0.78, 0.22),
                at(0.62, 0.38),
            ],
            face,
            egui::Stroke::NONE,
        ));
    }
    p.rect_stroke(front, 0.0, line, egui::StrokeKind::Middle);
    for (a, b) in [
        ((0.22, 0.38), (0.38, 0.22)),
        ((0.62, 0.38), (0.78, 0.22)),
        ((0.62, 0.78), (0.78, 0.62)),
        ((0.38, 0.22), (0.78, 0.22)),
        ((0.78, 0.22), (0.78, 0.62)),
    ] {
        p.line_segment([at(a.0, a.1), at(b.0, b.1)], line);
    }
    match filter {
        Filter::Edges => {
            p.line_segment([at(0.62, 0.38), at(0.62, 0.78)], marked);
        }
        Filter::Vertices => {
            p.circle_filled(at(0.62, 0.38), 0.11 * side, palette.accent);
        }
        _ => {}
    }
    response
}

/// A curve an open card can take by a click: a sketch as a path, or a
/// line of its own sketch as the axis to turn about.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CurvePick {
    Path(StepId),
    Axis(String),
}

/// How far a point of the screen is from a segment of it.
fn from_segment(p: egui::Pos2, a: egui::Pos2, b: egui::Pos2) -> f32 {
    let along = b - a;
    let t = ((p - a).dot(along) / along.length_sq().max(1e-6)).clamp(0.0, 1.0);
    p.distance(a + along * t)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn inside_works_in_both_windings() {
        let square = [
            egui::pos2(0.0, 0.0),
            egui::pos2(10.0, 0.0),
            egui::pos2(10.0, 10.0),
            egui::pos2(0.0, 10.0),
        ];
        assert!(inside(&square, egui::pos2(5.0, 5.0)));
        assert!(!inside(&square, egui::pos2(15.0, 5.0)));
        let reversed: Vec<_> = square.iter().rev().copied().collect();
        assert!(inside(&reversed, egui::pos2(5.0, 5.0)));
        assert!((width_through_centre(&square, egui::pos2(5.0, 5.0)) - 10.0).abs() < 1e-4);
        let diamond = [
            egui::pos2(0.0, 5.0),
            egui::pos2(5.0, 0.0),
            egui::pos2(10.0, 5.0),
            egui::pos2(5.0, 10.0),
        ];
        assert!((width_through_centre(&diamond, egui::pos2(5.0, 7.5)) - 5.0).abs() < 1e-4);
    }
}
