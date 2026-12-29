//! A part from a drawing (plan phase 12). One sheet of one part: the
//! views are found, the sizes are read from the numbers on it (they win
//! over the lengths of the lines), and the history that builds the part is
//! proposed. Nothing is written until the person accepts it.

use shapeit_core::{Extent, Hole};
use shapeit_document::features::{Axis, Combine};
use shapeit_document::{Document, Operation, StepId};
use shapeit_io::{Element, Label, LineKind, SheetSource};
use shapeit_sketch::regions::regions;
use shapeit_sketch::{Sketch, SketchPlane};

type P2 = [f64; 2];

/// Why no part is made.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Refusal {
    /// A parts list or several positions: an assembly.
    Assembly,
    /// A section, which this mode does not read.
    Section,
    /// A break line: the part is drawn shortened.
    Break,
    /// No outline was found.
    NoViews,
    /// The outline does not close.
    Open,
}

/// One thing taken from the sheet or assumed; `code` names the message.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Fact {
    pub code: &'static str,
    pub value: String,
}

fn fact(code: &'static str, value: impl Into<String>) -> Fact {
    Fact {
        code,
        value: value.into(),
    }
}

/// A connected group of outline lines.
#[derive(Clone, Debug)]
pub struct View {
    pub lines: Vec<(Element, LineKind)>,
    pub min: P2,
    pub max: P2,
}

impl View {
    pub fn size(&self) -> P2 {
        [self.max[0] - self.min[0], self.max[1] - self.min[1]]
    }
}

#[derive(Clone, Debug)]
pub struct Reading {
    /// Largest first is not promised: in reading order, top left first.
    pub views: Vec<View>,
    pub labels: Vec<Label>,
    /// The proposed main view; the person may choose another.
    pub front: usize,
}

#[derive(Clone, Debug, Default)]
pub struct Options {
    /// The main view, over the proposed one.
    pub front: Option<usize>,
    /// The depth, over what the sheet says.
    pub depth: Option<f64>,
}

#[derive(Clone, Debug)]
enum Shape {
    Extrude {
        sketch: Sketch,
        regions: Vec<P2>,
        depth: f64,
    },
    Revolve {
        sketch: Sketch,
    },
}

/// The proposed part.
#[derive(Clone, Debug)]
pub struct Part {
    shape: Shape,
    /// Holes drilled in the top face: place, diameter, name of the step.
    holes: Vec<([f64; 3], f64, String)>,
    pub read: Vec<Fact>,
    pub guessed: Vec<Fact>,
}

impl Part {
    /// Adds the history of the part and gives the steps' ids.
    pub fn apply(&self, document: &mut Document) -> Vec<StepId> {
        let mut ids = Vec::new();
        let mut push = |document: &mut Document, name: &str, operation: Operation| {
            let id = document.push(operation);
            document.looks.entry(id).or_default().name = name.to_owned();
            ids.push(id);
            id
        };
        let body = match &self.shape {
            Shape::Extrude {
                sketch,
                regions,
                depth,
            } => {
                let of = push(
                    document,
                    "",
                    Operation::Sketch {
                        sketch: sketch.clone(),
                    },
                );
                push(
                    document,
                    "",
                    Operation::Extrude {
                        sketch: of,
                        regions: regions.clone(),
                        extent: Extent::Distance { distance: *depth },
                        offset: 0.0,
                        combine: Combine::New,
                        target: None,
                    },
                )
            }
            Shape::Revolve { sketch } => {
                let of = push(
                    document,
                    "",
                    Operation::Sketch {
                        sketch: sketch.clone(),
                    },
                );
                push(
                    document,
                    "",
                    Operation::Revolve {
                        sketch: of,
                        regions: Vec::new(),
                        axis: Axis::X,
                        degrees: 360.0,
                        combine: Combine::New,
                        target: None,
                    },
                )
            }
        };
        for (at, diameter, name) in &self.holes {
            push(
                document,
                name,
                Operation::Hole {
                    body,
                    at: *at,
                    hole: Hole {
                        diameter: *diameter,
                        depth: None,
                        flat: false,
                        head: None,
                    },
                },
            );
        }
        ids
    }

