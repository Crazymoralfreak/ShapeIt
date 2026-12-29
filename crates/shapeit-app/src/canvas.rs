//! What the 3D view draws. The vertices of a body are made once and stay on
//! the graphics card while its shape does; a pick, a theme, an isolation or
//! a proposal changes only how they are painted. Making them anew at every
//! click held a million-triangle part up for a fifth of a second.

use std::collections::HashMap;
use std::ops::Range;
use std::sync::{Arc, Weak};

use shapeit_core::Mesh;
use shapeit_document::StepId;
#[cfg(test)]
use shapeit_render::viewport::MeshData;
use shapeit_render::viewport::{PLAIN_LOOK, Paint, Vertex, linear_colour};

use crate::document::Heat;

/// Which picture of a body a [`Coat`] paints: the body itself, what a
/// proposal makes of it, or what the proposal takes from it.
pub(crate) const BODY: u64 = 0;
pub(crate) const AFTER: u64 = 1;
pub(crate) const BEFORE: u64 = 2;

/// The number a picture of a body is kept under.
pub(crate) fn key(body: StepId, picture: u64) -> u64 {
    body.0 << 2 | picture
}

/// The body whose picture is kept under `key`.
pub(crate) fn body_of(key: u64) -> StepId {
    StepId(key >> 2)
}

/// One body as it is to look.
pub(crate) struct Coat<'a> {
    pub key: u64,
    /// Shared, so that the same one is known without reading it.
    pub mesh: &'a Arc<Mesh>,
    /// The material besides its colour, kept in the vertices.
    pub material: [f32; 4],
    /// The stress painted over it, and the colour of the step and run it is of.
    pub heat: Option<&'a Heat>,
    pub ghost: bool,
    /// The colour of each piece of a face.
    pub face: Box<dyn Fn(usize) -> [f32; 4] + 'a>,
    /// The colour of each edge; a clear one is not drawn.
    pub edge: Box<dyn Fn(usize) -> [f32; 4] + 'a>,
}

/// The vertices of a body, and where its faces and edges lie among them.
#[derive(Debug, Default)]
pub(crate) struct Geometry {
    pub vertices: Vec<Vertex>,
    pub indices: Vec<u32>,
    pub edges: Vec<Vertex>,
    parts: Parts,
}

#[derive(Clone, Debug, Default)]
struct Parts {
    /// The indices of each piece of a face.
    faces: Vec<Range<u32>>,
    /// The edge vertices of each piece of an edge, with the edge it is of.
    edges: Vec<(usize, Range<u32>)>,
    /// The vertices carry the colour of the stress: it is left as it is.
    own_colour: bool,
}

/// Adds a stretch in one colour, joined to the one before where it can be.
fn add(
    list: &mut Vec<(Range<u32>, Option<[f32; 4]>)>,
    range: &Range<u32>,
    colour: Option<[f32; 4]>,
) {
    if range.is_empty() {
        return;
    }
    match list.last_mut() {
        Some((last, was)) if last.end == range.start && *was == colour => last.end = range.end,
        _ => list.push((range.clone(), colour)),
    }
}

impl Parts {
    fn paint(&self, coat: &Coat<'_>) -> Paint {
        let mut paint = Paint {
            body: coat.key,
            ghost: coat.ghost,
            ..Paint::default()
        };
        for (face, range) in self.faces.iter().enumerate() {
            let colour = (!self.own_colour).then(|| (coat.face)(face));
            add(&mut paint.faces, range, colour);
        }
        for (edge, range) in &self.edges {
            let colour = (coat.edge)(*edge);
            if colour[3] > 0.0 {
                add(&mut paint.edges, range, Some(colour));
            }
        }
        paint
    }
}

