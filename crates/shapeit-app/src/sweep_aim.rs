//! Which body an extrusion goes into (the user's way to cut a hole: draw on
//! any plane and pull through), and the arrow and outline that show it
//! while the card is open.

use std::sync::{Arc, OnceLock};

use eframe::egui;
use shapeit_core::Mesh;
use shapeit_document::StepId;
use shapeit_render::camera::Camera;
use shapeit_render::glam::DVec3;
use shapeit_sketch::Sketch;
use shapeit_sketch::regions;

/// Samples across a region each way.
const GRID: usize = 9;

/// What an open extrusion is aimed at: the sketch, the chosen regions and
/// the bodies as they were before its preview.
pub struct Aim {
    sketch: Sketch,
    /// Points inside the chosen regions.
    inside: Vec<[f64; 2]>,
    /// Points just within the edges of those regions: an overlap too thin
    /// for the others to meet still shows there.
    rim: Vec<[f64; 2]>,
    /// The regions' outlines and holes, for drawing.
    loops: Vec<Vec<[f64; 2]>>,
    /// Where the arrow starts, in the sketch.
    pub middle: [f64; 2],
    bodies: Vec<Target>,
    /// The sketch's origin before any offset.
    base: [f64; 3],
}

/// A body the sweep may go into.
struct Target {
    id: StepId,
    mesh: Arc<Mesh>,
    /// The corners of its bounding box.
    low: DVec3,
    high: DVec3,
    /// Built when first asked: only a free sketch asks about points.
    inside: OnceLock<Inside>,
}

impl Target {
    fn new(id: StepId, mesh: Arc<Mesh>) -> Self {
        let none = (DVec3::INFINITY, DVec3::NEG_INFINITY);
        let (low, high) = mesh.positions.iter().fold(none, |(low, high), p| {
            (low.min(wide(*p)), high.max(wide(*p)))
        });
        Self {
            id,
            mesh,
            low,
            high,
            inside: OnceLock::new(),
        }
    }

