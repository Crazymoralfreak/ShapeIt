//! IGES 5.3 text: 80 columns in the sections S, G, D, P and T.

use std::fmt::Write as _;

use super::brep::{Patch, Solid, Spline, Surface, V3, cross, dot, sub};
use crate::Result;

struct Item {
    kind: u32,
    form: u32,
    /// Geometry that only others point at.
    dependent: bool,
    data: String,
}

#[derive(Default)]
struct File {
    items: Vec<Item>,
}

fn real(v: f64) -> String {
    let v = if v.is_finite() { v } else { 0.0 };
    format!("{v:?}").to_ascii_uppercase()
}

fn point(p: V3) -> String {
    let [x, y, z] = p.map(real);
    format!("{x},{y},{z}")
}

impl File {
    /// The directory line number of the new entity, which others name it
    /// by.
    fn add(&mut self, kind: u32, form: u32, dependent: bool, data: String) -> usize {
        self.items.push(Item {
            kind,
            form,
            dependent,
            data,
        });
        2 * self.items.len() - 1
    }

    fn curve(&mut self, c: &Spline) -> usize {
        if c.is_line() {
            let data = format!("{},{}", point(c.points[0]), point(c.points[1]));
            return self.add(110, 0, true, data);
        }
        let last = c.points.len() - 1;
        let mut data = format!("{last},{},0,0,0,0", c.degree);
        for k in &c.knots {
            let _ = write!(data, ",{}", real(*k));
        }
        for w in &c.weights {
            let _ = write!(data, ",{}", real(*w));
        }
        for p in &c.points {
            let _ = write!(data, ",{}", point(*p));
        }
        let (lo, hi) = (c.knots[c.degree], c.knots[c.points.len()]);
        let _ = write!(data, ",{},{},0.,0.,0.", real(lo), real(hi));
        self.add(126, 0, true, data)
    }

    fn patch(&mut self, p: &Patch) -> usize {
        let (nu, nv) = (p.points.len(), p.points.first().map_or(0, Vec::len));
        let mut data = format!(
            "{},{},{},{},0,0,0,0,0",
            nu.saturating_sub(1),
            nv.saturating_sub(1),
            p.u_degree,
            p.v_degree
        );
        for k in p.u_knots.iter().chain(&p.v_knots) {
            let _ = write!(data, ",{}", real(*k));
        }
        // The first direction runs fastest.
        let order: Vec<(usize, usize)> =
            (0..nv).flat_map(|v| (0..nu).map(move |u| (u, v))).collect();
        for &(u, v) in &order {
            let _ = write!(data, ",{}", real(p.weights[u][v]));
        }
        for &(u, v) in &order {
            let _ = write!(data, ",{}", point(p.points[u][v]));
        }
        let ends = [
            p.u_knots[p.u_degree],
            p.u_knots[nu],
            p.v_knots[p.v_degree],
            p.v_knots[nv],
        ];
        for e in ends {
            let _ = write!(data, ",{}", real(e));
        }
        self.add(128, 0, true, data)
    }

    /// A plane as a flat spline surface as large as the face on it.
    fn plane(&mut self, origin: V3, normal: V3, x: V3, holds: &[V3]) -> usize {
        let y = cross(normal, x);
        let mut lo = [f64::INFINITY; 2];
        let mut hi = [f64::NEG_INFINITY; 2];
        for p in holds {
            let d = sub(*p, origin);
            for (i, t) in [dot(d, x), dot(d, y)].into_iter().enumerate() {
                lo[i] = lo[i].min(t);
                hi[i] = hi[i].max(t);
            }
        }
        let at = |u: f64, v: f64| [0, 1, 2].map(|i| origin[i] + x[i] * u + y[i] * v);
        self.patch(&Patch {
            u_degree: 1,
            v_degree: 1,
            u_knots: vec![0.0, 0.0, 1.0, 1.0],
            v_knots: vec![0.0, 0.0, 1.0, 1.0],
            points: vec![
                vec![at(lo[0], lo[1]), at(lo[0], hi[1])],
                vec![at(hi[0], lo[1]), at(hi[0], hi[1])],
            ],
            weights: vec![vec![1.0, 1.0], vec![1.0, 1.0]],
        })
    }

