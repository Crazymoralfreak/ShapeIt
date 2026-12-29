//! Handles on the selection (plan Д-39): an arrow on a flat face pushes or
//! pulls it, a grip on edges rounds them, three arrows on a body move it.
//! Three rings round the body turn it about its centre. A drag drives the
//! same operation card as the menu, so a handle, the card, the chat and
//! MCP make the same step.

use eframe::egui::{self, Color32, Pos2, Stroke};
use shapeit_commands::CommandId;
use shapeit_core::measure::{EdgeShape, FaceShape, Measure};
use shapeit_document::StepId;
use shapeit_document::commands::Part;
use shapeit_render::glam::DVec3;

use crate::document::Workspace;
use crate::feature_card::Kind;

/// The arrow's length on screen, in points.
pub const ARROW: f32 = 70.0;
/// The grip at the arrow's end: a circle of this radius is drawn and a
/// wider one takes the pointer, at least 8 mm across on a 96 dpi screen.
pub const GRIP: f32 = 12.0;
pub const REACH: f32 = 16.0;
/// A turning ring's radius on screen, in points: outside the arrows.
pub const RING: f32 = 95.0;
/// Where a ring's grip sits, in degrees round the ring.
const RING_GRIP: f64 = 45.0;

/// How large and how thick the handles are drawn, as the user set them:
/// 1 is the usual.
#[derive(Clone, Copy, Debug)]
pub struct Look {
    pub size: f32,
    pub weight: f32,
}

impl Default for Look {
    fn default() -> Self {
        Self {
            size: 1.0,
            weight: 1.0,
        }
    }
}

impl Look {
    /// From the settings, both per cent.
    pub fn from_settings(size: u32, weight: u32) -> Self {
        Self {
            size: size.clamp(60, 200) as f32 / 100.0,
            weight: weight.clamp(50, 250) as f32 / 100.0,
        }
    }
}

/// What a handle does.
#[derive(Clone, Debug, PartialEq)]
pub enum Grip {
    /// The arrows of an open pattern card: how far apart the copies stand,
    /// from the spacing it had when taken.
    Spacing {
        body: StepId,
        axis: usize,
        start: f64,
    },
    /// How many copies there are, one arrow past the last of them.
    Count {
        body: StepId,
        axis: usize,
        spacing: f64,
        start: f64,
    },
    /// The way a mirror faces, taken by its arrow.
    Mirror {
        body: StepId,
        axis: usize,
    },
    /// The arrow of an open extrusion, from the distance it had when taken.
    Depth {
        start: f64,
    },
    PushPull {
        body: StepId,
        at: [f64; 3],
    },
    Move {
        body: StepId,
        axis: usize,
    },
    Fillet {
        body: StepId,
        edges: Vec<[f64; 3]>,
    },
    /// A face, edge or corner moved by itself along an axis.
    Element {
        body: StepId,
        element: shapeit_core::reshape::Element,
        at: [f64; 3],
        axis: usize,
    },
    Chamfer {
        body: StepId,
        edges: Vec<[f64; 3]>,
    },
    Rotate {
        body: StepId,
        axis: usize,
        centre: [f64; 3],
    },
    /// A hole carried across its own axis, along a world axis.
    MoveHole {
        body: StepId,
        at: [f64; 3],
        axis: usize,
    },
    /// A round face's wall moved along its normal: its radius changes.
    Radius {
        body: StepId,
        at: [f64; 3],
    },
    /// The body made larger about its centre; `reach` is how far the grip
    /// starts from the centre, so a drag of `reach` doubles it.
    Scale {
        body: StepId,
        centre: [f64; 3],
        reach: f64,
        /// The axes the grip scales along: one, two, or all three.
        axes: [bool; 3],
    },
}

impl Grip {
    /// The operation card the drag drives.
    pub fn kind(&self) -> Kind {
        match self {
            Grip::Spacing { body, .. } | Grip::Count { body, .. } => Kind::Pattern { body: *body },
            Grip::Mirror { body, .. } => Kind::Mirror { body: *body },
            Grip::PushPull { body, at } => Kind::PushPull {
                body: *body,
                at: *at,
            },
            Grip::Depth { .. } => Kind::Extrude,
            Grip::Move { body, axis } => Kind::Move {
                body: *body,
                axis: *axis,
            },
            Grip::Fillet { body, edges } => Kind::Fillet {
                body: *body,
                edges: edges.clone(),
            },
            Grip::Chamfer { body, edges } => Kind::Chamfer {
                body: *body,
                edges: edges.clone(),
            },
            Grip::Rotate { body, centre, .. } => Kind::Rotate {
                body: *body,
                centre: *centre,
            },
            Grip::MoveHole { body, at, .. } => Kind::MoveHole {
                body: *body,
                face: *at,
            },
            Grip::Element {
                body, element, at, ..
            } => Kind::MoveElement {
                body: *body,
                element: *element,
                at: *at,
            },
            Grip::Radius { body, at } => Kind::OffsetFaces {
                body: *body,
                faces: vec![*at],
            },
            Grip::Scale { body, centre, .. } => Kind::Scale {
                body: *body,
                centre: *centre,
            },
        }
    }