    pub fn is_turned(&self) -> bool {
        matches!(self.shape, Shape::Revolve { .. })
    }
}

fn points(e: &Element) -> Vec<P2> {
    match e {
        Element::Line { a, b } => vec![*a, *b],
        Element::Circle { center, radius } => vec![
            [center[0] - radius, center[1] - radius],
            [center[0] + radius, center[1] + radius],
        ],
        Element::Arc {
            center,
            radius,
            start,
            end,
        } => {
            let sweep = (end - start).rem_euclid(360.0);
            (0..=16)
                .map(|k| {
                    let a = (start + sweep * f64::from(k) / 16.0).to_radians();
                    [center[0] + radius * a.cos(), center[1] + radius * a.sin()]
                })
                .collect()
        }
        Element::Ellipse { center, major, .. } => {
            let r = major[0].hypot(major[1]);
            vec![
                [center[0] - r, center[1] - r],
                [center[0] + r, center[1] + r],
            ]
        }
        Element::Polyline { points, .. } | Element::Smooth { points, .. } => points.clone(),
    }
}

fn bounds(lines: &[(Element, LineKind)]) -> (P2, P2) {
    let (mut lo, mut hi) = ([f64::MAX; 2], [f64::MIN; 2]);
    for p in lines.iter().flat_map(|(e, _)| points(e)) {
        for i in 0..2 {
            lo[i] = lo[i].min(p[i]);
            hi[i] = hi[i].max(p[i]);
        }
    }
    (lo, hi)
}

fn root(of: &mut [usize], mut i: usize) -> usize {
    while of[i] != i {
        of[i] = of[of[i]];
        i = of[i];
    }
    i
}

/// Groups lines whose boxes touch.
fn group(lines: Vec<(Element, LineKind)>) -> Vec<View> {
    let boxes: Vec<(P2, P2)> = lines
        .iter()
        .map(|l| bounds(std::slice::from_ref(l)))
        .collect();
    let mut of: Vec<usize> = (0..lines.len()).collect();
    let gap = 0.05;
    // Sorted by the left side, so only near ones are compared.
    let mut order: Vec<usize> = (0..lines.len()).collect();
    order.sort_by(|&a, &b| boxes[a].0[0].total_cmp(&boxes[b].0[0]));
    for (k, &i) in order.iter().enumerate() {
        for &j in &order[k + 1..] {
            if boxes[j].0[0] > boxes[i].1[0] + gap {
                break;
            }
            if boxes[j].0[1] <= boxes[i].1[1] + gap && boxes[i].0[1] <= boxes[j].1[1] + gap {
                let (a, b) = (root(&mut of, i), root(&mut of, j));
                of[a] = b;
            }
        }
    }
    let mut groups: std::collections::BTreeMap<usize, Vec<(Element, LineKind)>> =
        Default::default();
    for (i, line) in lines.into_iter().enumerate() {
        groups.entry(root(&mut of, i)).or_default().push(line);
    }
    let mut views: Vec<View> = groups
        .into_values()
        .map(|lines| {
            let (min, max) = bounds(&lines);
            View { lines, min, max }
        })
        .collect();
    // The frame of a sheet is no view; what lies within a view, such as
    // a hole or a window, belongs to it.
    views.retain(|v| !frame(v));
    let mut i = 0;
    while i < views.len() {
        let host = (0..views.len()).find(|&j| {
            j != i
                && (0..2).all(|k| {
                    views[i].min[k] >= views[j].min[k] - gap
                        && views[i].max[k] <= views[j].max[k] + gap
                })
        });
        match host {
            Some(j) => {
                let inner = views.swap_remove(i);
                let j = if j == views.len() { i } else { j };
                views[j].lines.extend(inner.lines);
                i = 0;
            }
            None => i += 1,
        }
    }
    views
}

