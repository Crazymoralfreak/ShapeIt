//! Meshes for the viewport and mass properties of bodies.

use std::collections::HashMap;

use monstertruck_meshing::prelude::*;

use crate::body::{Body, Shape};

/// Chord tolerance of the display mesh, in millimetres.
pub const DISPLAY_TOLERANCE: f64 = 0.05;
/// The tolerance never goes below this share of the body's size, so a big
/// body does not make a mesh without end (a 1 km sphere at 0.05 mm would
/// be a hundred million triangles).
const COARSEST_DISPLAY: f64 = 2e-4;
const COARSEST_MASS: f64 = 2e-5;

/// A triangle mesh of a body. Each face of the body is a run of triangles,
/// so a picked triangle names its face; edges are polylines.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Mesh {
    pub positions: Vec<[f32; 3]>,
    pub normals: Vec<[f32; 3]>,
    /// Three indices per triangle, counter-clockwise seen from outside.
    pub indices: Vec<u32>,
    /// Face `i` is triangles `faces[i].0 .. faces[i].1`.
    pub faces: Vec<(u32, u32)>,
    pub edges: Vec<Vec<[f32; 3]>>,
    /// For each face piece, the piece that names its whole face.
    pub face_group: Vec<u32>,
    /// The same for edges; seams inside a face have none.
    pub edge_group: Vec<u32>,
    pub(crate) members: crate::logical::Members,
}

/// Volume, area, centre of mass and bounds of a body, in millimetres.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MassProperties {
    pub volume: f64,
    pub area: f64,
    pub centroid: [f64; 3],
    pub min: [f64; 3],
    pub max: [f64; 3],
}

impl Mesh {
    pub fn triangle_count(&self) -> usize {
        self.indices.len() / 3
    }

    /// The face a triangle belongs to.
    pub fn face_of(&self, triangle: u32) -> Option<usize> {
        self.faces
            .iter()
            .position(|&(start, end)| (start..end).contains(&triangle))
    }

    /// Whether edge `index` comes back to where it starts (a circle's rim).
    pub fn edge_closed(&self, index: usize) -> bool {
        let line = self.edge_line(index);
        let (Some(first), Some(last)) = (line.first(), line.last()) else {
            return false;
        };
        let length: f64 = line.windows(2).map(|p| distance(p[0], p[1])).sum();
        distance(*first, *last) <= SAME_POINT.max(length * 1e-9)
    }

    /// The body's vertices: the ends of its open edges, each once, in the
    /// order the edges list them. Vertex `k` is `b<n>.v<k>` everywhere.
    pub fn corners(&self) -> Vec<[f32; 3]> {
        self.members
            .corners
            .get_or_init(|| self.find_corners())
            .clone()
    }

    fn find_corners(&self) -> Vec<[f32; 3]> {
        let mut out: Vec<[f32; 3]> = Vec::new();
        // The corners found so far by the cell they are in, so that one is
        // looked for only round where it would be.
        let mut cells: HashMap<[i64; 3], Vec<usize>> = HashMap::new();
        let cell = |p: [f32; 3]| p.map(|v| (f64::from(v) / CELL).floor() as i64);
        for index in self.edge_roots() {
            if self.edge_closed(index) {
                continue;
            }
            let line = self.edge_line(index);
            for p in [line.first(), line.last()].into_iter().flatten() {
                let [x, y, z] = cell(*p);
                let known = (0..27).any(|n| {
                    let near = [x + n / 9 - 1, y + n / 3 % 3 - 1, z + n % 3 - 1];
                    cells
                        .get(&near)
                        .is_some_and(|list| list.iter().any(|&i| distance(*p, out[i]) < SAME_POINT))
                });
                if !known {
                    cells.entry([x, y, z]).or_default().push(out.len());
                    out.push(*p);
                }
            }
        }
        out
    }
}

/// A summary of one face of a mesh, in millimetres.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FaceInfo {
    pub index: usize,
    pub flat: bool,
    pub area: f64,
    pub centre: [f64; 3],
    /// The normal of a flat face; the mean normal of a curved one.
    pub normal: [f64; 3],
    pub min: [f64; 3],
    pub max: [f64; 3],
}

/// Triangles whose normals differ less than this (1 − cos) are one plane.
const FLAT: f64 = 1e-6;

impl Mesh {
    /// Face `index` summed up from its triangles; an empty summary past the
    /// last face.
    pub fn face_info(&self, index: usize) -> FaceInfo {
        let (start, end) = <[_]>::get(&self.faces, index).copied().unwrap_or((0, 0));
        let mut area = 0.0;
        let mut centre = [0.0; 3];
        let mut normal = [0.0; 3];
        let mut first: Option<[f64; 3]> = None;
        let mut flat = true;
        let mut min = [f64::INFINITY; 3];
        let mut max = [f64::NEG_INFINITY; 3];
        for t in start as usize..end as usize {
            let corner = |k: usize| {
                let i = <[_]>::get(&self.indices, t * 3 + k).copied().unwrap_or(0) as usize;
                <[_]>::get(&self.positions, i)
                    .copied()
                    .unwrap_or_default()
                    .map(f64::from)
            };
            let (a, b, c) = (corner(0), corner(1), corner(2));
            for p in [a, b, c] {
                for i in 0..3 {
                    min[i] = min[i].min(p[i]);
                    max[i] = max[i].max(p[i]);
                }
            }
            let n = cross(sub(b, a), sub(c, a));
            let doubled = dot(n, n).sqrt();
            if doubled <= 0.0 {
                continue;
            }
            let unit = n.map(|v| v / doubled);
            match first {
                None => first = Some(unit),
                Some(f) => flat &= 1.0 - dot(f, unit) < FLAT,
            }
            area += doubled / 2.0;
            for i in 0..3 {
                centre[i] += (a[i] + b[i] + c[i]) / 3.0 * doubled / 2.0;
                normal[i] += n[i];
            }
        }
        if area > 0.0 {
            centre = centre.map(|v| v / area);
        }
        let length = dot(normal, normal).sqrt();
        if length > 0.0 {
            normal = normal.map(|v| v / length);
        }
        FaceInfo {
            index,
            flat,
            area,
            centre,
            normal,
            min,
            max,
        }
    }
}