    /// The scale a drag of `moved` gives, for a scale grip: out by the
    /// reach doubles the body, back by it halves, so a pull the wrong way
    /// never crushes a body to nothing.
    pub fn factor(&self, moved: f64) -> Option<f64> {
        match self {
            Grip::Scale { reach, .. } if *reach > 0.0 => {
                let by = 1.0 + moved.abs() / reach;
                Some(if moved < 0.0 { by.recip() } else { by }.max(0.05))
            }
            _ => None,
        }
    }

    /// Whether the value is an angle in degrees rather than a length.
    pub fn turns(&self) -> bool {
        matches!(self, Grip::Rotate { .. })
    }

    /// The one grip of an edge: pulled into the body it rounds, pushed
    /// out of it it chamfers. What it is after a drag of `moved`, and the
    /// size; `None` for the other grips.
    pub fn edge(&self, moved: f64) -> Option<(Grip, f64)> {
        let (Grip::Fillet { body, edges } | Grip::Chamfer { body, edges }) = self else {
            return None;
        };
        let (body, edges) = (*body, edges.clone());
        Some(if moved < 0.0 {
            (Grip::Chamfer { body, edges }, -moved)
        } else {
            (Grip::Fillet { body, edges }, moved)
        })
    }
}

/// A handle: dragging along `direction` from `origin` changes the value;
/// a ring turns round `direction` through `origin` instead.
#[derive(Clone, Debug)]
pub struct Handle {
    pub grip: Grip,
    pub origin: DVec3,
    pub direction: DVec3,
    /// Which colour: 0–2 the axes, 3 the accent.
    pub tint: usize,
    pub ring: bool,
    /// Degrees a ring's grip has turned during a drag.
    pub turned: f64,
}

/// The handles shown for a body selected whole: only those of the tool
/// taken in hand, so that a picked body is not covered by arrows and
/// rings. The handles of faces and edges are not held back.
pub fn for_tool(handles: Vec<Handle>, tool: Option<CommandId>) -> Vec<Handle> {
    handles
        .into_iter()
        .filter(|h| match h.grip {
            Grip::Move { .. } => tool == Some(CommandId::MoveBody),
            Grip::Rotate { .. } => tool == Some(CommandId::RotateBody),
            Grip::Scale { .. } => tool == Some(CommandId::Scale),
            _ => true,
        })
        .collect()
}

/// The one body the selection is of: taken whole, or by its faces, edges
/// and corners.
pub fn body_of_selection(workspace: &Workspace) -> Option<StepId> {
    match workspace.parts.first() {
        Some((body, _)) => workspace
            .parts
            .iter()
            .all(|(b, _)| b == body)
            .then_some(*body),
        None => match workspace.selection.iter().collect::<Vec<_>>().as_slice() {
            [body] => Some(**body),
            _ => None,
        },
    }
}

/// The handles to show. With the manipulator on, anything selected of one
/// body brings arrows, rings and the scale grip together, or those of the
/// `tool` alone, beside what the part picked can do itself; with it off,
/// only the tool in hand.
pub fn shown(workspace: &Workspace, manipulator: bool, tool: Option<CommandId>) -> Vec<Handle> {
    let picked = of_selection(workspace);
    if !manipulator {
        return for_tool(picked, tool);
    }
    let Some(body) = body_of_selection(workspace) else {
        return picked;
    };
    // The part's own grips first: they win where the two cross.
    let mut list: Vec<Handle> = picked
        .into_iter()
        .filter(|h| {
            !matches!(
                h.grip,
                Grip::Move { .. } | Grip::Rotate { .. } | Grip::Scale { .. }
            )
        })
        .collect();
    let whole = body_handles(workspace, body);
    list.extend(match tool {
        Some(_) => for_tool(whole, tool),
        None => whole,
    });
    if tool == Some(CommandId::Scale) {
        by_axes(&mut list);
    }
    list
}

/// Scaling taken in hand on its own: beside the grip in the middle, one for
/// each axis and one for each pair of them.
fn by_axes(list: &mut Vec<Handle>) {
    let Some(all) = list
        .iter()
        .find(|h| matches!(h.grip, Grip::Scale { .. }))
        .cloned()
    else {
        return;
    };
    let Grip::Scale {
        body,
        centre,
        reach,
        ..
    } = all.grip
    else {
        return;
    };
    for (axes, tint) in [
        ([true, false, false], 0),
        ([false, true, false], 1),
        ([false, false, true], 2),
        // A pair takes the colour of the axis it leaves alone.
        ([false, true, true], 0),
        ([true, false, true], 1),
        ([true, true, false], 2),
    ] {
        let way: DVec3 = (0..3).filter(|&i| axes[i]).map(|i| DVec3::AXES[i]).sum();
        list.push(Handle {
            grip: Grip::Scale {
                body,
                centre,
                reach,
                axes,
            },
            direction: way.normalize(),
            tint,
            ..all.clone()
        });
    }
}

/// How far out, in arrow lengths, the grip of a pair of axes stands.
const PAIR: f32 = 0.9;
/// And that of one axis, past the grips of the pairs.
const SINGLE: f32 = 1.6;

/// Whether the grip measures a drag up and to the right on the screen
/// rather than along its own line: the scale grips of more than one axis.
pub fn measured_upright(grip: &Grip) -> bool {
    matches!(grip, Grip::Scale { axes, .. } if axes.iter().filter(|&&on| on).count() > 1)
}

