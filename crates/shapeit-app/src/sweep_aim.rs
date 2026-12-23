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
    bodies: Vec<(StepId, Mesh)>,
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
            bodies,
        }
    }

    pub fn normal(&self) -> DVec3 {
        DVec3::from(self.sketch.plane.normal())
    }

    /// A point of the sketch raised `depth` along its normal.
    pub fn at(&self, p: [f64; 2], depth: f64) -> DVec3 {
        DVec3::from(self.sketch.plane.to_world(p)) + self.normal() * depth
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
        self.bodies
            .iter()
            .map(|(id, mesh)| {
                let hits = self
                    .inside
                    .iter()
                    .map(|p| {
                        depths
                            .iter()
                            .filter(|d| contains(mesh, self.at(*p, **d)))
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
            .flat_map(|(_, mesh)| mesh.positions.iter())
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

/// Whether `p` is inside the closed mesh: a ray from it crosses the surface
/// an odd number of times. The ray leans so as to miss edges.
pub fn contains(mesh: &Mesh, p: DVec3) -> bool {
    let ray = DVec3::new(0.577_215, 0.591_134, 0.564_005).normalize();
    let mut crossings = 0;
    for t in mesh.indices.as_chunks::<3>().0 {
        let [a, b, c] = t.map(|i| wide(mesh.positions[i as usize]));
        let (e1, e2) = (b - a, c - a);
        let h = ray.cross(e2);
        let det = e1.dot(h);
        if det.abs() < 1e-12 {
            continue;
        }
        let s = p - a;
        let u = s.dot(h) / det;
        let q = s.cross(e1);
        let v = ray.dot(q) / det;
        if u >= 0.0 && v >= 0.0 && u + v <= 1.0 && e2.dot(q) / det > 1e-9 {
            crossings += 1;
        }
    }
    crossings % 2 == 1
}