/// Whether the group is a sheet's edge or its ESKD frame, by its size.
fn frame(view: &View) -> bool {
    const SIZES: [P2; 10] = [
        [210.0, 297.0],
        [420.0, 297.0],
        [594.0, 420.0],
        [841.0, 594.0],
        [1189.0, 841.0],
        [185.0, 287.0],
        [395.0, 287.0],
        [569.0, 410.0],
        [816.0, 584.0],
        [1164.0, 831.0],
    ];
    let [w, h] = view.size();
    view.lines.len() <= 8
        && SIZES.iter().any(|[a, b]| {
            ((w - a).abs() < 1.0 && (h - b).abs() < 1.0)
                || ((w - b).abs() < 1.0 && (h - a).abs() < 1.0)
        })
}

fn inside(view: &View, p: P2, margin: f64) -> bool {
    (0..2).all(|i| p[i] > view.min[i] - margin && p[i] < view.max[i] + margin)
}

fn refusals(source: &SheetSource) -> Result<(), Refusal> {
    let mut positions = 0;
    for label in &source.labels {
        let text = label.text.to_lowercase();
        if text.contains("спецификац") || text.contains("сборочн") || text == "сб"
        {
            return Err(Refusal::Assembly);
        }
        if text.starts_with("поз.") {
            positions += 1;
        }
        let pair: Vec<&str> = label.text.split(['-', '–']).map(str::trim).collect();
        let letter = |s: &str| s.chars().count() == 1 && s.chars().all(char::is_alphabetic);
        if matches!(pair[..], [a, b] if a == b && letter(a)) || text.contains("разрез") {
            return Err(Refusal::Section);
        }
        if text.contains("обрыв") {
            return Err(Refusal::Break);
        }
    }
    if positions > 1 {
        return Err(Refusal::Assembly);
    }
    Ok(())
}

/// Finds the views of the sheet and proposes the main one.
pub fn read(source: &SheetSource) -> Result<Reading, Refusal> {
    refusals(source)?;
    let outline: Vec<(Element, LineKind)> = source
        .lines
        .iter()
        .filter(|(_, k)| matches!(k, LineKind::Main | LineKind::Hidden))
        .cloned()
        .collect();
    if outline.is_empty() {
        return Err(Refusal::NoViews);
    }
    let mut views: Vec<View> = group(outline)
        .into_iter()
        .filter(|v| {
            let size = v.size();
            // A title block is full of words.
            let words = source
                .labels
                .iter()
                .filter(|l| inside(v, l.at, 0.0) && l.text.chars().any(char::is_alphabetic))
                .count();
            size[0] > 0.1 && size[1] > 0.1 && words < 4
        })
        .collect();
    if views.is_empty() {
        return Err(Refusal::NoViews);
    }
    views.sort_by(|a, b| {
        b.max[1]
            .total_cmp(&a.max[1])
            .then(a.min[0].total_cmp(&b.min[0]))
    });
    // First angle: the main view has another below it or to its right.
    let score = |i: usize| {
        let v = &views[i];
        let below = views
            .iter()
            .any(|w| w.max[1] < v.min[1] && aligned(v, w, 0));
        let right = views
            .iter()
            .any(|w| w.min[0] > v.max[0] && aligned(v, w, 1));
        (
            usize::from(below) + usize::from(right),
            v.size()[0] * v.size()[1],
        )
    };
    let front = (0..views.len())
        .max_by(|&a, &b| {
            let (x, y) = (score(a), score(b));
            x.0.cmp(&y.0).then(x.1.total_cmp(&y.1))
        })
        .unwrap_or(0);
    Ok(Reading {
        views,
        labels: source.labels.clone(),
        front,
    })
}

/// Whether two views stand in line along axis `i`.
fn aligned(a: &View, b: &View, i: usize) -> bool {
    let tolerance = a.size()[i] * 0.05 + 0.5;
    (a.min[i] - b.min[i]).abs() < tolerance && (a.max[i] - b.max[i]).abs() < tolerance
}

