//! A flat drawing: what DXF, SVG and a traced picture give, and what a
//! sketch exports as. Lengths in millimetres, angles in degrees, y up.

use std::collections::HashMap;

use serde::{Deserialize, Serialize};
use shapeit_sketch::regions::{Segment, segments_of};
use shapeit_sketch::{Geometry, PointId, Sketch, SketchPlane, SplineKind};

/// What a line of a drawing means, from its layer, pattern or width.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum LineKind {
    #[default]
    Main,
    Hidden,
    Centre,
    /// Dimensions, hatching, frames: not the outline of the part.
    Thin,
}

/// A string placed on a sheet.
#[derive(Clone, Debug, PartialEq)]
pub struct Label {
    pub at: [f64; 2],
    pub text: String,
}

/// A drawing sheet as it is read to make a part from it, in millimetres.
#[derive(Clone, Debug, Default)]
pub struct SheetSource {
    pub lines: Vec<(Element, LineKind)>,
    pub labels: Vec<Label>,
}

/// One piece of a drawing.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Element {
    Line {
        a: [f64; 2],
        b: [f64; 2],
    },
    /// Counter-clockwise from `start` to `end` degrees.
    Arc {
        center: [f64; 2],
        radius: f64,
        start: f64,
        end: f64,
    },
    Circle {
        center: [f64; 2],
        radius: f64,
    },
    /// `major` is the end of the major semi-axis from the centre; `ratio`
    /// is the minor semi-axis over the major.
    Ellipse {
        center: [f64; 2],
        major: [f64; 2],
        ratio: f64,
    },
    /// Straight pieces through the points.
    Polyline {
        points: Vec<[f64; 2]>,
        closed: bool,
    },
    /// A smooth curve through the points.
    Smooth {
        points: Vec<[f64; 2]>,
        closed: bool,
    },
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Drawing {
    pub elements: Vec<Element>,
    /// What the reader left out, one line each ("12 TEXT entities").
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub skipped: Vec<String>,
}

fn map2(p: [f64; 2], f: &impl Fn([f64; 2]) -> [f64; 2]) -> [f64; 2] {
    f(p)
}

impl Element {
    /// The points the element passes through or around, for its bounds.
    fn extent(&self) -> Vec<[f64; 2]> {
        match self {
            Self::Line { a, b } => vec![*a, *b],
            Self::Arc { center, radius, .. } | Self::Circle { center, radius } => vec![
                [center[0] - radius, center[1] - radius],
                [center[0] + radius, center[1] + radius],
            ],
            Self::Ellipse { center, major, .. } => {
                let r = major[0].hypot(major[1]);
                vec![
                    [center[0] - r, center[1] - r],
                    [center[0] + r, center[1] + r],
                ]
            }
            Self::Polyline { points, .. } | Self::Smooth { points, .. } => points.clone(),
        }
    }

    /// The element moved by `f`, which must keep shapes (move, turn,
    /// scale the same in x and y, mirror); `k` is its scale and `flip`
    /// whether it mirrors.
    fn mapped(&self, f: &impl Fn([f64; 2]) -> [f64; 2], k: f64, flip: bool, turn: f64) -> Element {
        match self {
            Self::Line { a, b } => Self::Line {
                a: map2(*a, f),
                b: map2(*b, f),
            },
            Self::Arc {
                center,
                radius,
                start,
                end,
            } => {
                let (s, e) = if flip {
                    (turn - end, turn - start)
                } else {
                    (start + turn, end + turn)
                };
                Self::Arc {
                    center: map2(*center, f),
                    radius: radius * k,
                    start: s,
                    end: e,
                }
            }
            Self::Circle { center, radius } => Self::Circle {
                center: map2(*center, f),
                radius: radius * k,
            },
            Self::Ellipse {
                center,
                major,
                ratio,
            } => {
                let c = map2(*center, f);
                let m = map2([center[0] + major[0], center[1] + major[1]], f);
                Self::Ellipse {
                    center: c,
                    major: [m[0] - c[0], m[1] - c[1]],
                    ratio: *ratio,
                }
            }
            Self::Polyline { points, closed } => Self::Polyline {
                points: points.iter().map(|&p| map2(p, f)).collect(),
                closed: *closed,
            },
            Self::Smooth { points, closed } => Self::Smooth {
                points: points.iter().map(|&p| map2(p, f)).collect(),
                closed: *closed,
            },
        }
    }
}