/// The arrows that move the one face, edge or corner picked, when parts are
/// edited by themselves; empty for anything else picked.
pub fn element_handles(workspace: &Workspace) -> Vec<Handle> {
    use shapeit_core::reshape::Element;
    let [(body, part)] = workspace.parts.as_slice() else {
        return Vec::new();
    };
    let body = *body;
    let look = workspace.document().looks.get(&body);
    if look.is_some_and(|l| l.frozen || l.pinned) {
        return Vec::new();
    }
    let Some(mesh) = workspace.built.meshes.get(&body) else {
        return Vec::new();
    };
    let (element, at) = match *part {
        Part::Face(k) => (Element::Face, crate::picking::face_point(mesh, k)),
        Part::Edge(k) => {
            // Half way along it.
            let line = mesh.edge_line(k);
            let middle = line.get(line.len() / 2).zip(line.get((line.len() - 1) / 2));
            (
                Element::Edge,
                middle.map(|(a, b)| [0, 1, 2].map(|i| f64::from(a[i] + b[i]) / 2.0)),
            )
        }
        Part::Vertex(k) => (
            Element::Vertex,
            mesh.corners().get(k).map(|p| p.map(f64::from)),
        ),
        Part::Body => return Vec::new(),
    };
    let Some(at) = at else {
        return Vec::new();
    };
    (0..3)
        .map(|axis| Handle {
            grip: Grip::Element {
                body,
                element,
                at,
                axis,
            },
            origin: DVec3::from(at),
            direction: DVec3::AXES[axis],
            tint: axis,
            ring: false,
            turned: 0.0,
        })
        .collect()
}

/// The handles of what is selected.
pub fn of_selection(workspace: &Workspace) -> Vec<Handle> {
    let parts = &workspace.parts;
    if parts.is_empty() {
        return match workspace.selection.iter().collect::<Vec<_>>().as_slice() {
            [body] => body_handles(workspace, **body),
            _ => Vec::new(),
        };
    }
    let body = parts[0].0;
    if parts.iter().any(|(b, _)| *b != body) {
        return Vec::new();
    }
    match parts.as_slice() {
        [(_, part @ Part::Face(k))] => match face_handle(workspace, body, *part) {
            Some(flat) => vec![flat],
            None => round_handles(workspace, body, *k, None),
        },
        [(_, part @ Part::Edge(_))] => {
            let mut list = fillet_handles(workspace, body);
            // The rim of a hole also takes the hole itself in hand.
            if let Some((wall, rim)) = wall_of_rim(workspace, body, *part) {
                list.extend(round_handles(workspace, body, wall, Some(rim)));
            }
            list
        }
        _ if parts.iter().all(|(_, p)| matches!(p, Part::Edge(_))) => {
            fillet_handles(workspace, body)
        }
        _ => Vec::new(),
    }
}

/// The radius arrow of a round face and, if it is the wall of a hole, two
/// arrows at the hole's middle that carry it. `near` says which end of the
/// hole they sit at.
fn round_handles(
    workspace: &Workspace,
    body: StepId,
    face: usize,
    near: Option<DVec3>,
) -> Vec<Handle> {
    let Some(radius) = radius_handle(workspace, body, Part::Face(face)) else {
        return Vec::new();
    };
    let Grip::Radius { at, .. } = radius.grip else {
        return vec![radius];
    };
    let Some(Measure::Face {
        shape: FaceShape::Cylinder {
            base, axis, height, ..
        },
        ..
    }) = workspace.measure(body, Part::Face(face)).map(|m| m.measure)
    else {
        return vec![radius];
    };
    let (base, axis) = (DVec3::from(base), DVec3::from(axis).normalize_or_zero());
    let off = DVec3::from(at) - base;
    let inward = radius.direction.dot(off - axis * off.dot(axis)) < 0.0;
    if !inward {
        return vec![radius];
    }
    let top = base + axis * height;
    let centre = match near {
        Some(p) if p.distance(base) < p.distance(top) => base,
        Some(_) => top,
        None if top.z >= base.z => top,
        None => base,
    };
    // The two world axes most across the hole.
    let along = (0..3)
        .max_by(|&a, &b| axis[a].abs().total_cmp(&axis[b].abs()))
        .unwrap_or(2);
    let mut list = vec![radius];
    list.extend((0..3).filter(|&a| a != along).map(|a| Handle {
        grip: Grip::MoveHole { body, at, axis: a },
        origin: centre,
        direction: DVec3::AXES[a],
        tint: a,
        ring: false,
        turned: 0.0,
    }));
    list
}

/// The round face a selected circle bounds, with a point of that circle.
fn wall_of_rim(workspace: &Workspace, body: StepId, edge: Part) -> Option<(usize, DVec3)> {
    let Measure::Edge {
        shape:
            EdgeShape::Circle {
                centre,
                axis,
                radius,
                ..
            },
        at,
        ..
    } = workspace.measure(body, edge)?.measure
    else {
        return None;
    };
    let mesh = workspace.built.meshes.get(&body)?;
    let (centre, axis) = (DVec3::from(centre), DVec3::from(axis).normalize_or_zero());
    let touches = |k: usize| {
        let info = mesh.face_info(k);
        !info.flat && (0..3).all(|i| at[i] >= info.min[i] - 0.1 && at[i] <= info.max[i] + 0.1)
    };
    mesh.face_roots()
        .filter(|&k| mesh.face_members(k).into_iter().any(touches))
        .find(|&k| {
            let Some(Measure::Face {
                shape:
                    FaceShape::Cylinder {
                        base,
                        axis: a,
                        radius: r,
                        ..
                    },
                ..
            }) = workspace.measure(body, Part::Face(k)).map(|m| m.measure)
            else {
                return false;
            };
            let a = DVec3::from(a).normalize_or_zero();
            let off = centre - DVec3::from(base);
            a.dot(axis).abs() > 0.999
                && (r - radius).abs() < radius * 0.01 + 0.01
                && (off - a * off.dot(a)).length() < radius * 0.01 + 0.01
        })
        .map(|k| (k, DVec3::from(at)))
}