/// The vertices of `coat`, in no colour yet unless it shows a stress.
pub(crate) fn geometry(coat: &Coat<'_>) -> Geometry {
    let mesh = coat.mesh;
    let mut out = Geometry::default();
    for &(start, end) in &mesh.faces {
        let from = out.indices.len() as u32;
        for &i in <[u32]>::get(&mesh.indices, start as usize * 3..end as usize * 3)
            .into_iter()
            .flatten()
        {
            let at = i as usize;
            let (Some(&position), Some(&normal)) = (
                <[[f32; 3]]>::get(&mesh.positions, at),
                <[[f32; 3]]>::get(&mesh.normals, at),
            ) else {
                continue;
            };
            out.indices.push(out.vertices.len() as u32);
            out.vertices.push(Vertex {
                position,
                normal,
                colour: [0.0; 4],
                look: coat.material,
            });
        }
        out.parts.faces.push(from..out.indices.len() as u32);
    }
    for (k, line) in mesh.edges.iter().enumerate() {
        // A seam inside one face is not a line of the body.
        let Some(edge) = mesh.edge_root(k) else {
            continue;
        };
        let from = out.edges.len() as u32;
        for pair in line.windows(2) {
            for &position in pair {
                out.edges.push(Vertex {
                    position,
                    normal: [0.0; 3],
                    colour: [0.0; 4],
                    look: PLAIN_LOOK,
                });
            }
        }
        out.parts.edges.push((edge, from..out.edges.len() as u32));
    }
    if let Some(heat) = coat.heat {
        heated(&mut out, heat);
    }
    out
}

/// A body coloured by its stress: the triangles cut fine enough to carry
/// the map, each corner in the colour of the stress just under it.
fn heated(data: &mut Geometry, heat: &Heat) {
    let fine = heat.field.cell.max(1e-3);
    let look = data.vertices.first().map_or(PLAIN_LOOK, |v| v.look);
    let coarse = std::mem::take(&mut data.vertices);
    data.indices.clear();
    data.parts.own_colour = true;
    let colour = |p: [f32; 3], n: [f32; 3]| {
        let inside = std::array::from_fn(|i| f64::from(p[i]) - f64::from(n[i]) * fine * 0.25);
        let value = heat.field.at(inside).unwrap_or(0.0);
        let t = (value / heat.peak.max(1e-9)) as f32;
        linear_colour(shapeit_ui_kit::heat_colour(t))
    };
    for corner in coarse.as_chunks::<3>().0 {
        let longest = (0..3)
            .map(|k| {
                let (a, b) = (corner[k].position, corner[(k + 1) % 3].position);
                (a[0] - b[0]).hypot(a[1] - b[1]).hypot(a[2] - b[2])
            })
            .fold(0.0, f32::max);
        let n = ((f64::from(longest) / fine).ceil() as usize).clamp(1, 48);
        let at = |i: usize, j: usize| {
            let (u, v) = (i as f32 / n as f32, j as f32 / n as f32);
            let blend = |f: fn(&Vertex) -> [f32; 3]| -> [f32; 3] {
                std::array::from_fn(|k| {
                    f(&corner[0])[k] * (1.0 - u - v) + f(&corner[1])[k] * u + f(&corner[2])[k] * v
                })
            };
            let (position, normal) = (blend(|c| c.position), blend(|c| c.normal));
            Vertex {
                position,
                normal,
                colour: colour(position, normal),
                look,
            }
        };
        for i in 0..n {
            for j in 0..n - i {
                let mut push = |a: Vertex, b: Vertex, c: Vertex| {
                    for v in [a, b, c] {
                        data.indices.push(data.vertices.len() as u32);
                        data.vertices.push(v);
                    }
                };
                push(at(i, j), at(i + 1, j), at(i, j + 1));
                if j + 1 < n - i {
                    push(at(i + 1, j), at(i + 1, j + 1), at(i, j + 1));
                }
            }
        }
    }
    data.parts.faces = std::iter::once(0..data.indices.len() as u32).collect();
}

/// `coat` as one painted mesh, the way a picture made of it looks.
#[cfg(test)]
pub(crate) fn painted(coat: &Coat<'_>) -> MeshData {
    let geometry = geometry(coat);
    let paint = geometry.parts.paint(coat);
    let mut data = MeshData {
        vertices: geometry.vertices,
        indices: geometry.indices,
        edges: Vec::new(),
        ghost: coat.ghost,
    };
    for (range, colour) in paint.faces {
        let Some(colour) = colour else { continue };
        for &i in <[u32]>::get(&data.indices, range.start as usize..range.end as usize)
            .into_iter()
            .flatten()
        {
            if let Some(v) = data.vertices.get_mut(i as usize) {
                v.colour = colour;
            }
        }
    }
    for (range, colour) in paint.edges {
        let run = <[Vertex]>::get(&geometry.edges, range.start as usize..range.end as usize);
        for &v in run.into_iter().flatten() {
            data.edges.push(Vertex {
                colour: colour.unwrap_or(v.colour),
                ..v
            });
        }
    }
    data
}