/// A size written on the sheet.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Said {
    Length(f64),
    Diameter { value: f64, count: usize },
    Thread { nominal: f64, count: usize },
}

fn number(text: &str) -> Option<f64> {
    let end = text
        .find(|c: char| !(c.is_ascii_digit() || c == '.' || c == ','))
        .unwrap_or(text.len());
    let v: f64 = text[..end].replace(',', ".").parse().ok()?;
    (v > 0.0 && v.is_finite()).then_some(v)
}

/// "40", "⌀12H7", "4×⌀6", "2 отв. M8", "M16×1,5".
fn said(text: &str) -> Option<Said> {
    let mut rest = text.trim();
    let mut count = 1;
    for by in ["×", "x", "х", " отв.", " отв"] {
        if let Some((head, tail)) = rest.split_once(by)
            && let Ok(n) = head.trim().parse::<usize>()
        {
            count = n;
            rest = tail.trim_start_matches(['.', ' ']);
            break;
        }
    }
    if let Some(tail) = rest.strip_prefix(['⌀', 'Ø', 'ø', '∅']) {
        return number(tail.trim_start()).map(|value| Said::Diameter { value, count });
    }
    if let Some(tail) = rest.strip_prefix(['M', 'М']) {
        return number(tail).map(|nominal| Said::Thread { nominal, count });
    }
    let value = number(rest)?;
    // A bare number with nothing but a tolerance after it.
    let after = rest.trim_start_matches(|c: char| c.is_ascii_digit() || c == '.' || c == ',');
    (after.is_empty() || after.starts_with(['±', '+', '-', ' '])).then_some(Said::Length(value))
}

/// "s5", "t=5", "S = 2,5": the thickness of a flat part.
fn thickness(labels: &[Label]) -> Option<f64> {
    labels.iter().find_map(|l| {
        let text = l.text.trim().to_lowercase();
        let tail = text.strip_prefix(['s', 't'])?;
        number(tail.trim_start_matches(['=', ' ']))
    })
}

/// Model millimetres per millimetre of the sheet: from a written scale,
/// else from the numbers that match sizes of the views.
fn scale_of(reading: &Reading) -> (f64, bool) {
    for label in &reading.labels {
        if let Some((a, b)) = label.text.trim().split_once(':')
            && let (Some(a), Some(b)) = (number(a.trim()), number(b.trim()))
            && (a == 1.0 || b == 1.0)
        {
            return (b / a, true);
        }
    }
    let lengths: Vec<f64> = reading
        .labels
        .iter()
        .filter_map(|l| match said(&l.text) {
            Some(Said::Length(v)) => Some(v),
            _ => None,
        })
        .collect();
    let sizes: Vec<f64> = reading.views.iter().flat_map(View::size).collect();
    let standard = [
        1.0, 2.0, 0.5, 2.5, 0.4, 4.0, 0.25, 5.0, 0.2, 10.0, 0.1, 20.0, 0.05,
    ];
    let matches = |f: f64| {
        lengths
            .iter()
            .filter(|v| sizes.iter().any(|s| (s * f - **v).abs() < **v * 0.02))
            .count()
    };
    let mut best = (1.0, matches(1.0));
    for f in standard {
        let found = matches(f);
        if found > best.1 {
            best = (f, found);
        }
    }
    (best.0, best.1 > 0)
}

/// The written size close to `size`, if any.
fn written(labels: &[Label], size: f64) -> Option<f64> {
    labels
        .iter()
        .filter_map(|l| match said(&l.text) {
            Some(Said::Length(v) | Said::Diameter { value: v, .. }) => Some(v),
            _ => None,
        })
        .filter(|v| (v - size).abs() < size * 0.06)
        .min_by(|a, b| (a - size).abs().total_cmp(&(b - size).abs()))
}