fn face_handle(workspace: &Workspace, body: StepId, part: Part) -> Option<Handle> {
    let measured = workspace.measure(body, part)?;
    let Measure::Face {
        shape: FaceShape::Plane { normal, .. },
        at,
        ..
    } = measured.measure
    else {
        return None;
    };
    Some(Handle {
        grip: Grip::PushPull { body, at },
        origin: DVec3::from(at),
        direction: DVec3::from(normal).normalize_or_zero(),
        tint: 3,
        ring: false,
        turned: 0.0,
    })
}

/// The diameter of a round wall, to be typed in by its label.
pub fn wall_size(
    workspace: &Workspace,
    body: StepId,
    part: Part,
) -> Option<crate::size_edit::Editable> {
    let handle = radius_handle(workspace, body, part)?;
    let Grip::Radius { at, .. } = handle.grip else {
        return None;
    };
    let Measure::Face {
        shape: FaceShape::Cylinder {
            base, axis, radius, ..
        },
        ..
    } = workspace.measure(body, part)?.measure
    else {
        return None;
    };
    let (off, axis) = (DVec3::from(at) - DVec3::from(base), DVec3::from(axis));
    let hole = handle.direction.dot(off - axis * off.dot(axis)) < 0.0;
    Some(crate::size_edit::Editable {
        target: crate::size_edit::Target::Wall {
            body,
            at,
            radius,
            hole,
        },
        value: 2.0 * radius,
    })
}

/// An arrow on a round face, across its wall along its outward normal:
/// out of a boss, into a hole.
fn radius_handle(workspace: &Workspace, body: StepId, part: Part) -> Option<Handle> {
    let Part::Face(k) = part else { return None };
    let measured = workspace.measure(body, part)?;
    let Measure::Face {
        shape: FaceShape::Cylinder { base, axis, .. },
        ..
    } = measured.measure
    else {
        return None;
    };
    let mesh = workspace.built.meshes.get(&body)?;
    let at = DVec3::from(crate::picking::face_point(mesh, k)?);
    let (base, axis) = (DVec3::from(base), DVec3::from(axis).normalize_or_zero());
    let off = at - base;
    let radial = (off - axis * off.dot(axis)).normalize_or_zero();
    // Outward: the way the face's triangles look.
    let looks: f64 = mesh
        .face_members(k)
        .into_iter()
        .filter_map(|m| mesh.faces.get(m))
        .flat_map(|&(start, end)| start..end)
        .filter_map(|t| {
            let c = mesh.indices.get(3 * t as usize..3 * t as usize + 3)?;
            let p = [0, 1, 2].map(|i| DVec3::from(mesh.positions[c[i] as usize].map(f64::from)));
            Some(
                (p[1] - p[0])
                    .cross(p[2] - p[0])
                    .dot((p[0] - base) - axis * (p[0] - base).dot(axis)),
            )
        })
        .sum();
    let direction = if looks >= 0.0 { radial } else { -radial };
    (direction != DVec3::ZERO).then_some(Handle {
        grip: Grip::Radius {
            body,
            at: at.to_array(),
        },
        origin: at,
        direction,
        tint: 3,
        ring: false,
        turned: 0.0,
    })
}

/// For a move along an axis: each offset that brings a side of the body's
/// box level with a side of another body's box along that axis.
pub fn snap_offsets(workspace: &Workspace, grip: &Grip) -> Vec<f64> {
    let Grip::Move { body, axis } = grip else {
        return Vec::new();
    };
    let Some(own) = workspace.built.mass.get(body) else {
        return Vec::new();
    };
    let i = (*axis).min(2);
    let mut list = Vec::new();
    for (other, m) in &workspace.built.mass {
        if other == body {
            continue;
        }
        for to in [m.min[i], m.max[i]] {
            for from in [own.min[i], own.max[i]] {
                list.push(to - from);
            }
        }
    }
    list
}

/// The middle of the body's box.
fn centre(workspace: &Workspace, body: StepId) -> Option<DVec3> {
    let mesh = workspace.built.meshes.get(&body)?;
    let mut lo = DVec3::splat(f64::INFINITY);
    let mut hi = DVec3::splat(f64::NEG_INFINITY);
    for p in &mesh.positions {
        let p = DVec3::from(p.map(f64::from));
        lo = lo.min(p);
        hi = hi.max(p);
    }
    lo.is_finite().then_some((lo + hi) / 2.0)
}