impl Drawing {
    /// The box around the drawing: `None` when it is empty.
    pub fn bounds(&self) -> Option<([f64; 2], [f64; 2])> {
        let pts: Vec<[f64; 2]> = self.elements.iter().flat_map(Element::extent).collect();
        let first = *pts.first()?;
        Some(pts.iter().fold((first, first), |(lo, hi), p| {
            (
                [lo[0].min(p[0]), lo[1].min(p[1])],
                [hi[0].max(p[0]), hi[1].max(p[1])],
            )
        }))
    }

    /// Scaled by `k` around the origin.
    pub fn scaled(&self, k: f64) -> Drawing {
        self.map(
            &|p| [p[0] * k, p[1] * k],
            k.abs(),
            k < 0.0,
            if k < 0.0 { 180.0 } else { 0.0 },
        )
    }

    pub fn translated(&self, by: [f64; 2]) -> Drawing {
        self.map(&|p| [p[0] + by[0], p[1] + by[1]], 1.0, false, 0.0)
    }

    /// Mirrored top to bottom (`y → −y`): SVG and pictures have y down.
    pub fn flipped_y(&self) -> Drawing {
        self.map(&|p| [p[0], -p[1]], 1.0, true, 0.0)
    }

    fn map(&self, f: &impl Fn([f64; 2]) -> [f64; 2], k: f64, flip: bool, turn: f64) -> Drawing {
        Drawing {
            elements: self
                .elements
                .iter()
                .map(|e| e.mapped(f, k, flip, turn))
                .collect(),
            skipped: self.skipped.clone(),
        }
    }

    /// The drawing as a sketch on `plane`. Ends that meet share a point, so
    /// the sketch's constraints and regions see them joined.
    pub fn to_sketch(&self, plane: SketchPlane) -> Sketch {
        let mut sketch = Sketch::new(plane);
        let size = self
            .bounds()
            .map_or(1.0, |(lo, hi)| (hi[0] - lo[0]).hypot(hi[1] - lo[1]));
        let weld = (size * 1e-7).max(1e-9);
        let mut index: HashMap<(i64, i64), Vec<PointId>> = HashMap::new();
        let mut point = |sketch: &mut Sketch, p: [f64; 2]| -> PointId {
            let key = ((p[0] / weld).round() as i64, (p[1] / weld).round() as i64);
            for dx in -1..=1 {
                for dy in -1..=1 {
                    if let Some(ids) = index.get(&(key.0 + dx, key.1 + dy)) {
                        for &id in ids {
                            let q = sketch.at(id);
                            if (q[0] - p[0]).hypot(q[1] - p[1]) <= weld {
                                return id;
                            }
                        }
                    }
                }
            }
            let id = sketch.add_point(p);
            index.entry(key).or_default().push(id);
            id
        };
        for e in &self.elements {
            let geometry = match e {
                Element::Line { a, b } => {
                    let (a, b) = (point(&mut sketch, *a), point(&mut sketch, *b));
                    (a != b).then_some(Geometry::Line { a, b })
                }
                Element::Arc {
                    center,
                    radius,
                    start,
                    end,
                } => {
                    let at = |deg: f64| {
                        let r = deg.to_radians();
                        [center[0] + radius * r.cos(), center[1] + radius * r.sin()]
                    };
                    let c = point(&mut sketch, *center);
                    let s = point(&mut sketch, at(*start));
                    let e = point(&mut sketch, at(*end));
                    (s != e).then_some(Geometry::Arc {
                        center: c,
                        start: s,
                        end: e,
                    })
                }
                Element::Circle { center, radius } => Some(Geometry::Circle {
                    center: point(&mut sketch, *center),
                    radius: *radius,
                }),
                Element::Ellipse {
                    center,
                    major,
                    ratio,
                } => {
                    let c = point(&mut sketch, *center);
                    let m = sketch.add_point([center[0] + major[0], center[1] + major[1]]);
                    Some(Geometry::Ellipse {
                        center: c,
                        major: m,
                        minor: major[0].hypot(major[1]) * ratio,
                    })
                }
                Element::Polyline { points, closed } => {
                    let ids: Vec<PointId> = points.iter().map(|&p| point(&mut sketch, p)).collect();
                    let n = ids.len();
                    let pairs = if *closed { n } else { n.saturating_sub(1) };
                    for i in 0..pairs {
                        let (a, b) = (ids[i], ids[(i + 1) % n]);
                        if a != b {
                            let _ = sketch.add_curve(Geometry::Line { a, b });
                        }
                    }
                    None
                }
                Element::Smooth { points, closed } => {
                    let mut ids: Vec<PointId> = Vec::new();
                    for &p in points {
                        let id = sketch.add_point(p);
                        ids.push(id);
                    }
                    // The ends join the rest of the drawing.
                    if !closed && let (Some(&first), Some(&last)) = (points.first(), points.last())
                    {
                        let n = ids.len();
                        ids[0] = point(&mut sketch, first);
                        ids[n - 1] = point(&mut sketch, last);
                    }
                    (ids.len() >= 2).then_some(Geometry::Spline {
                        points: ids,
                        spline: SplineKind::Through,
                        closed: *closed,
                    })
                }
            };
            if let Some(g) = geometry {
                let _ = sketch.add_curve(g);
            }
        }
        sketch
    }