fn pitch(nominal: f64) -> f64 {
    const COARSE: [(f64, f64); 11] = [
        (3.0, 0.5),
        (4.0, 0.7),
        (5.0, 0.8),
        (6.0, 1.0),
        (8.0, 1.25),
        (10.0, 1.5),
        (12.0, 1.75),
        (16.0, 2.0),
        (20.0, 2.5),
        (24.0, 3.0),
        (30.0, 3.5),
    ];
    COARSE
        .iter()
        .find(|(d, _)| (d - nominal).abs() < 1e-9)
        .map_or(nominal * 0.125, |(_, p)| *p)
}

fn sketch_of(lines: impl Iterator<Item = Element>) -> Sketch {
    let drawing = shapeit_io::Drawing {
        elements: lines.collect(),
        skipped: Vec::new(),
    };
    drawing.to_sketch(SketchPlane::xy())
}

/// The radius of each circle of a view and its centre.
fn circles(view: &View) -> Vec<(P2, f64)> {
    view.lines
        .iter()
        .filter_map(|(e, k)| match e {
            Element::Circle { center, radius } if *k == LineKind::Main => Some((*center, *radius)),
            _ => None,
        })
        .collect()
}

/// A round view: only circles about one centre.
fn round_view(view: &View) -> bool {
    let found = circles(view);
    let main = view
        .lines
        .iter()
        .filter(|(_, k)| *k == LineKind::Main)
        .count();
    !found.is_empty()
        && found.len() == main
        && found
            .iter()
            .all(|(c, _)| (c[0] - found[0].0[0]).hypot(c[1] - found[0].0[1]) < 0.1)
}

/// The element with its points moved by `place`, which scales by `k`.
fn moved(e: &Element, place: &impl Fn(P2) -> P2, k: f64) -> Element {
    match e {
        Element::Line { a, b } => Element::Line {
            a: place(*a),
            b: place(*b),
        },
        Element::Arc {
            center,
            radius,
            start,
            end,
        } => Element::Arc {
            center: place(*center),
            radius: radius * k,
            start: *start,
            end: *end,
        },
        Element::Circle { center, radius } => Element::Circle {
            center: place(*center),
            radius: radius * k,
        },
        Element::Polyline { points, closed } => Element::Polyline {
            points: points.iter().map(|p| place(*p)).collect(),
            closed: *closed,
        },
        Element::Smooth { points, closed } => Element::Smooth {
            points: points.iter().map(|p| place(*p)).collect(),
            closed: *closed,
        },
        Element::Ellipse {
            center,
            major,
            ratio,
        } => Element::Ellipse {
            center: place(*center),
            major: [major[0] * k, major[1] * k],
            ratio: *ratio,
        },
    }
}

/// Clips the segment to y ≥ 0.
fn upper(a: P2, b: P2) -> Option<(P2, P2)> {
    let cut = |a: P2, b: P2| {
        let t = a[1] / (a[1] - b[1]);
        [a[0] + (b[0] - a[0]) * t, 0.0]
    };
    let tolerance = 1e-6;
    match (a[1] < -tolerance, b[1] < -tolerance) {
        (true, true) => None,
        (true, false) => Some((cut(a, b), b)),
        (false, true) => Some((a, cut(a, b))),
        // Along the axis: it is added whole afterwards.
        _ if a[1].abs() < tolerance && b[1].abs() < tolerance => None,
        _ => Some((a, b)),
    }
}