fn body_handles(workspace: &Workspace, body: StepId) -> Vec<Handle> {
    let look = workspace.document().looks.get(&body);
    if look.is_some_and(|l| l.frozen || l.pinned) {
        return Vec::new();
    }
    let Some(origin) = centre(workspace, body) else {
        return Vec::new();
    };
    let arrows = (0..3).map(|axis| Handle {
        grip: Grip::Move { body, axis },
        origin,
        direction: DVec3::AXES[axis],
        tint: axis,
        ring: false,
        turned: 0.0,
    });
    let rings = (0..3).map(|axis| Handle {
        grip: Grip::Rotate {
            body,
            axis,
            centre: origin.to_array(),
        },
        origin,
        direction: DVec3::AXES[axis],
        tint: axis,
        ring: true,
        turned: 0.0,
    });
    // A grip at the top corner of the box, out along its diagonal.
    let corner = workspace.built.meshes.get(&body).and_then(|mesh| {
        let hi = mesh
            .positions
            .iter()
            .map(|p| DVec3::from(p.map(f64::from)))
            .fold(DVec3::splat(f64::NEG_INFINITY), DVec3::max);
        hi.is_finite().then_some(hi)
    });
    let scale = corner.and_then(|hi| {
        let out = hi - origin;
        (out.length() > 1e-6).then_some(Handle {
            grip: Grip::Scale {
                body,
                centre: origin.to_array(),
                reach: out.length(),
                axes: [true; 3],
            },
            // By the middle like the arrows, a fixed way out on the
            // screen: a far corner of a long part is not to be hunted for.
            origin,
            direction: out.normalize(),
            tint: 3,
            ring: false,
            turned: 0.0,
        })
    });
    arrows.chain(rings).chain(scale).collect()
}

/// One grip for all the selected edges, in the middle of the first,
/// pointing into the body across the edge (see [`Grip::edge`]).
fn fillet_handles(workspace: &Workspace, body: StepId) -> Vec<Handle> {
    fillet_handle(workspace, body).into_iter().collect()
}

fn fillet_handle(workspace: &Workspace, body: StepId) -> Option<Handle> {
    let mesh = workspace.built.meshes.get(&body)?;
    let edges: Vec<[f64; 3]> = workspace
        .parts
        .iter()
        .filter_map(|(_, p)| match p {
            Part::Edge(k) => crate::picking::edge_middle(mesh, *k),
            _ => None,
        })
        .collect();
    let first = *workspace.parts.first().map(|(_, p)| p)?;
    let measured = workspace.measure(body, first)?;
    let Measure::Edge { at, shape, .. } = measured.measure else {
        return None;
    };
    let at = DVec3::from(at);
    let inward = centre(workspace, body)? - at;
    let direction = match shape {
        EdgeShape::Line { start, end } => {
            let t = (DVec3::from(end) - DVec3::from(start)).normalize_or_zero();
            inward - t * inward.dot(t)
        }
        EdgeShape::Circle { centre, axis, .. } => {
            // Toward the circle's centre, in its plane.
            let a = DVec3::from(axis).normalize_or_zero();
            let to = DVec3::from(centre) - at;
            to - a * to.dot(a)
        }
        EdgeShape::Curve => inward,
    }
    .normalize_or_zero();
    (direction != DVec3::ZERO && !edges.is_empty()).then_some(Handle {
        grip: Grip::Fillet { body, edges },
        origin: at,
        direction,
        tint: 3,
        ring: false,
        turned: 0.0,
    })
}

/// Two directions across a ring's axis: `u` at 0°, `v` at 90°.
fn ring_basis(axis: DVec3) -> (DVec3, DVec3) {
    let a = axis.normalize_or_zero();
    // X turns from Y, Y from Z, Z from X: rings read the same way round.
    let u = if a.x.abs() > 0.9 {
        DVec3::Y
    } else if a.y.abs() > 0.9 {
        DVec3::Z
    } else {
        DVec3::X
    };
    let u = (u - a * u.dot(a)).normalize_or_zero();
    (u, a.cross(u))
}

/// A ring on screen: points round it and its grip. `None` when its
/// plane is seen edge on.
pub fn ring_on_screen(
    handle: &Handle,
    look: Look,
    screen: &impl Fn(DVec3) -> Option<Pos2>,
) -> Option<(Vec<Pos2>, Pos2)> {
    let (u, v) = ring_basis(handle.direction);
    let base = screen(handle.origin)?;
    let scale = [u, v]
        .iter()
        .filter_map(|d| screen(handle.origin + *d).map(|p| (p - base).length()))
        .fold(0.0_f32, f32::max);
    if scale < 1e-4 {
        return None;
    }
    let ring = RING * look.size;
    let radius = f64::from(ring / scale);
    let at = |degrees: f64| {
        let r = degrees.to_radians();
        screen(handle.origin + (u * r.cos() + v * r.sin()) * radius)
    };
    let points: Vec<Pos2> = (0..=48).filter_map(|i| at(f64::from(i) * 7.5)).collect();
    // Seen nearly edge on, the ring is a line: no way to turn it.
    let area = points
        .windows(2)
        .map(|w| (w[0].x * w[1].y - w[1].x * w[0].y) / 2.0)
        .sum::<f32>()
        .abs();
    if points.len() < 49 || area < ring * ring * 0.35 {
        return None;
    }
    Some((points, at(RING_GRIP + handle.turned)?))
}

/// The angle in degrees round a ring's axis of where the ray from
/// `origin` along `direction` meets the ring's plane.
pub fn turn(handle: &Handle, origin: DVec3, direction: DVec3) -> Option<f64> {
    let n = handle.direction.normalize_or_zero();
    let denominator = n.dot(direction);
    if denominator.abs() < 1e-9 {
        return None;
    }
    let p = origin + direction * ((handle.origin - origin).dot(n) / denominator);
    let (u, v) = ring_basis(n);
    let w = p - handle.origin;
    Some(w.dot(v).atan2(w.dot(u)).to_degrees())
}

