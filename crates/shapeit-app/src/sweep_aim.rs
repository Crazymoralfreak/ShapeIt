//! Which body an extrusion goes into (the user's way to cut a hole: draw on
//! any plane and pull through), and the arrow and outline that show it
//! while the card is open.

use eframe::egui;
use shapeit_core::Mesh;
use shapeit_document::StepId;
use shapeit_render::camera::Camera;
use shapeit_render::glam::DVec3;
use shapeit_sketch::Sketch;
use shapeit_sketch::regions;

/// Depths tried, as parts of the distance: never on either end, where a
/// sample would sit on a face.
const DEPTHS: [f64; 5] = [0.07, 0.31, 0.53, 0.79, 0.93];
/// Samples across a region each way.
const GRID: usize = 9;

/// What an open extrusion is aimed at: the sketch, the chosen regions and
/// the bodies as they were before its preview.
pub struct Aim {
    sketch: Sketch,
    /// Points inside the chosen regions.
    inside: Vec<[f64; 2]>,
    /// The regions' outlines and holes, for drawing.
    loops: Vec<Vec<[f64; 2]>>,
    /// Where the arrow starts, in the sketch.
    pub middle: [f64; 2],
    bodies: Vec<(StepId, Mesh, Inside)>,
}

/// How far an extrusion goes along the sketch's normal.
#[derive(Clone, Copy, Debug)]
pub enum Reach {
    One(f64),
    Symmetric(f64),
    /// Through everything, along the normal when `forward`.
    Through {
        forward: bool,
    },
}

impl Aim {
    /// `chosen` are points inside the regions picked; none means all.
    pub fn new(sketch: Sketch, chosen: &[[f64; 2]], bodies: Vec<(StepId, Mesh)>) -> Self {
        let mut inside = Vec::new();
        let mut loops = Vec::new();
        for region in regions::regions(&sketch) {
            if !chosen.is_empty() && !chosen.iter().any(|p| region.contains(*p)) {
                continue;
            }
            let outer = region.outer.polygon();
            let low = outer
                .iter()
                .fold([f64::INFINITY; 2], |a, p| [a[0].min(p[0]), a[1].min(p[1])]);
            let high = outer.iter().fold([f64::NEG_INFINITY; 2], |a, p| {
                [a[0].max(p[0]), a[1].max(p[1])]
            });
            for i in 0..GRID {
                for j in 0..GRID {
                    let t = |k: usize| (k as f64 + 0.5) / GRID as f64;
                    let p = [
                        low[0] + (high[0] - low[0]) * t(i),
                        low[1] + (high[1] - low[1]) * t(j),
                    ];
                    if region.contains(p) {
                        inside.push(p);
                    }
                }
            }
            loops.push(outer);
            loops.extend(region.holes.iter().map(|h| h.polygon()));
        }
        let n = inside.len().max(1) as f64;
        let middle = inside
            .iter()
            .fold([0.0, 0.0], |a, p| [a[0] + p[0] / n, a[1] + p[1] / n]);
        Self {
            sketch,
            inside,
            loops,
            middle,
            bodies: bodies
                .into_iter()
                .map(|(id, mesh)| {
                    let index = Inside::new(&mesh);
                    (id, mesh, index)
                })
                .collect(),
        }
    }

    pub fn normal(&self) -> DVec3 {
        DVec3::from(self.sketch.plane.normal())
    }

    /// A point of the sketch raised `depth` along its normal.
    pub fn at(&self, p: [f64; 2], depth: f64) -> DVec3 {
        DVec3::from(self.sketch.plane.to_world(p)) + self.normal() * depth
    }

    /// Whether the sketch lies on no face, so that nothing says which body
    /// to join to or cut.
    pub fn free(&self) -> bool {
        !matches!(
            self.sketch.plane.source,
            shapeit_sketch::PlaneSource::Face { .. }
        )
    }

    /// The body for a result the user asked for. A join grows the body the
    /// sketch touches, even when another stands further along the way; a cut
    /// takes the one gone into.
    pub fn neighbour(&self, reach: Reach, join: bool) -> Option<StepId> {
        const JUST: f64 = 0.05;
        let (start, end): (Vec<f64>, Vec<f64>) = match reach {
            Reach::One(d) => (vec![-JUST * d.signum()], vec![d + JUST * d.signum()]),
            Reach::Symmetric(d) => (Vec::new(), vec![d.abs() + JUST, -d.abs() - JUST]),
            Reach::Through { .. } => (Vec::new(), Vec::new()),
        };
        let touched = || self.most_at(&start).filter(|_| join);
        touched()
            .or_else(|| self.target(reach))
            .or_else(|| self.most_at(&start))
            .or_else(|| self.most_at(&end))
    }