/// The part the reading proposes.
pub fn build(reading: &Reading, options: &Options) -> Result<Part, Refusal> {
    let at = options
        .front
        .unwrap_or(reading.front)
        .min(reading.views.len().saturating_sub(1));
    let front = reading.views.get(at).ok_or(Refusal::NoViews)?;
    let (f, scale_known) = scale_of(reading);
    let mut read = Vec::new();
    let mut guessed = Vec::new();
    if !scale_known {
        guessed.push(fact("scale", "1:1"));
    }
    let size = front.size();
    let mut factor = [f, f];
    for (i, code) in [(0, "width"), (1, "height")] {
        match written(&reading.labels, size[i] * f) {
            Some(v) => {
                factor[i] = v / size[i];
                read.push(fact(code, format!("{v}")));
            }
            None => guessed.push(fact(code, format!("{:.2}", size[i] * f))),
        }
    }
    let other: Vec<&View> = reading
        .views
        .iter()
        .enumerate()
        .filter(|(i, _)| *i != at)
        .map(|(_, v)| v)
        .collect();

    // A turned part: symmetric about a centre line, round from the side or
    // sized with diameters.
    let diameters = reading
        .labels
        .iter()
        .filter(|l| matches!(said(&l.text), Some(Said::Diameter { .. })))
        .count();
    let middle = (front.min[1] + front.max[1]) / 2.0;
    let round = other.iter().any(|v| round_view(v));
    if round || (other.is_empty() && diameters > 0 && circles(front).is_empty()) {
        let place = |p: P2| {
            [
                (p[0] - front.min[0]) * factor[0],
                (p[1] - middle) * factor[1],
            ]
        };
        let mut lines = Vec::new();
        for (e, kind) in &front.lines {
            if *kind != LineKind::Main {
                continue;
            }
            for pair in points(e).windows(2) {
                if let Some((a, b)) = upper(place(pair[0]), place(pair[1])) {
                    lines.push(Element::Line { a, b });
                }
            }
        }
        lines.push(Element::Line {
            a: [0.0, 0.0],
            b: [size[0] * factor[0], 0.0],
        });
        let sketch = sketch_of(lines.into_iter());
        if regions(&sketch).is_empty() {
            return Err(Refusal::Open);
        }
        read.push(fact("turned", ""));
        for label in &reading.labels {
            if let Some(Said::Thread { nominal, .. }) = said(&label.text) {
                // Shown on the drawing; the body keeps the smooth shaft.
                read.push(fact("thread", format!("M{nominal}")));
            }
        }
        return Ok(Part {
            shape: Shape::Revolve { sketch },
            holes: Vec::new(),
            read,
            guessed,
        });
    }

    // Curves keep their shape only when both ways are scaled alike.
    let curved = front
        .lines
        .iter()
        .any(|(e, _)| !matches!(e, Element::Line { .. }));
    if curved {
        let even = (factor[0] + factor[1]) / 2.0;
        factor = [even, even];
    }
    let place = |p: P2| {
        [
            (p[0] - front.min[0]) * factor[0],
            (p[1] - front.min[1]) * factor[1],
        ]
    };
    let mut sketch = sketch_of(
        front
            .lines
            .iter()
            .filter(|(e, k)| *k == LineKind::Main && !matches!(e, Element::Circle { .. }))
            .map(|(e, _)| moved(e, &place, factor[0])),
    );
    let outer_circle = circles(front)
        .into_iter()
        .max_by(|a, b| a.1.total_cmp(&b.1));
    let mut holes_from = circles(front);
    // A round plate: its largest circle is the outline.
    if regions(&sketch).is_empty() {
        let (centre, radius) = outer_circle.ok_or(Refusal::Open)?;
        if (radius * 2.0 - size[0]).abs() > size[0] * 0.02 {
            return Err(Refusal::Open);
        }
        sketch = sketch_of(std::iter::once(Element::Circle {
            center: place(centre),
            radius: radius * factor[0],
        }));
        holes_from.retain(|c| (c.1 - radius).abs() > 1e-6);
    }
    let found = regions(&sketch);
    if found.is_empty() {
        return Err(Refusal::Open);
    }
    // A loop standing alone inside another is a window through the part.
    let window = |i: usize| {
        let p = found[i].interior_point();
        found
            .iter()
            .enumerate()
            .any(|(j, r)| j != i && r.holes.iter().any(|h| h.contains(p)) && r.outer.contains(p))
    };
    let kept: Vec<P2> = (0..found.len())
        .filter(|&i| !window(i))
        .map(|i| found[i].interior_point())
        .collect();

    // The depth: written thickness, else the matching side of a view.
    let below = other
        .iter()
        .find(|v| v.max[1] < front.min[1] && aligned(front, v, 0))
        .map(|v| v.size()[1] * f);
    let beside = other
        .iter()
        .find(|v| v.min[0] > front.max[0] && aligned(front, v, 1))
        .map(|v| v.size()[0] * f);
    let depth = if let Some(depth) = options.depth {
        read.push(fact("depth", format!("{depth}")));
        depth
    } else if let Some(t) = thickness(&reading.labels) {
        read.push(fact("thickness", format!("{t}")));
        t
    } else if let Some(side) = below.or(beside) {
        let v = written(&reading.labels, side);
        match v {
            Some(v) => read.push(fact("depth", format!("{v}"))),
            None => guessed.push(fact("depth", format!("{side:.2}"))),
        }
        v.unwrap_or(side)
    } else {
        let depth = (size[0] * factor[0]).min(size[1] * factor[1]) * 0.2;
        guessed.push(fact("depth", format!("{depth:.2}")));
        depth
    };
    if !(depth.is_finite() && depth > 1e-3) {
        return Err(Refusal::NoViews);
    }

    let mut holes = Vec::new();
    for (centre, radius) in holes_from {
        let drawn = radius * 2.0 * f;
        let mut diameter = drawn;
        let mut name = String::new();
        let mut known = false;
        for label in &reading.labels {
            match said(&label.text) {
                Some(Said::Diameter { value, .. }) if (value - drawn).abs() < drawn * 0.08 => {
                    diameter = value;
                    known = true;
                    read.push(fact("hole", format!("Ø{value}")));
                }
                Some(Said::Thread { nominal, .. }) if (nominal - drawn).abs() < drawn * 0.2 => {
                    diameter = nominal - pitch(nominal);
                    name = format!("M{nominal}×{}", pitch(nominal));
                    known = true;
                    read.push(fact("thread", name.clone()));
                }
                _ => continue,
            }
            break;
        }
        if !known {
            guessed.push(fact("hole", format!("Ø{diameter:.2}")));
        }
        let p = place(centre);
        holes.push(([p[0], p[1], depth], diameter, name));
    }
    Ok(Part {
        shape: Shape::Extrude {
            sketch,
            regions: kept,
            depth,
        },
        holes,
        read,
        guessed,
    })
}