/// The difference of two angles in degrees, in (-180, 180].
pub fn wrap(degrees: f64) -> f64 {
    let d = degrees.rem_euclid(360.0);
    if d > 180.0 { d - 360.0 } else { d }
}

/// Where a handle is on screen: its base and the grip at its end. `None`
/// when it points at the viewer and could not be dragged along.
pub fn on_screen(
    handle: &Handle,
    look: Look,
    screen: &impl Fn(DVec3) -> Option<Pos2>,
) -> Option<(Pos2, Pos2)> {
    let base = screen(handle.origin)?;
    // A small step along the axis, so the arrow's length is in points
    // whatever the zoom.
    let ahead = screen(handle.origin + handle.direction)?;
    let d = ahead - base;
    let length = d.length();
    if length < 1e-3 {
        return None;
    }
    let along = d / length;
    // An axis nearly toward the viewer: the arrow would be a dot.
    let towards = screen(handle.origin + handle.direction * 1e-3)
        .map(|p| (p - base).length() / 1e-3)
        .unwrap_or(length);
    if towards < 0.05 {
        return None;
    }
    let out = match handle.grip {
        // Even scaling sits in the middle, where no arrow or ring crosses it.
        Grip::Scale { axes, .. } => match axes.iter().filter(|&&on| on).count() {
            3 => return Some((base, base)),
            2 => PAIR,
            _ => SINGLE,
        },
        _ => 1.0,
    };
    Some((base, base + along * ARROW * out * look.size))
}

/// The room the chips of the handles take on screen.
pub fn chips(
    handles: &[Handle],
    look: Look,
    screen: &impl Fn(DVec3) -> Option<Pos2>,
) -> Vec<egui::Rect> {
    let chip = |at: Pos2| {
        egui::Rect::from_center_size(at, egui::Vec2::splat(2.0 * GRIP * look.size + 4.0))
    };
    handles
        .iter()
        .flat_map(|h| {
            if h.ring {
                return ring_on_screen(h, look, screen)
                    .map(|(_, grip)| vec![chip(grip)])
                    .unwrap_or_default();
            }
            let Some((base, tip)) = on_screen(h, look, screen) else {
                return Vec::new();
            };
            let mut out = vec![chip(tip)];
            if matches!(h.grip, Grip::Fillet { .. }) {
                out.push(chip(chamfer_chip(base, tip)));
            }
            out
        })
        .collect()
}

/// The handle whose grip is under `pointer`.
pub fn hit(
    handles: &[Handle],
    pointer: Pos2,
    look: Look,
    screen: &impl Fn(DVec3) -> Option<Pos2>,
) -> Option<usize> {
    // Smaller handles stay as easy to take.
    let reach = REACH * look.size.max(1.0);
    handles
        .iter()
        .enumerate()
        .filter_map(|(i, h)| {
            if h.ring {
                let (points, grip) = ring_on_screen(h, look, screen)?;
                let d = points
                    .windows(2)
                    .map(|w| segment_distance(pointer, w[0], w[1]))
                    .fold((grip - pointer).length(), f32::min);
                // A little behind the arrows, which cross the rings.
                return (d <= reach * 0.6).then_some((i, d + 2.0));
            }
            let (base, tip) = on_screen(h, look, screen)?;
            // The grip, or the arrow's shaft.
            let mut d = segment_distance(pointer, base + (tip - base) * 0.3, tip);
            if matches!(h.grip, Grip::Fillet { .. }) {
                d = d.min((pointer - chamfer_chip(base, tip)).length());
            }
            (d <= reach).then_some((i, d))
        })
        .min_by(|a, b| a.1.total_cmp(&b.1))
        .map(|(i, _)| i)
}

fn segment_distance(p: Pos2, a: Pos2, b: Pos2) -> f32 {
    let ab = b - a;
    let t = ((p - a).dot(ab) / ab.length_sq().max(1e-6)).clamp(0.0, 1.0);
    (a + ab * t - p).length()
}

/// The point along the handle's line nearest the ray from `origin` along
/// `direction`, as the distance from the handle's origin.
pub fn along(handle: &Handle, origin: DVec3, direction: DVec3) -> Option<f64> {
    let u = handle.direction;
    let w = handle.origin - origin;
    let (b, d, e) = (u.dot(direction), u.dot(w), direction.dot(w));
    let denominator = 1.0 - b * b;
    (denominator > 1e-9).then_some((b * e - d) / denominator)
}

/// A drag of `moved` millimetres, snapped: to `step` by default, to a
/// tenth of it with Shift, not at all with Ctrl.
pub fn snapped(moved: f64, step: f64, fine: bool, free: bool) -> f64 {
    if free || step <= 0.0 {
        return moved;
    }
    let step = if fine { step / 10.0 } else { step };
    (moved / step).round() * step
}

/// The grid step of a drag in millimetres for the document's units.
pub fn step(units: shapeit_document::Units) -> f64 {
    use shapeit_document::Units;
    match units {
        Units::Mm | Units::Cm => 1.0,
        Units::M => 10.0,
        Units::In => 25.4 / 16.0,
    }
}

