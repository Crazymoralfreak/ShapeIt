//! Printed circuit boards for an enclosure (Д-3): the outline, the holes
//! and where the parts sit. Read from KiCad `.kicad_pcb` (our own reading
//! of its S-expressions; no KiCad code, which is GPL) and from IDF 3.0
//! `.emn`. Millimetres, y up, the board's top face at z = thickness.

use serde::{Deserialize, Serialize};

use crate::{Drawing, Element, Error, Result};

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Hole {
    pub center: [f64; 2],
    pub diameter: f64,
    /// A hole for a screw that holds the board (not for a part's lead).
    pub mounting: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Side {
    Top,
    Bottom,
}

/// Which edge of the board's box a part reaches over or touches.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Edge {
    Left,
    Right,
    Front,
    Back,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Part {
    pub reference: String,
    /// The box around the part's pads and outline.
    pub min: [f64; 2],
    pub max: [f64; 2],
    pub side: Side,
    /// The edge it touches, for a connector to get an opening.
    pub edge: Option<Edge>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Board {
    pub outline: Drawing,
    pub thickness: f64,
    pub holes: Vec<Hole>,
    pub parts: Vec<Part>,
}

/// A part closer than this to the edge of the board's box touches it.
const EDGE_GAP: f64 = 1.5;

impl Board {
    /// The box of the outline.
    pub fn bounds(&self) -> Option<([f64; 2], [f64; 2])> {
        self.outline.bounds()
    }

    fn mark_edges(&mut self) {
        let Some((lo, hi)) = self.bounds() else {
            return;
        };
        for p in &mut self.parts {
            p.edge = if p.min[0] <= lo[0] + EDGE_GAP {
                Some(Edge::Left)
            } else if p.max[0] >= hi[0] - EDGE_GAP {
                Some(Edge::Right)
            } else if p.min[1] <= lo[1] + EDGE_GAP {
                Some(Edge::Front)
            } else if p.max[1] >= hi[1] - EDGE_GAP {
                Some(Edge::Back)
            } else {
                None
            };
        }
    }

    fn flip_y(&mut self) {
        self.outline = self.outline.flipped_y();
        for h in &mut self.holes {
            h.center[1] = -h.center[1];
        }
        for p in &mut self.parts {
            let (a, b) = (-p.max[1], -p.min[1]);
            p.min[1] = a;
            p.max[1] = b;
        }
    }
}

/// A node of an S-expression.
#[derive(Clone, Debug, PartialEq)]
enum Sx {
    List(Vec<Sx>),
    Atom(String),
}

impl Sx {
    fn name(&self) -> Option<&str> {
        match self {
            Sx::List(items) => match items.first() {
                Some(Sx::Atom(a)) => Some(a),
                _ => None,
            },
            Sx::Atom(_) => None,
        }
    }
    fn items(&self) -> &[Sx] {
        match self {
            Sx::List(items) => items,
            Sx::Atom(_) => &[],
        }
    }
    fn children<'a>(&'a self, name: &'a str) -> impl Iterator<Item = &'a Sx> + 'a {
        self.items().iter().filter(move |c| c.name() == Some(name))
    }
    fn child(&self, name: &str) -> Option<&Sx> {
        self.items().iter().find(|c| c.name() == Some(name))
    }
    fn atom(&self, i: usize) -> Option<&str> {
        match self.items().get(i) {
            Some(Sx::Atom(a)) => Some(a),
            _ => None,
        }
    }
    fn num(&self, i: usize) -> Option<f64> {
        self.atom(i)?.parse().ok()
    }
    fn xy(&self, name: &str) -> Option<[f64; 2]> {
        let c = self.child(name)?;
        Some([c.num(1)?, c.num(2)?])
    }
    fn layer(&self) -> Option<&str> {
        self.child("layer")?.atom(1)
    }
}

fn parse_sx(text: &str) -> Result<Sx> {
    let mut stack: Vec<Vec<Sx>> = vec![Vec::new()];
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '(' => {
                if stack.len() > 200 {
                    return Err(Error::new("the board file nests too deep"));
                }
                stack.push(Vec::new());
            }
            ')' => {
                let done = stack.pop().ok_or_else(|| Error::new("a ) without its ("))?;
                stack
                    .last_mut()
                    .ok_or_else(|| Error::new("a ) without its ("))?
                    .push(Sx::List(done));
            }
            '"' => {
                let mut s = String::new();
                while let Some(c) = chars.next() {
                    match c {
                        '"' => break,
                        '\\' => {
                            if let Some(n) = chars.next() {
                                s.push(n);
                            }
                        }
                        _ => s.push(c),
                    }
                }
                if let Some(top) = stack.last_mut() {
                    top.push(Sx::Atom(s));
                }
            }
            c if c.is_whitespace() => {}
            _ => {
                let mut s = String::from(c);
                while let Some(&n) = chars.peek() {
                    if n.is_whitespace() || n == '(' || n == ')' {
                        break;
                    }
                    s.push(n);
                    chars.next();
                }
                if let Some(top) = stack.last_mut() {
                    top.push(Sx::Atom(s));
                }
            }
        }
    }
    if stack.len() != 1 {
        return Err(Error::new("the board file ends before its brackets close"));
    }
    stack
        .pop()
        .and_then(|mut v| v.pop())
        .ok_or_else(|| Error::new("the board file is empty"))
}