    fn corners(&self) -> impl Iterator<Item = DVec3> {
        let (low, high) = (self.low, self.high);
        (0..8).map(move |k| {
            DVec3::new(
                if k & 1 == 0 { low.x } else { high.x },
                if k & 2 == 0 { low.y } else { high.y },
                if k & 4 == 0 { low.z } else { high.z },
            )
        })
    }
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
    pub fn new(sketch: Sketch, chosen: &[[f64; 2]], bodies: Vec<(StepId, Arc<Mesh>)>) -> Self {
        let mut inside = Vec::new();
        let mut loops = Vec::new();
        let mut rim = Vec::new();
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
            let around = std::iter::once(outer).chain(region.holes.iter().map(|h| h.polygon()));
            for ring in around {
                for (i, a) in ring.iter().enumerate() {
                    let b = ring[(i + 1) % ring.len()];
                    let middle = [(a[0] + b[0]) / 2.0, (a[1] + b[1]) / 2.0];
                    let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
                    let long = dx.hypot(dy);
                    if long < 1e-9 {
                        continue;
                    }
                    let step = 0.02 / long;
                    let near =
                        [1.0, -1.0].map(|k| [middle[0] - dy * step * k, middle[1] + dx * step * k]);
                    rim.extend(near.into_iter().find(|p| region.contains(*p)));
                }
                loops.push(ring);
            }
        }
        let n = inside.len().max(1) as f64;
        let middle = inside
            .iter()
            .fold([0.0, 0.0], |a, p| [a[0] + p[0] / n, a[1] + p[1] / n]);
        Self {
            base: sketch.plane.origin,
            sketch,
            inside,
            rim,
            loops,
            middle,
            bodies: bodies
                .into_iter()
                .map(|(id, mesh)| Target::new(id, mesh))
                .collect(),
        }
    }

    /// Moves where the sweep begins `offset` along the normal.
    pub fn set_offset(&mut self, offset: f64) {
        let at = DVec3::from(self.base) + self.normal() * offset;
        self.sketch.plane.origin = at.to_array();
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
    /// sweep begins inside of, else the one the sketch touches, even when
    /// another stands further along the way; a cut takes the one gone into.
    pub fn neighbour(&self, reach: Reach, join: bool) -> Option<StepId> {
        const JUST: f64 = 0.05;
        let (start, end): (Vec<f64>, Vec<f64>) = match reach {
            Reach::One(d) => (vec![-JUST * d.signum()], vec![d + JUST * d.signum()]),
            Reach::Symmetric(d) => (Vec::new(), vec![d.abs() + JUST, -d.abs() - JUST]),
            Reach::Through { .. } => (Vec::new(), Vec::new()),
        };
        // A body the sweep runs into from its first step is joined before
        // one that only lies against the sketch from behind.
        let into: Vec<f64> = match reach {
            Reach::One(d) => vec![JUST * d.signum()],
            Reach::Symmetric(_) | Reach::Through { .. } => Vec::new(),
        };
        let begun = || self.most_at(&self.inside, &into).filter(|_| join);
        let touched = || self.most_at(&self.inside, &start).filter(|_| join);
        begun()
            .or_else(touched)
            .or_else(|| self.target(reach))
            .or_else(|| self.most_at(&self.inside, &start))
            .or_else(|| self.most_at(&self.inside, &end))
            .or_else(|| {
                let depths: Vec<f64> = [0.0].into_iter().chain(start).chain(end).collect();
                self.most_at(&self.rim, &depths)
            })
    }

    /// The bodies the swept volume meets or lies against, by their boxes:
    /// those a join or a cut can be given instead of the one found.
    pub fn around(&self, reach: Reach) -> Vec<StepId> {
        const NEAR: f64 = 0.05;
        let (from, to) = self.span(reach);
        let points: Vec<[f64; 2]> = self.inside.iter().chain(&self.rim).copied().collect();
        self.bodies
            .iter()
            .filter(|body| self.may_reach(body, &points, from - NEAR, to + NEAR))
            .map(|body| body.id)
            .collect()
    }

    /// From where to where along the normal the sweep goes.
    fn span(&self, reach: Reach) -> (f64, f64) {
        match reach {
            Reach::One(d) => (d.min(0.0), d.max(0.0)),
            Reach::Symmetric(d) => (-d.abs(), d.abs()),
            Reach::Through { forward } => {
                let far = self.farthest() + 1.0;
                if forward { (0.0, far) } else { (-far, 0.0) }
            }
        }
    }

    /// The body the swept volume goes most into, if it goes into any.
    pub fn target(&self, reach: Reach) -> Option<StepId> {
        let (from, to) = self.span(reach);
        // Moved a hair, so that no line runs along an edge of a mesh, and
        // in order, so that a triangle finds the few it can cover.
        let mut points: Vec<[f64; 2]> = self
            .inside
            .iter()
            .map(|p| [p[0] + 1.3e-4, p[1] + 0.7e-4])
            .collect();
        points.sort_by(|a, b| a[0].total_cmp(&b[0]));
        self.bodies
            .iter()
            .filter(|body| self.may_reach(body, &points, from, to))
            .map(|body| (self.length_inside(&body.mesh, &points, from, to), body.id))
            .filter(|(length, _)| *length > 1e-6)
            .max_by(|a, b| a.0.total_cmp(&b.0))
            .map(|(_, id)| id)
            // A thin wall can pass between the samples; its corners cannot.
            .or_else(|| self.most_corners(from, to))
    }

    /// The body with most corners of its mesh well inside what is swept.
    fn most_corners(&self, from: f64, to: f64) -> Option<StepId> {
        const WELL: f64 = 0.05;
        let plane = &self.sketch.plane;
        let origin = DVec3::from(plane.origin);
        let (x, y) = (DVec3::from(plane.x_axis), DVec3::from(plane.y_axis));
        let normal = self.normal();
        let swept = |p: [f64; 2]| {
            let mut odd = false;
            for ring in &self.loops {
                for (i, a) in ring.iter().enumerate() {
                    let b = ring[(i + 1) % ring.len()];
                    if (a[1] > p[1]) != (b[1] > p[1])
                        && p[0] < a[0] + (p[1] - a[1]) / (b[1] - a[1]) * (b[0] - a[0])
                    {
                        odd = !odd;
                    }
                }
            }
            odd
        };
        self.bodies
            .iter()
            .map(|body| {
                let count = body
                    .mesh
                    .positions
                    .iter()
                    .map(|p| wide(*p) - origin)
                    .filter(|r| {
                        let depth = r.dot(normal);
                        depth > from + WELL && depth < to - WELL && swept([r.dot(x), r.dot(y)])
                    })
                    .count();
                (count, body.id)
            })
            .filter(|(count, _)| *count > 0)
            .max_by_key(|(count, _)| *count)
            .map(|(_, id)| id)
    }

    /// Whether the box of `body` meets the box of the lines at all.
    fn may_reach(&self, body: &Target, points: &[[f64; 2]], from: f64, to: f64) -> bool {
        let plane = &self.sketch.plane;
        let origin = DVec3::from(plane.origin);
        let axes = [
            DVec3::from(plane.x_axis),
            DVec3::from(plane.y_axis),
            self.normal(),
        ];
        let mut low = [f64::INFINITY; 3];
        let mut high = [f64::NEG_INFINITY; 3];
        for corner in body.corners() {
            for k in 0..3 {
                let at = (corner - origin).dot(axes[k]);
                low[k] = low[k].min(at);
                high[k] = high[k].max(at);
            }
        }
        high[2] >= from
            && low[2] <= to
            && points
                .iter()
                .any(|p| (0..2).all(|k| p[k] >= low[k] && p[k] <= high[k]))
    }

    /// How much of the lines through the samples, along the normal from
    /// `from` to `to`, lies inside `mesh`. Every wall counts, however thin:
    /// samples at set depths would step over a web.
    fn length_inside(&self, mesh: &Mesh, points: &[[f64; 2]], from: f64, to: f64) -> f64 {
        let plane = &self.sketch.plane;
        let origin = DVec3::from(plane.origin);
        let (x, y) = (DVec3::from(plane.x_axis), DVec3::from(plane.y_axis));
        let normal = self.normal();
        let mut crossings = vec![Vec::new(); points.len()];
        for triangle in mesh.indices.as_chunks::<3>().0 {
            let [a, b, c] = triangle.map(|i| {
                let r = wide(mesh.positions[i as usize]) - origin;
                [r.dot(x), r.dot(y), r.dot(normal)]
            });
            let (left, right) = (a[0].min(b[0]).min(c[0]), a[0].max(b[0]).max(c[0]));
            let first = points.partition_point(|p| p[0] < left);
            if points.get(first).is_none_or(|p| p[0] > right) {
                continue;
            }
            let (u, v) = ([b[0] - a[0], b[1] - a[1]], [c[0] - a[0], c[1] - a[1]]);
            let det = u[0] * v[1] - v[0] * u[1];
            if det.abs() < 1e-12 {
                continue;
            }
            for (p, met) in points.iter().zip(&mut crossings).skip(first) {
                if p[0] > right {
                    break;
                }
                let w = [p[0] - a[0], p[1] - a[1]];
                let s = (w[0] * v[1] - v[0] * w[1]) / det;
                let t = (u[0] * w[1] - w[0] * u[1]) / det;
                if s >= 0.0 && t >= 0.0 && s + t <= 1.0 {
                    met.push(a[2] + s * (b[2] - a[2]) + t * (c[2] - a[2]));
                }
            }
        }
        crossings
            .into_iter()
            // An odd count means a line grazed the surface: it says nothing.
            .filter(|met| met.len() % 2 == 0)
            .map(|mut met| {
                met.sort_by(f64::total_cmp);
                met.as_chunks::<2>()
                    .0
                    .iter()
                    .map(|[enter, leave]| (leave.min(to) - enter.max(from)).max(0.0))
                    .sum::<f64>()
            })
            .sum()
    }

    /// The body holding most of the `samples` at `depths`.
    fn most_at(&self, samples: &[[f64; 2]], depths: &[f64]) -> Option<StepId> {
        let points: Vec<DVec3> = depths
            .iter()
            .flat_map(|d| samples.iter().map(|p| self.at(*p, *d)))
            .collect();
        self.bodies
            .iter()
            .map(|body| {
                // A body whose box holds none of them is not indexed.
                let near: Vec<DVec3> = points
                    .iter()
                    .copied()
                    .filter(|p| p.cmpge(body.low).all() && p.cmple(body.high).all())
                    .collect();
                if near.is_empty() {
                    return (0, body.id);
                }
                let index = body.inside.get_or_init(|| Inside::new(&body.mesh));
                let hits = near
                    .into_iter()
                    .filter(|p| index.contains(&body.mesh, *p))
                    .count();
                (hits, body.id)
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
            .flat_map(Target::corners)
            .map(|p| (p - origin).dot(self.normal()).abs())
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

    #[test]
    fn regions_far_apart_each_find_what_stands_before_them() {
        // Holes at y = 0 and y = 300; a plate before the second only, and
        // one beside the sweep.
        let plate = |x: f64, y: f64| {
            shapeit_core::Primitive::Box {
                size: [2.0, 40.0, 40.0],
            }
            .build([x, y, -20.0])
            .unwrap()
            .mesh(0.1)
        };
        let mut sketch = Sketch::new(shapeit_sketch::SketchPlane::yz());
        sketch.add_circle([300.0, 0.0], 5.0).unwrap();
        sketch.add_circle([0.0, 0.0], 5.0).unwrap();
        let ids = [StepId(1), StepId(2)];
        let aim = Aim::new(
            sketch,
            &[],
            vec![
                (ids[0], Arc::new(plate(50.0, 120.0))),
                (ids[1], Arc::new(plate(100.0, 280.0))),
            ],
        );
        assert_eq!(aim.target(Reach::One(200.0)), Some(ids[1]));
        assert_eq!(aim.target(Reach::One(80.0)), None);
        assert_eq!(aim.neighbour(Reach::One(101.0), false), Some(ids[1]));
    }

    #[test]
    fn a_thin_wall_far_along_the_way_is_found() {
        // Two webs 2 thick, 500 and 600 along a sweep of 1300 both ways.
        let wall = |x: f64| {
            shapeit_core::Primitive::Box {
                size: [2.0, 40.0, 40.0],
            }
            .build([x, -20.0, -20.0])
            .unwrap()
            .mesh(0.1)
        };
        let mut sketch = Sketch::new(shapeit_sketch::SketchPlane::yz());
        sketch.add_circle([0.0, 0.0], 5.0).unwrap();
        let ids = [StepId(1), StepId(2)];
        let aim = Aim::new(
            sketch,
            &[],
            vec![
                (ids[0], Arc::new(wall(500.0))),
                (ids[1], Arc::new(wall(600.0))),
            ],
        );
        assert!(aim.target(Reach::Symmetric(650.0)).is_some());
        assert_eq!(aim.target(Reach::One(550.0)), Some(ids[0]));
        assert_eq!(aim.target(Reach::One(400.0)), None);
        assert_eq!(aim.target(Reach::One(-650.0)), None);
    }

    #[test]
    fn a_join_finds_a_body_it_only_just_overlaps() {
        // A bar 30 x 96 whose lower end laps 4 mm into a block: less than
        // the spacing of the samples spread over it.
        let block = shapeit_core::Primitive::Box {
            size: [20.0, 60.0, 36.0],
        }
        .build([-10.0, -30.0, 0.0])
        .unwrap()
        .mesh(0.1);
        let mut sketch = Sketch::new(shapeit_sketch::SketchPlane::yz());
        let corners = [[-15.0, 32.0], [15.0, 32.0], [15.0, 128.0], [-15.0, 128.0]];
        for i in 0..4 {
            sketch.add_line(corners[i], corners[(i + 1) % 4]);
        }
        let aim = Aim::new(sketch, &[], vec![(StepId(1), Arc::new(block))]);
        assert_eq!(aim.neighbour(Reach::Symmetric(9.0), true), Some(StepId(1)));
    }

    #[test]
    fn a_join_takes_the_body_it_runs_into_before_the_one_behind() {
        // A boss sketched on a plane where a sleeve ends and a wall begins:
        // the sleeve covers more of the circle, but only the wall is grown.
        let block = |x: f64, width: f64| {
            shapeit_core::Primitive::Box {
                size: [10.0, width, 20.0],
            }
            .build([x, -10.0, -10.0])
            .unwrap()
            .mesh(0.1)
        };
        let mut sketch = Sketch::new(shapeit_sketch::SketchPlane::yz());
        sketch.add_circle([0.0, 0.0], 7.0).unwrap();
        let ids = [StepId(1), StepId(2)];
        let aim = Aim::new(
            sketch,
            &[],
            vec![
                (ids[0], Arc::new(block(-10.0, 20.0))),
                (ids[1], Arc::new(block(0.0, 9.0))),
            ],
        );
        assert_eq!(aim.neighbour(Reach::One(14.0), true), Some(ids[1]));
        assert_eq!(aim.neighbour(Reach::One(-14.0), true), Some(ids[0]));
    }

    #[test]
    fn a_thin_ring_is_found_by_a_wide_cut() {
        // A wall 2 thick, narrower than the spacing of the samples spread
        // over a 120 x 200 rectangle.
        let tube = |r: f64| {
            shapeit_core::Primitive::Cylinder {
                radius: r,
                height: 20.0,
            }
            .build([0.0, 0.0, -10.0])
            .unwrap()
        };
        let ring = tube(28.0)
            .boolean(shapeit_core::Boolean::Difference, &tube(26.0))
            .unwrap()
            .mesh(0.1);
        let mut sketch = Sketch::new(shapeit_sketch::SketchPlane::yz());
        let corners = [[-60.0, -0.03], [60.0, -0.03], [60.0, 200.0], [-60.0, 200.0]];
        for i in 0..4 {
            sketch.add_line(corners[i], corners[(i + 1) % 4]);
        }
        let aim = Aim::new(sketch, &[], vec![(StepId(1), Arc::new(ring))]);
        assert_eq!(
            aim.neighbour(Reach::Symmetric(30.0), false),
            Some(StepId(1))
        );
    }
}