/// Where the bevel's chip of an edge's grip sits: the other way from the
/// rounding one.
fn chamfer_chip(base: Pos2, tip: Pos2) -> Pos2 {
    base - (tip - base) * 0.6
}

/// The picture of what a grip does, inside a chip of `radius` at `c`.
/// `d` is the way of the drag on screen.
fn action(painter: &egui::Painter, grip: &Grip, c: Pos2, radius: f32, d: egui::Vec2, ink: Color32) {
    let k = radius / 12.0;
    let n = egui::vec2(-d.y, d.x);
    // Along the drag: `x` across it, `y` onward.
    let along = |x: f32, y: f32| c + n * (x * k) + d * (y * k);
    // Upright on screen.
    let flat = |x: f32, y: f32| c + egui::vec2(x, y) * k;
    let stroke = Stroke::new((1.7 * k).max(1.3), ink);
    let line = |points: Vec<Pos2>| {
        painter.add(egui::Shape::line(points, stroke));
    };
    let head = |tip: Pos2, back: egui::Vec2| {
        let side = egui::vec2(-back.y, back.x);
        line(vec![
            tip + (back + side) * (3.2 * k),
            tip,
            tip + (back - side) * (3.2 * k),
        ]);
    };
    let both_ways = || {
        line(vec![along(0.0, -6.5), along(0.0, 6.5)]);
        head(along(0.0, 6.5), -d);
        head(along(0.0, -6.5), d);
    };
    match grip {
        // A face pulled out of its place.
        Grip::Depth { .. } | Grip::PushPull { .. } => {
            line(vec![along(-6.0, -5.0), along(6.0, -5.0)]);
            line(vec![along(0.0, -5.0), along(0.0, 6.0)]);
            head(along(0.0, 6.0), -d);
        }
        // A body, or a hole in it, carried along.
        Grip::Move { .. } | Grip::MoveHole { .. } | Grip::Element { .. } => both_ways(),
        // A circle and the radius that grows it.
        Grip::Radius { .. } => {
            painter.circle_stroke(c, 6.5 * k, stroke);
            painter.circle_filled(c, 1.6 * k, ink);
            line(vec![c, along(0.0, 6.5)]);
            head(along(0.0, 6.5), -d);
        }
        // A corner rounded off.
        Grip::Fillet { .. } => {
            let mut corner = vec![flat(-6.0, 6.0), flat(-6.0, 1.0)];
            corner.extend((0..=8).map(|i| {
                let a = std::f32::consts::FRAC_PI_2 * (i as f32 / 8.0);
                flat(1.0 - 7.0 * a.cos(), 1.0 - 7.0 * a.sin())
            }));
            corner.push(flat(6.0, -6.0));
            line(corner);
        }
        // A corner cut off flat.
        Grip::Chamfer { .. } => line(vec![
            flat(-6.0, 6.0),
            flat(-6.0, -0.5),
            flat(-0.5, -6.0),
            flat(6.0, -6.0),
        ]),
        Grip::Rotate { .. } => {
            let turn: Vec<Pos2> = (0..=14)
                .map(|i| {
                    let a = 0.35 + 4.9 * (i as f32 / 14.0);
                    flat(5.5 * a.cos(), 5.5 * a.sin())
                })
                .collect();
            if let [.., before, last] = turn.as_slice() {
                head(*last, (*before - *last).normalized());
            }
            line(turn);
        }
        // A small square grown from its corner.
        Grip::Scale { .. } => {
            line(vec![
                flat(-6.0, -0.5),
                flat(0.5, -0.5),
                flat(0.5, 6.0),
                flat(-6.0, 6.0),
                flat(-6.0, -0.5),
            ]);
            line(vec![flat(-1.0, 1.0), flat(6.0, -6.0)]);
            head(flat(6.0, -6.0), egui::vec2(-0.707, 0.707));
        }
        // Two copies and the gap between them.
        Grip::Spacing { .. } => {
            for y in [-6.0, 6.0] {
                line(vec![along(-4.0, y), along(4.0, y)]);
            }
            line(vec![along(0.0, -4.5), along(0.0, 4.5)]);
            head(along(0.0, 4.5), -d);
            head(along(0.0, -4.5), d);
        }
        // More of them.
        Grip::Count { .. } => {
            line(vec![flat(-6.0, 0.0), flat(6.0, 0.0)]);
            line(vec![flat(0.0, -6.0), flat(0.0, 6.0)]);
        }
        // A shape and its image on the other side of the line.
        Grip::Mirror { .. } => {
            line(vec![flat(0.0, -7.0), flat(0.0, 7.0)]);
            line(vec![
                flat(-2.5, -4.0),
                flat(-7.0, 4.0),
                flat(-2.5, 4.0),
                flat(-2.5, -4.0),
            ]);
            line(vec![
                flat(2.5, -4.0),
                flat(7.0, 4.0),
                flat(2.5, 4.0),
                flat(2.5, -4.0),
            ]);
        }
    }
}

/// Draws the handles; the one under the pointer or dragged is brighter.
pub fn draw(
    painter: &egui::Painter,
    handles: &[Handle],
    hot: Option<usize>,
    look: Look,
    colours: [Color32; 4],
    // The picture on the chip, and the halo under the arrow.
    inks: (Color32, Color32),
    screen: &impl Fn(DVec3) -> Option<Pos2>,
) {
    for (i, h) in handles.iter().enumerate() {
        paint(
            painter,
            h,
            look,
            hot == Some(i),
            true,
            colours,
            inks,
            screen,
        );
    }
}