/// The arc through three points, counter-clockwise.
fn arc3(a: [f64; 2], m: [f64; 2], b: [f64; 2]) -> Element {
    let d = 2.0 * (a[0] * (m[1] - b[1]) + m[0] * (b[1] - a[1]) + b[0] * (a[1] - m[1]));
    if d.abs() < 1e-12 {
        return Element::Line { a, b };
    }
    let sq = |p: [f64; 2]| p[0] * p[0] + p[1] * p[1];
    let cx = (sq(a) * (m[1] - b[1]) + sq(m) * (b[1] - a[1]) + sq(b) * (a[1] - m[1])) / d;
    let cy = (sq(a) * (b[0] - m[0]) + sq(m) * (a[0] - b[0]) + sq(b) * (m[0] - a[0])) / d;
    let ang = |p: [f64; 2]| (p[1] - cy).atan2(p[0] - cx).to_degrees();
    let radius = (a[0] - cx).hypot(a[1] - cy);
    // Counter-clockwise from a to b passes m when d > 0.
    let (start, end) = if d > 0.0 {
        (ang(a), ang(b))
    } else {
        (ang(b), ang(a))
    };
    Element::Arc {
        center: [cx, cy],
        radius,
        start,
        end,
    }
}

fn rotate(p: [f64; 2], deg: f64) -> [f64; 2] {
    // KiCad turns clockwise on screen (y down) for positive angles, which
    // is counter-clockwise in its own coordinates read with y down.
    let r = -deg.to_radians();
    [
        p[0] * r.cos() - p[1] * r.sin(),
        p[0] * r.sin() + p[1] * r.cos(),
    ]
}

fn kicad_outline(item: &Sx, out: &mut Vec<Element>) {
    match item.name() {
        Some("gr_line") => {
            if let (Some(a), Some(b)) = (item.xy("start"), item.xy("end")) {
                out.push(Element::Line { a, b });
            }
        }
        Some("gr_rect") => {
            if let (Some(a), Some(b)) = (item.xy("start"), item.xy("end")) {
                out.push(Element::Polyline {
                    points: vec![a, [b[0], a[1]], b, [a[0], b[1]]],
                    closed: true,
                });
            }
        }
        Some("gr_circle") => {
            if let (Some(c), Some(e)) = (item.xy("center"), item.xy("end")) {
                out.push(Element::Circle {
                    center: c,
                    radius: (e[0] - c[0]).hypot(e[1] - c[1]),
                });
            }
        }
        Some("gr_arc") => {
            if let (Some(a), Some(m), Some(b)) = (item.xy("start"), item.xy("mid"), item.xy("end"))
            {
                // Drawn here in KiCad's y-down coordinates: the sense
                // flips with y later.
                out.push(arc3(a, m, b));
            } else if let (Some(c), Some(e), Some(angle)) = (
                item.xy("start"),
                item.xy("end"),
                item.child("angle").and_then(|x| x.num(1)),
            ) {
                // KiCad 5: the centre, the start, and the angle.
                let r = (e[0] - c[0]).hypot(e[1] - c[1]);
                let s = (e[1] - c[1]).atan2(e[0] - c[0]).to_degrees();
                let (s, t) = if angle >= 0.0 {
                    (s, s + angle)
                } else {
                    (s + angle, s)
                };
                out.push(Element::Arc {
                    center: c,
                    radius: r,
                    start: s,
                    end: t,
                });
            }
        }
        Some("gr_poly") => {
            if let Some(pts) = item.child("pts") {
                let points: Vec<[f64; 2]> = pts
                    .children("xy")
                    .filter_map(|p| Some([p.num(1)?, p.num(2)?]))
                    .collect();
                if points.len() >= 3 {
                    out.push(Element::Polyline {
                        points,
                        closed: true,
                    });
                }
            }
        }
        _ => {}
    }
}