/// Why a file gave no part.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Failed {
    File(String),
    Refused(Refusal),
}

impl Refusal {
    pub fn code(self) -> &'static str {
        match self {
            Refusal::Assembly => "assembly",
            Refusal::Section => "section",
            Refusal::Break => "break",
            Refusal::NoViews => "no_views",
            Refusal::Open => "open",
        }
    }

    /// For the command line and MCP.
    pub fn explain(self) -> &'static str {
        match self {
            Refusal::Assembly => "this is an assembly drawing; only one part per sheet is read",
            Refusal::Section => "the sheet has a section, which is not read",
            Refusal::Break => "the part is drawn with a break, so its length is not known",
            Refusal::NoViews => "no outline of a part was found on the sheet",
            Refusal::Open => "the outline does not close",
        }
    }
}

/// The reading of a DXF or vector PDF file.
pub fn read_file(bytes: &[u8]) -> Result<Reading, Failed> {
    let source = shapeit_io::read_sheet(bytes).map_err(|e| Failed::File(e.0))?;
    read(&source).map_err(Failed::Refused)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sizes_are_read_from_their_texts() {
        assert_eq!(said("40"), Some(Said::Length(40.0)));
        assert_eq!(said("12,5 ±0,1"), Some(Said::Length(12.5)));
        assert_eq!(
            said("4×⌀6"),
            Some(Said::Diameter {
                value: 6.0,
                count: 4
            })
        );
        assert_eq!(
            said("2 отв. M8"),
            Some(Said::Thread {
                nominal: 8.0,
                count: 2
            })
        );
        assert_eq!(said("Ra 3,2"), None);
        assert_eq!(said("5 фасок"), Some(Said::Length(5.0)));
    }
}