    fn solid(&mut self, solid: &Solid) {
        let mut data = solid.vertices.len().to_string();
        for p in &solid.vertices {
            let _ = write!(data, ",{}", point(*p));
        }
        let vertices = self.add(502, 1, true, data);
        let curves: Vec<usize> = solid.edges.iter().map(|e| self.curve(&e.curve)).collect();
        let mut data = solid.edges.len().to_string();
        for (e, curve) in solid.edges.iter().zip(&curves) {
            let _ = write!(
                data,
                ",{curve},{vertices},{},{vertices},{}",
                e.from + 1,
                e.to + 1
            );
        }
        let edges = self.add(504, 1, true, data);
        let mut shell = solid.faces.len().to_string();
        for face in &solid.faces {
            let loops: Vec<usize> = face
                .loops
                .iter()
                .map(|ring| {
                    let mut data = ring.len().to_string();
                    for (e, forward) in ring {
                        let _ = write!(data, ",0,{edges},{},{},0", e + 1, u8::from(*forward));
                    }
                    self.add(508, 1, true, data)
                })
                .collect();
            let surface = match &face.surface {
                Surface::Plane { origin, normal, x } => {
                    let holds: Vec<V3> = face
                        .loops
                        .iter()
                        .flatten()
                        .flat_map(|(e, _)| solid.edges[*e].curve.points.iter().copied())
                        .collect();
                    self.plane(*origin, *normal, *x, &holds)
                }
                Surface::Patch(p) => self.patch(p),
            };
            let mut data = format!("{surface},{},1", loops.len());
            for l in &loops {
                let _ = write!(data, ",{l}");
            }
            let id = self.add(510, 1, true, data);
            let _ = write!(shell, ",{id},{}", u8::from(face.same_sense));
        }
        let shell = self.add(514, 1, true, shell);
        self.add(186, 0, false, format!("{shell},1,0"));
    }
}

/// `text` cut into lines of `width`, between parameters where it can be.
fn wrap(text: &str, width: usize) -> Vec<String> {
    let mut lines = vec![String::new()];
    for piece in text.split_inclusive([',', ';']) {
        let mut piece = piece;
        let fits = lines.last().is_some_and(|l| l.len() + piece.len() <= width);
        if !fits && lines.last().is_some_and(|l| !l.is_empty()) {
            lines.push(String::new());
        }
        while piece.len() > width {
            let (head, tail) = piece.split_at(width);
            if let Some(last) = lines.last_mut() {
                last.push_str(head);
            }
            lines.push(String::new());
            piece = tail;
        }
        if let Some(last) = lines.last_mut() {
            last.push_str(piece);
        }
    }
    lines
}

pub fn write(solids: &[Solid]) -> Result<Vec<u8>> {
    let mut file = File::default();
    for solid in solids {
        file.solid(solid);
    }
    let mut out = String::new();
    let _ = writeln!(out, "{:<72}S{:>7}", "Solids written by ShapeIt", 1);
    let global = "1H,,1H;,7Hshapeit,11Hshapeit.igs,7HShapeIt,7HShapeIt,32,38,6,308,15,7Hshapeit,1.,2,2HMM,1,0.01,13H000101.000000,1E-06,100000.,,,11,0,13H000101.000000;";
    let global_lines = wrap(global, 72);
    for (i, line) in global_lines.iter().enumerate() {
        let _ = writeln!(out, "{line:<72}G{:>7}", i + 1);
    }
    let mut directory = String::new();
    let mut parameters = String::new();
    let mut next = 1;
    for (i, item) in file.items.iter().enumerate() {
        let de = 2 * i + 1;
        let lines = wrap(&format!("{},{};", item.kind, item.data), 64);
        for (n, line) in lines.iter().enumerate() {
            let _ = writeln!(parameters, "{line:<64} {de:>7}P{:>7}", next + n);
        }
        let status = if item.dependent {
            "00010001"
        } else {
            "00000000"
        };
        let _ = writeln!(
            directory,
            "{:>8}{next:>8}{:>8}{:>8}{:>8}{:>8}{:>8}{:>8}{status}D{de:>7}",
            item.kind, 0, 0, 0, 0, 0, 0
        );
        let _ = writeln!(
            directory,
            "{:>8}{:>8}{:>8}{:>8}{:>8}{:>8}{:>8}{:>8}{:>8}D{:>7}",
            item.kind,
            0,
            0,
            lines.len(),
            item.form,
            "",
            "",
            "",
            0,
            de + 1
        );
        next += lines.len();
    }
    out.push_str(&directory);
    out.push_str(&parameters);
    let counts = format!(
        "S{:>7}G{:>7}D{:>7}P{:>7}",
        1,
        global_lines.len(),
        2 * file.items.len(),
        next - 1
    );
    let _ = writeln!(out, "{counts:<72}T{:>7}", 1);
    Ok(out.into_bytes())
}