    /// A sketch as a drawing: lines, arcs and circles; ellipses and
    /// splines as fine polylines. Construction curves are left out.
    pub fn from_sketch(sketch: &Sketch) -> Drawing {
        let mut elements = Vec::new();
        for curve in sketch.curves.iter().filter(|c| !c.construction) {
            match &curve.geometry {
                Geometry::Circle { center, radius } => elements.push(Element::Circle {
                    center: sketch.at(*center),
                    radius: *radius,
                }),
                Geometry::Point { .. } => {}
                Geometry::Line { .. } | Geometry::Arc { .. } => {
                    for s in segments_of(sketch, curve) {
                        elements.push(element_of(&s));
                    }
                }
                _ => {
                    let segs = segments_of(sketch, curve);
                    let mut points: Vec<[f64; 2]> = Vec::new();
                    for s in &segs {
                        if let Segment::Line { a, b, .. } = s {
                            if points.last() != Some(a) {
                                points.push(*a);
                            }
                            points.push(*b);
                        } else {
                            elements.push(element_of(s));
                        }
                    }
                    if points.len() >= 2 {
                        let closed = points.first() == points.last();
                        if closed {
                            points.pop();
                        }
                        elements.push(Element::Polyline { points, closed });
                    }
                }
            }
        }
        Drawing {
            elements,
            skipped: Vec::new(),
        }
    }
}

fn element_of(s: &Segment) -> Element {
    match *s {
        Segment::Line { a, b, .. } => Element::Line { a, b },
        Segment::Arc {
            center,
            radius,
            start,
            sweep,
            ..
        } => {
            let (s0, s1) = if sweep >= 0.0 {
                (start, start + sweep)
            } else {
                (start + sweep, start)
            };
            Element::Arc {
                center,
                radius,
                start: s0.to_degrees(),
                end: s1.to_degrees(),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    pub(crate) fn plate() -> Drawing {
        Drawing {
            elements: vec![
                Element::Polyline {
                    points: vec![[0.0, 0.0], [60.0, 0.0], [60.0, 40.0], [0.0, 40.0]],
                    closed: true,
                },
                Element::Circle {
                    center: [30.0, 20.0],
                    radius: 5.0,
                },
            ],
            skipped: Vec::new(),
        }
    }

    #[test]
    fn a_drawing_becomes_a_sketch_with_a_region_and_a_hole() {
        let sketch = plate().to_sketch(SketchPlane::xy());
        assert_eq!(sketch.points.len(), 5);
        let regions = shapeit_sketch::regions::regions(&sketch);
        assert_eq!(regions.len(), 2);
        let back = Drawing::from_sketch(&sketch);
        assert_eq!(back.elements.len(), 5);
        assert_eq!(back.bounds(), Some(([0.0, 0.0], [60.0, 40.0])));
    }

    #[test]
    fn arcs_keep_their_turn_when_flipped() {
        let d = Drawing {
            elements: vec![Element::Arc {
                center: [0.0, 0.0],
                radius: 1.0,
                start: 0.0,
                end: 90.0,
            }],
            skipped: Vec::new(),
        };
        let f = d.flipped_y();
        assert_eq!(
            f.elements[0],
            Element::Arc {
                center: [0.0, -0.0],
                radius: 1.0,
                start: -90.0,
                end: 0.0
            }
        );
        assert_eq!(d.scaled(2.0).bounds(), Some(([-2.0, -2.0], [2.0, 2.0])));
    }
}