pub fn read_kicad(bytes: &[u8]) -> Result<Board> {
    let text = String::from_utf8_lossy(bytes);
    let root = parse_sx(&text)?;
    if root.name() != Some("kicad_pcb") {
        return Err(Error::new("not a KiCad board file"));
    }
    let mut board = Board {
        thickness: root
            .child("general")
            .and_then(|g| g.child("thickness"))
            .and_then(|t| t.num(1))
            .unwrap_or(1.6),
        ..Board::default()
    };
    for item in root.items() {
        if item.layer() == Some("Edge.Cuts") {
            kicad_outline(item, &mut board.outline.elements);
        }
    }
    for fp in root.children("footprint").chain(root.children("module")) {
        let at = fp.child("at");
        let origin = at
            .and_then(|a| Some([a.num(1)?, a.num(2)?]))
            .unwrap_or_default();
        let turn = at.and_then(|a| a.num(3)).unwrap_or(0.0);
        let place = |p: [f64; 2]| {
            let r = rotate(p, turn);
            [origin[0] + r[0], origin[1] + r[1]]
        };
        let library = fp.atom(1).unwrap_or("");
        let reference = fp
            .children("property")
            .find(|p| p.atom(1) == Some("Reference"))
            .and_then(|p| p.atom(2))
            .or_else(|| {
                fp.children("fp_text")
                    .find(|t| t.atom(1) == Some("reference"))
                    .and_then(|t| t.atom(2))
            })
            .unwrap_or("")
            .to_owned();
        let side = if fp.layer().is_some_and(|l| l.starts_with("B.")) {
            Side::Bottom
        } else {
            Side::Top
        };
        let mut lo = [f64::INFINITY; 2];
        let mut hi = [f64::NEG_INFINITY; 2];
        let mut grow = |p: [f64; 2]| {
            lo = [lo[0].min(p[0]), lo[1].min(p[1])];
            hi = [hi[0].max(p[0]), hi[1].max(p[1])];
        };
        for pad in fp.children("pad") {
            let Some(pa) = pad.child("at") else { continue };
            let local = [pa.num(1).unwrap_or(0.0), pa.num(2).unwrap_or(0.0)];
            let size = pad.child("size").map_or([0.0; 2], |s| {
                [s.num(1).unwrap_or(0.0), s.num(2).unwrap_or(0.0)]
            });
            for corner in [[-1.0, -1.0], [1.0, 1.0], [-1.0, 1.0], [1.0, -1.0]] {
                grow(place([
                    local[0] + corner[0] * size[0] / 2.0,
                    local[1] + corner[1] * size[1] / 2.0,
                ]));
            }
            let kind = pad.atom(2).unwrap_or("");
            if let Some(drill) = pad
                .child("drill")
                .and_then(|d| d.num(1).or_else(|| d.num(2)))
            {
                let mounting = kind == "np_thru_hole" || library.contains("MountingHole");
                if mounting {
                    board.holes.push(Hole {
                        center: place(local),
                        diameter: drill,
                        mounting,
                    });
                }
            }
        }
        for line in fp
            .children("fp_line")
            .filter(|l| l.layer().is_some_and(|x| x.ends_with("CrtYd")))
        {
            for end in ["start", "end"] {
                if let Some(p) = line.xy(end) {
                    grow(place(p));
                }
            }
        }
        if lo[0].is_finite() && !library.contains("MountingHole") {
            board.parts.push(Part {
                reference,
                min: lo,
                max: hi,
                side,
                edge: None,
            });
        }
    }
    if board.outline.elements.is_empty() {
        return Err(Error::new("the board has no outline on Edge.Cuts"));
    }
    board.flip_y();
    board.mark_edges();
    Ok(board)
}