    /// The body the swept volume goes most into, if it goes into any.
    pub fn target(&self, reach: Reach) -> Option<StepId> {
        let mut depths: Vec<f64> = Vec::new();
        match reach {
            Reach::One(d) => depths.extend(DEPTHS.map(|t| t * d)),
            Reach::Symmetric(d) => {
                depths.extend(DEPTHS.map(|t| t * d));
                depths.extend(DEPTHS.map(|t| -t * d));
            }
            Reach::Through { forward } => {
                let far = self.farthest() * if forward { 1.0 } else { -1.0 };
                depths.extend((0..40).map(|i| (f64::from(i) + 0.5) / 40.0 * far));
            }
        }
        self.most_at(&depths)
    }

    /// The body holding most of the samples at `depths`.
    fn most_at(&self, depths: &[f64]) -> Option<StepId> {
        self.bodies
            .iter()
            .map(|(id, mesh, index)| {
                let hits = self
                    .inside
                    .iter()
                    .map(|p| {
                        depths
                            .iter()
                            .filter(|d| index.contains(mesh, self.at(*p, **d)))
                            .count()
                    })
                    .sum::<usize>();
                (hits, *id)
            })
            .filter(|(hits, _)| *hits > 0)
            .max_by_key(|(hits, _)| *hits)
            .map(|(_, id)| id)
    }

    /// The farthest any body reaches from the sketch's plane.
    fn farthest(&self) -> f64 {
        let origin = DVec3::from(self.sketch.plane.origin);
        self.bodies
            .iter()
            .flat_map(|(_, mesh, _)| mesh.positions.iter())
            .map(|p| (wide(*p) - origin).dot(self.normal()).abs())
            .fold(0.0, f64::max)
    }

    /// The outline of what is swept, from the plane to `depth`.
    pub fn draw(
        &self,
        painter: &egui::Painter,
        rect: egui::Rect,
        camera: &Camera,
        depth: f64,
        stroke: egui::Stroke,
    ) {
        let to_screen = |p: DVec3| {
            camera
                .project(p, f64::from(rect.width()), f64::from(rect.height()))
                .map(|s| rect.center() + egui::vec2(s.x as f32, s.y as f32))
        };
        for points in &self.loops {
            for d in [0.0, depth] {
                let mut line: Vec<egui::Pos2> = points
                    .iter()
                    .filter_map(|p| to_screen(self.at(*p, d)))
                    .collect();
                if let Some(first) = line.first().copied() {
                    line.push(first);
                }
                painter.extend(egui::Shape::dashed_line(&line, stroke, 6.0, 4.0));
            }
            // A few uprights show the depth.
            for p in points.iter().step_by((points.len() / 4).max(1)) {
                if let (Some(a), Some(b)) =
                    (to_screen(self.at(*p, 0.0)), to_screen(self.at(*p, depth)))
                {
                    painter.extend(egui::Shape::dashed_line(&[a, b], stroke, 6.0, 4.0));
                }
            }
        }
    }
}

fn wide(p: [f32; 3]) -> DVec3 {
    DVec3::from(p.map(f64::from))
}

/// The way of the ray that counts crossings: it leans so as to miss edges.
const RAY: [f64; 3] = [0.611_3, 0.591_2, 0.526_1];

/// The triangles of a closed mesh, sorted into the squares of a grid seen
/// along [`RAY`], so that a point asks only those its ray can meet. A card
/// asks about hundreds of points in bodies of a hundred thousand triangles.
pub struct Inside {
    u: DVec3,
    v: DVec3,
    low: [f64; 2],
    step: [f64; 2],
    across: usize,
    cells: Vec<Vec<u32>>,
}