/// A number that changes when the shape of `mesh` does.
fn print_of(mesh: &Mesh) -> u64 {
    let mut print = 0u64;
    let mut mix = |v: u32| {
        print = (print.rotate_left(5) ^ u64::from(v)).wrapping_mul(0x517c_c1b7_2722_0a95);
    };
    for list in [&mesh.positions, &mesh.normals] {
        mix(list.len() as u32);
        list.iter().flatten().for_each(|v| mix(v.to_bits()));
    }
    mesh.indices.iter().for_each(|&i| mix(i));
    for &(a, b) in &mesh.faces {
        mix(a);
        mix(b);
    }
    for line in &mesh.edges {
        mix(line.len() as u32);
        line.iter().flatten().for_each(|v| mix(v.to_bits()));
    }
    mesh.face_group
        .iter()
        .chain(&mesh.edge_group)
        .for_each(|&g| mix(g));
    print
}

/// What a body's vertices were made from.
struct Made {
    /// The model they were last looked over against.
    content: u64,
    print: u64,
    /// The mesh they were made from, kept from being another at its address.
    mesh: Weak<Mesh>,
    material: [u32; 4],
    heat: Option<(u64, u64)>,
    parts: Parts,
}

/// The bodies as made and how they are painted now.
#[derive(Default)]
pub(crate) struct Canvas {
    made: HashMap<u64, Made>,
    /// Vertices made and not yet on the graphics card.
    pub pending: HashMap<u64, Geometry>,
    pub paints: Vec<Paint>,
    /// What [`Self::paints`] show: the view's own key of everything seen.
    pub shows: Option<u64>,
    /// How many times the vertices of a body were made.
    pub builds: usize,
}

impl Canvas {
    /// Brings the bodies up to `coats`: vertices are made only for a shape
    /// not made yet. `content` changes with the model, `shows` with anything
    /// that looks different; `exists` says which bodies are still there.
    pub(crate) fn update(
        &mut self,
        content: u64,
        shows: u64,
        coats: &[Coat<'_>],
        exists: impl Fn(StepId) -> bool,
    ) {
        self.paints.clear();
        for coat in coats {
            let material = coat.material.map(f32::to_bits);
            let heat = coat.heat.map(|h| (h.body.0, h.run));
            let kept = self.made.get_mut(&coat.key).is_some_and(|made| {
                if made.material != material || made.heat != heat {
                    return false;
                }
                if made.content != content {
                    if !std::ptr::eq(made.mesh.as_ptr(), Arc::as_ptr(coat.mesh)) {
                        if made.print != print_of(coat.mesh) {
                            return false;
                        }
                        made.mesh = Arc::downgrade(coat.mesh);
                    }
                    made.content = content;
                }
                true
            });
            if !kept {
                let geometry = geometry(coat);
                self.builds += 1;
                self.made.insert(
                    coat.key,
                    Made {
                        content,
                        print: print_of(coat.mesh),
                        mesh: Arc::downgrade(coat.mesh),
                        material,
                        heat,
                        parts: geometry.parts.clone(),
                    },
                );
                self.pending.insert(coat.key, geometry);
            }
            if let Some(made) = self.made.get(&coat.key) {
                self.paints.push(made.parts.paint(coat));
            }
        }
        // A hidden body keeps its vertices for when it is shown again.
        self.made.retain(|&k, _| exists(body_of(k)));
        self.pending.retain(|&k, _| exists(body_of(k)));
        self.shows = Some(shows);
    }

    /// Whether vertices are kept under `key`.
    pub(crate) fn keeps(&self, key: u64) -> bool {
        self.made.contains_key(&key)
    }
}