/// IDF 3.0 board file: outline, drilled holes, placement.
pub fn read_idf(bytes: &[u8]) -> Result<Board> {
    let text = String::from_utf8_lossy(bytes);
    let mut unit = 1.0;
    let mut board = Board {
        thickness: 1.6,
        ..Board::default()
    };
    let mut section = String::new();
    let mut in_section = 0usize;
    let mut loop_points: Vec<(i64, [f64; 2], f64)> = Vec::new();
    let mut placement_name: Option<String> = None;
    for line in text.lines() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        if let Some(name) = line.strip_prefix('.') {
            if name.starts_with("END_") {
                section.clear();
            } else {
                section = name.split_whitespace().next().unwrap_or("").to_owned();
                in_section = 0;
            }
            continue;
        }
        in_section += 1;
        let words = idf_words(line);
        let num = |i: usize| words.get(i).and_then(|w| w.parse::<f64>().ok());
        match section.as_str() {
            "HEADER" if in_section == 2 => {
                if words.get(1).map(String::as_str) == Some("THOU") {
                    unit = 0.0254;
                }
            }
            "BOARD_OUTLINE" => {
                if in_section == 1 {
                    board.thickness = num(0).unwrap_or(1.6) * unit;
                } else if let (Some(l), Some(x), Some(y), Some(a)) =
                    (num(0), num(1), num(2), num(3))
                {
                    loop_points.push((l as i64, [x * unit, y * unit], a));
                }
            }
            "DRILLED_HOLES" => {
                if let (Some(d), Some(x), Some(y)) = (num(0), num(1), num(2)) {
                    let kind = words.get(5).map(String::as_str).unwrap_or("");
                    if kind == "MTG"
                        || kind == "TOOL"
                        || words.get(3).map(String::as_str) == Some("NPTH")
                    {
                        board.holes.push(Hole {
                            center: [x * unit, y * unit],
                            diameter: d * unit,
                            mounting: true,
                        });
                    }
                }
            }
            "PLACEMENT" => {
                if in_section % 2 == 1 {
                    placement_name = words.get(2).cloned();
                } else if let (Some(x), Some(y)) = (num(0), num(1)) {
                    // The part outlines are in the library file: a 5 mm box.
                    let c = [x * unit, y * unit];
                    board.parts.push(Part {
                        reference: placement_name.take().unwrap_or_default(),
                        min: [c[0] - 2.5, c[1] - 2.5],
                        max: [c[0] + 2.5, c[1] + 2.5],
                        side: if words.get(4).map(String::as_str) == Some("BOTTOM") {
                            Side::Bottom
                        } else {
                            Side::Top
                        },
                        edge: None,
                    });
                }
            }
            _ => {}
        }
    }
    // Loops: points joined in order; an angle of 360 is a circle from the
    // centre (previous point) through this one, other angles are arcs.
    let mut i = 0;
    while i < loop_points.len() {
        let (label, _, _) = loop_points[i];
        let mut j = i;
        while j < loop_points.len() && loop_points[j].0 == label {
            j += 1;
        }
        for k in i + 1..j {
            let (a, (_, b, angle)) = (loop_points[k - 1].1, loop_points[k]);
            if (angle.abs() - 360.0).abs() < 1e-9 {
                board.outline.elements.push(Element::Circle {
                    center: a,
                    radius: (b[0] - a[0]).hypot(b[1] - a[1]),
                });
            } else if angle.abs() < 1e-9 {
                board.outline.elements.push(Element::Line { a, b });
            } else {
                let bulge = (angle.to_radians() / 4.0).tan();
                board
                    .outline
                    .elements
                    .push(crate::dxf::bulge_arc(a, b, bulge));
            }
        }
        i = j;
    }
    if board.outline.elements.is_empty() {
        return Err(Error::new("the IDF file has no board outline"));
    }
    board.mark_edges();
    Ok(board)
}