impl Inside {
    pub fn new(mesh: &Mesh) -> Self {
        let ray = DVec3::from(RAY).normalize();
        let u = ray.any_orthonormal_vector();
        let v = ray.cross(u);
        let seen: Vec<[f64; 2]> = mesh
            .positions
            .iter()
            .map(|p| [wide(*p).dot(u), wide(*p).dot(v)])
            .collect();
        let low = seen
            .iter()
            .fold([f64::INFINITY; 2], |a, p| [a[0].min(p[0]), a[1].min(p[1])]);
        let high = seen.iter().fold([f64::NEG_INFINITY; 2], |a, p| {
            [a[0].max(p[0]), a[1].max(p[1])]
        });
        let triangles = mesh.indices.as_chunks::<3>().0;
        let across = (triangles.len().isqrt()).clamp(1, 256);
        let step = [0, 1].map(|k| ((high[k] - low[k]) / across as f64).max(1e-9));
        let mut cells = vec![Vec::new(); across * across];
        let cell = |x: f64, k: usize| (((x - low[k]) / step[k]) as usize).min(across - 1);
        for (number, t) in triangles.iter().enumerate() {
            let corners = t.map(|i| seen[i as usize]);
            let span = |k: usize| {
                let values = corners.map(|c| c[k]);
                let least = values.into_iter().fold(f64::INFINITY, f64::min);
                let most = values.into_iter().fold(f64::NEG_INFINITY, f64::max);
                cell(least, k)..=cell(most, k)
            };
            for row in span(1) {
                for column in span(0) {
                    cells[row * across + column].push(number as u32);
                }
            }
        }
        Self {
            u,
            v,
            low,
            step,
            across,
            cells,
        }
    }

    /// Whether `p` is inside `mesh`, the mesh this was made of: a ray from
    /// it crosses the surface an odd number of times.
    pub fn contains(&self, mesh: &Mesh, p: DVec3) -> bool {
        let seen = [p.dot(self.u), p.dot(self.v)];
        let mut at = [0usize; 2];
        for k in 0..2 {
            let cell = ((seen[k] - self.low[k]) / self.step[k]).floor();
            // On the far edge of the last square is still in it.
            if cell < 0.0 || cell > self.across as f64 {
                return false;
            }
            at[k] = (cell as usize).min(self.across - 1);
        }
        let ray = DVec3::from(RAY).normalize();
        let triangles = mesh.indices.as_chunks::<3>().0;
        let mut crossings = 0;
        for &number in &self.cells[at[1] * self.across + at[0]] {
            let [a, b, c] = triangles[number as usize].map(|i| wide(mesh.positions[i as usize]));
            if meets(p, ray, a, b, c) {
                crossings += 1;
            }
        }
        crossings % 2 == 1
    }
}

/// Whether the ray from `p` goes through the triangle.
fn meets(p: DVec3, ray: DVec3, a: DVec3, b: DVec3, c: DVec3) -> bool {
    let (e1, e2) = (b - a, c - a);
    let h = ray.cross(e2);
    let det = e1.dot(h);
    if det.abs() < 1e-12 {
        return false;
    }
    let s = p - a;
    let u = s.dot(h) / det;
    let q = s.cross(e1);
    let v = ray.dot(q) / det;
    u >= 0.0 && v >= 0.0 && u + v <= 1.0 && e2.dot(q) / det > 1e-9
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use super::*;

    #[test]
    fn the_grid_answers_as_trying_every_triangle_does() {
        let body = shapeit_core::Primitive::Cylinder {
            radius: 7.0,
            height: 12.0,
        }
        .build([0.0; 3])
        .unwrap();
        let mesh = body.mesh(0.01);
        let index = Inside::new(&mesh);
        let ray = DVec3::from(RAY).normalize();
        let mut inside = 0;
        for i in 0..20 {
            for j in 0..20 {
                for k in 0..20 {
                    let t = |n: i32| f64::from(n) - 9.63;
                    let p = DVec3::new(t(i), t(j), t(k) + 4.0);
                    let slow = mesh
                        .indices
                        .as_chunks::<3>()
                        .0
                        .iter()
                        .filter(|t| {
                            let [a, b, c] = t.map(|i| wide(mesh.positions[i as usize]));
                            meets(p, ray, a, b, c)
                        })
                        .count()
                        % 2
                        == 1;
                    assert_eq!(index.contains(&mesh, p), slow, "{p}");
                    inside += usize::from(slow);
                }
            }
        }
        assert!(inside > 1000, "{inside}");
    }
}