fn sub(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

fn cross(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

fn dot(a: [f64; 3], b: [f64; 3]) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

/// The side of a cell corners are sorted into, mm: not under SAME_POINT.
const CELL: f64 = 0.01;
/// Points closer than this, in millimetres, are one point.
pub const SAME_POINT: f64 = 1e-6;

fn distance(a: [f32; 3], b: [f32; 3]) -> f64 {
    let d = [0, 1, 2].map(|k| f64::from(a[k]) - f64::from(b[k]));
    (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt()
}

impl Body {
    /// The mesh at the display tolerance, kept with the body: for asking
    /// about its faces many times over.
    pub(crate) fn shown(&self) -> &Mesh {
        self.shown.get_or_init(|| self.mesh(DISPLAY_TOLERANCE))
    }

    /// The display mesh at `tolerance` millimetres.
    pub fn mesh(&self, tolerance: f64) -> Mesh {
        let solid = match &self.shape {
            Shape::Exact(solid) => solid,
            Shape::Faceted(f) => return f.mesh(),
        };
        let meshed = solid.robust_triangulation(tolerance.max(self.size() * COARSEST_DISPLAY));
        let mut mesh = Mesh::default();
        for face in meshed.face_iter() {
            let start = mesh.triangle_count() as u32;
            if let Some(polygon) = face.surface() {
                let flip = !face.orientation();
                let positions = polygon.positions();
                let normals = polygon.normals();
                for triangle in polygon.faces().triangle_iter() {
                    let mut corners = triangle;
                    if flip {
                        corners.swap(1, 2);
                    }
                    let (a, b, c) = (
                        positions[corners[0].pos],
                        positions[corners[1].pos],
                        positions[corners[2].pos],
                    );
                    let flat = (b - a).cross(c - a);
                    for corner in corners {
                        let p = positions[corner.pos];
                        let mut n = corner.nor.and_then(|i| normals.get(i)).unwrap_or(flat);
                        if flip {
                            n = -n;
                        }
                        let length = n.magnitude();
                        if length > 0.0 {
                            n /= length;
                        }
                        mesh.indices.push(mesh.positions.len() as u32);
                        mesh.positions.push([p.x as f32, p.y as f32, p.z as f32]);
                        mesh.normals.push([n.x as f32, n.y as f32, n.z as f32]);
                    }
                }
            }
            mesh.faces.push((start, mesh.triangle_count() as u32));
        }
        let mut seen = std::collections::HashSet::new();
        for edge in meshed.edge_iter() {
            if !seen.insert(edge.id()) {
                continue;
            }
            let line = edge.curve();
            mesh.edges.push(
                line.iter()
                    .map(|p| [p.x as f32, p.y as f32, p.z as f32])
                    .collect(),
            );
        }
        mesh.group();
        mesh
    }

    /// Mass properties from a fine mesh (`tolerance` millimetres): signed
    /// tetrahedra from the origin for volume and centroid.
    pub fn mass_properties(&self, tolerance: f64) -> MassProperties {
        let solid = match &self.shape {
            Shape::Exact(solid) => solid,
            Shape::Faceted(f) => return f.mass_properties(),
        };
        let polygon = solid
            .robust_triangulation(tolerance.max(self.size() * COARSEST_MASS))
            .to_polygon();
        let positions = polygon.positions();
        let (mut volume, mut area) = (0.0, 0.0);
        let mut moment = [0.0; 3];
        let mut min = [f64::INFINITY; 3];
        let mut max = [f64::NEG_INFINITY; 3];
        for p in positions {
            for (i, v) in [p.x, p.y, p.z].into_iter().enumerate() {
                min[i] = min[i].min(v);
                max[i] = max[i].max(v);
            }
        }
        for triangle in polygon.faces().triangle_iter() {
            let [a, b, c] = triangle.map(|v| positions[v.pos]);
            area += (b - a).cross(c - a).magnitude() / 2.0;
            let tetra = a.to_vec().dot(b.to_vec().cross(c.to_vec())) / 6.0;
            volume += tetra;
            let centre = Point3::from_vec((a.to_vec() + b.to_vec() + c.to_vec()) / 4.0);
            moment[0] += tetra * centre.x;
            moment[1] += tetra * centre.y;
            moment[2] += tetra * centre.z;
        }
        let centroid = if volume.abs() > 0.0 {
            moment.map(|m| m / volume)
        } else {
            [0.0; 3]
        };
        MassProperties {
            volume,
            area,
            centroid,
            min,
            max,
        }
    }
}