/// Words of an IDF line; "quoted words" stay one.
fn idf_words(line: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    let mut quoted = false;
    for c in line.chars() {
        match c {
            '"' => quoted = !quoted,
            c if c.is_whitespace() && !quoted => {
                if !cur.is_empty() {
                    out.push(std::mem::take(&mut cur));
                }
            }
            _ => cur.push(c),
        }
    }
    if !cur.is_empty() {
        out.push(cur);
    }
    out
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    pub const KICAD: &str = r#"(kicad_pcb (version 20221018) (generator pcbnew)
  (general (thickness 1.6))
  (gr_rect (start 100 100) (end 160 140) (layer "Edge.Cuts") (width 0.1))
  (footprint "MountingHole:MountingHole_3.2mm_M3" (layer "F.Cu") (at 104 104)
    (property "Reference" "H1")
    (pad "" np_thru_hole circle (at 0 0) (size 3.2 3.2) (drill 3.2) (layers "*.Cu")))
  (footprint "MountingHole:MountingHole_3.2mm_M3" (layer "F.Cu") (at 156 136)
    (property "Reference" "H2")
    (pad "" np_thru_hole circle (at 0 0) (size 3.2 3.2) (drill 3.2) (layers "*.Cu")))
  (footprint "Connector_USB:USB_C" (layer "F.Cu") (at 130 101 0)
    (property "Reference" "J1")
    (pad "1" smd rect (at -3 0) (size 1 2) (layers "F.Cu"))
    (pad "2" smd rect (at 3 0) (size 1 2) (layers "F.Cu"))
    (fp_line (start -4.5 -1) (end 4.5 6) (layer "F.CrtYd") (width 0.05)))
  (footprint "Package_SO:SOIC-8" (layer "B.Cu") (at 130 120 90)
    (fp_text reference "U1" (at 0 0) (layer "B.SilkS"))
    (pad "1" smd rect (at -2.5 -1.9) (size 1.5 0.6) (layers "B.Cu")))
)"#;

    #[test]
    fn a_kicad_board_with_holes_and_a_connector_on_the_edge() {
        let b = read_kicad(KICAD.as_bytes()).unwrap_or_default();
        assert_eq!(b.thickness, 1.6);
        assert_eq!(b.holes.len(), 2);
        assert_eq!(b.holes[0].center, [104.0, -104.0]);
        let (lo, hi) = b.bounds().unwrap_or_default();
        assert_eq!((lo, hi), ([100.0, -140.0], [160.0, -100.0]));
        assert_eq!(b.parts.len(), 2);
        let j1 = &b.parts[0];
        assert_eq!(j1.reference, "J1");
        // At the board's back edge (y up: the top of the picture).
        assert_eq!(j1.edge, Some(Edge::Back));
        assert_eq!(b.parts[1].side, Side::Bottom);
        assert_eq!(b.parts[1].reference, "U1");
    }

    #[test]
    fn an_idf_board_in_thou() {
        let emn = ".HEADER\nBOARD_FILE 3.0 \"x\" 2024/01/01.00:00:00 1\n\"board\" THOU\n.END_HEADER\n.BOARD_OUTLINE MCAD\n62.0\n0 0 0 0\n0 2000 0 0\n0 2000 1000 0\n0 0 1000 0\n0 0 0 0\n.END_BOARD_OUTLINE\n.DRILLED_HOLES\n125 100 100 NPTH BOARD MTG ECAD\n40 500 500 PTH J1 PIN ECAD\n.END_DRILLED_HOLES\n.PLACEMENT\n\"CONN\" \"USB\" J1\n1000 980 0 0 TOP PLACED\n.END_PLACEMENT\n";
        let b = read_idf(emn.as_bytes()).unwrap_or_default();
        assert!((b.thickness - 1.5748).abs() < 1e-9);
        assert_eq!(b.outline.elements.len(), 4);
        assert_eq!(b.holes.len(), 1);
        assert!((b.holes[0].diameter - 3.175).abs() < 1e-9);
        assert_eq!(b.parts[0].edge, Some(Edge::Back));
    }

    #[test]
    fn rubbish_is_refused() {
        assert!(read_kicad(b"(kicad_pcb (general)").is_err());
        assert!(read_kicad(b"(other)").is_err());
        assert!(read_kicad(b"(kicad_pcb)").is_err());
        assert!(read_idf(b"hello").is_err());
    }
}