/// The handle being dragged: only what it does now.
pub fn draw_dragged(
    painter: &egui::Painter,
    handle: &Handle,
    look: Look,
    colours: [Color32; 4],
    inks: (Color32, Color32),
    screen: &impl Fn(DVec3) -> Option<Pos2>,
) {
    paint(painter, handle, look, true, false, colours, inks, screen);
}

#[allow(clippy::too_many_arguments)]
fn paint(
    painter: &egui::Painter,
    h: &Handle,
    look: Look,
    hot: bool,
    idle: bool,
    colours: [Color32; 4],
    (ink, halo): (Color32, Color32),
    screen: &impl Fn(DVec3) -> Option<Pos2>,
) {
    let colour = colours[h.tint.min(3)];
    let (width, radius) = if hot { (3.0, GRIP + 1.5) } else { (2.0, GRIP) };
    let (width, radius) = (width * look.weight, radius * look.size);
    let chip = |at: Pos2, radius: f32, grip: &Grip, d: egui::Vec2| {
        painter.circle(at, radius, colour, Stroke::new(1.5, halo));
        action(painter, grip, at, radius, d, ink);
    };
    if h.ring {
        let Some((points, grip)) = ring_on_screen(h, look, screen) else {
            return;
        };
        painter.add(egui::Shape::line(
            points.clone(),
            Stroke::new(width + 1.5, halo),
        ));
        painter.add(egui::Shape::line(points, Stroke::new(width, colour)));
        chip(grip, radius - 1.0, &h.grip, egui::vec2(0.0, -1.0));
        return;
    }
    let Some((base, tip)) = on_screen(h, look, screen) else {
        return;
    };
    let d = (tip - base).normalized();
    let shadow = Stroke::new(width + 2.0, halo);
    painter.line_segment([base, tip], shadow);
    painter.line_segment([base, tip], Stroke::new(width, colour));
    // An edge's grip shows the other thing it does on the other side.
    if idle && let Grip::Fillet { body, edges } = &h.grip {
        let other = Grip::Chamfer {
            body: *body,
            edges: edges.clone(),
        };
        let at = chamfer_chip(base, tip);
        painter.line_segment([base, at], shadow);
        painter.line_segment([base, at], Stroke::new(width, colour));
        chip(at, radius - 2.0, &other, -d);
    }
    chip(tip, radius, &h.grip, d);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn drags_snap_to_the_grid() {
        assert!((snapped(12.34, 1.0, false, false) - 12.0).abs() < 1e-9);
        assert!((snapped(12.34, 1.0, true, false) - 12.3).abs() < 1e-9);
        assert!((snapped(12.34, 1.0, false, true) - 12.34).abs() < 1e-9);
    }

    #[test]
    fn a_ray_meets_the_handle_line() {
        let h = Handle {
            grip: Grip::Move {
                body: StepId(1),
                axis: 2,
            },
            origin: DVec3::ZERO,
            direction: DVec3::Z,
            tint: 2,
            ring: false,
            turned: 0.0,
        };
        // A ray along X through z = 7 crosses the Z axis at 7.
        let t = along(&h, DVec3::new(-50.0, 0.0, 7.0), DVec3::X).unwrap_or(0.0);
        assert!((t - 7.0).abs() < 1e-9);
        // A ray along the axis has no single nearest point.
        assert!(along(&h, DVec3::new(0.0, 0.0, -5.0), DVec3::Z).is_none());
    }

    #[test]
    fn a_ray_gives_the_angle_round_a_ring() {
        let h = Handle {
            grip: Grip::Rotate {
                body: StepId(1),
                axis: 2,
                centre: [0.0; 3],
            },
            origin: DVec3::ZERO,
            direction: DVec3::Z,
            tint: 2,
            ring: true,
            turned: 0.0,
        };
        // Looking down at (0, 5): a quarter turn from X.
        let a = turn(&h, DVec3::new(0.0, 5.0, 50.0), -DVec3::Z).unwrap_or(0.0);
        assert!((a - 90.0).abs() < 1e-9);
        assert!((wrap(350.0) + 10.0).abs() < 1e-9);
        assert!((wrap(-190.0) - 170.0).abs() < 1e-9);
    }

    #[test]
    fn an_edge_grip_is_taken_by_either_of_its_chips() {
        let h = Handle {
            grip: Grip::Fillet {
                body: StepId(1),
                edges: vec![[0.0; 3]],
            },
            origin: DVec3::ZERO,
            direction: DVec3::X,
            tint: 3,
            ring: false,
            turned: 0.0,
        };
        // A view from the top: a millimetre is a point.
        let screen = |p: DVec3| Some(Pos2::new(200.0 + p.x as f32, 200.0 - p.y as f32));
        let handles = [h];
        let rounding = Pos2::new(200.0 + ARROW, 200.0);
        let bevel = Pos2::new(200.0 - ARROW * 0.6, 200.0);
        assert_eq!(hit(&handles, rounding, Look::default(), &screen), Some(0));
        assert_eq!(hit(&handles, bevel, Look::default(), &screen), Some(0));
        assert_eq!(chips(&handles, Look::default(), &screen).len(), 2);
    }
}
