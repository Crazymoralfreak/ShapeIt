//! Meshes for the viewport and mass properties of bodies.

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
        let Some(line) = self.edges.get(index) else {
            return false;
        };
        let (Some(first), Some(last)) = (line.first(), line.last()) else {
            return false;
        };
        let length: f64 = line.windows(2).map(|p| distance(p[0], p[1])).sum();
        distance(*first, *last) <= SAME_POINT.max(length * 1e-9)
    }

    /// The body's vertices: the ends of its open edges, each once, in the
    /// order the edges list them. Vertex `k` is `b<n>.v<k>` everywhere.
    pub fn corners(&self) -> Vec<[f32; 3]> {
        let mut out: Vec<[f32; 3]> = Vec::new();
        for (index, line) in self.edges.iter().enumerate() {
            if self.edge_closed(index) {
                continue;
            }
            for p in [line.first(), line.last()].into_iter().flatten() {
                if !out.iter().any(|q| distance(*p, *q) < SAME_POINT) {
                    out.push(*p);
                }
            }
        }
        out
    }
}

/// Points closer than this, in millimetres, are one point.
pub const SAME_POINT: f64 = 1e-6;

fn distance(a: [f32; 3], b: [f32; 3]) -> f64 {
    let d = [0, 1, 2].map(|k| f64::from(a[k]) - f64::from(b[k]));
    (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt()
}

impl Body {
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
