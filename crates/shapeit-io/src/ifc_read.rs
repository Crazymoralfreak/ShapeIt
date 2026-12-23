//! IFC import (plan phase 14): the shapes of a building's elements as
//! meshes, in millimetres. Triangulated and polygonal face sets, faceted
//! boundary representations, straight extrusions and mapped copies are
//! read, which is what walls, slabs, roofs, doors and furniture are
//! usually made of. Curved exact surfaces are not, and openings are not
//! cut out of their walls: both are said.

use std::collections::{BTreeMap, HashMap};

use shapeit_mesh::Soup;

use crate::{Error, MAX_TRIANGLES, Named, Result};

type V3 = [f64; 3];

#[derive(Clone, Debug, PartialEq)]
enum Value {
    Ref(usize),
    Number(f64),
    Text(String),
    Word(String),
    List(Vec<Value>),
    /// A value with its type written before it: `IFCLABEL('x')`.
    Typed(Vec<Value>),
    Nothing,
}

struct Entity {
    kind: String,
    args: Vec<Value>,
}

/// How deep lists and references may nest.
const DEPTH: usize = 40;

struct Parser<'a> {
    text: &'a [u8],
    at: usize,
}

impl Parser<'_> {
    fn space(&mut self) {
        loop {
            while self.text.get(self.at).is_some_and(u8::is_ascii_whitespace) {
                self.at += 1;
            }
            if self.text[self.at.min(self.text.len())..].starts_with(b"/*") {
                let rest = &self.text[self.at + 2..];
                let end = rest.windows(2).position(|w| w == b"*/");
                self.at = end.map_or(self.text.len(), |e| self.at + 2 + e + 2);
                continue;
            }
            return;
        }
    }

    fn peek(&mut self) -> Option<u8> {
        self.space();
        self.text.get(self.at).copied()
    }

    fn word(&mut self) -> String {
        let from = self.at;
        while self
            .text
            .get(self.at)
            .is_some_and(|c| c.is_ascii_alphanumeric() || *c == b'_')
        {
            self.at += 1;
        }
        String::from_utf8_lossy(&self.text[from..self.at]).to_ascii_uppercase()
    }

    fn string(&mut self) -> String {
        let mut raw = Vec::new();
        self.at += 1;
        while let Some(&c) = self.text.get(self.at) {
            self.at += 1;
            if c == b'\'' {
                if self.text.get(self.at) == Some(&b'\'') {
                    self.at += 1;
                } else {
                    break;
                }
            }
            raw.push(c);
        }
        decode(&String::from_utf8_lossy(&raw))
    }

    fn value(&mut self, depth: usize) -> Option<Value> {
        if depth > DEPTH {
            return None;
        }
        match self.peek()? {
            b'#' => {
                self.at += 1;
                self.word().parse().ok().map(Value::Ref)
            }
            b'\'' => Some(Value::Text(self.string())),
            b'(' => self.list(depth).map(Value::List),
            b'$' | b'*' => {
                self.at += 1;
                Some(Value::Nothing)
            }
            b'.' => {
                self.at += 1;
                let word = self.word();
                self.at += 1;
                Some(Value::Word(word))
            }
            b'"' => {
                self.at += 1;
                while self.text.get(self.at).is_some_and(|c| *c != b'"') {
                    self.at += 1;
                }
                self.at += 1;
                Some(Value::Nothing)
            }
            c if c.is_ascii_digit() || c == b'-' || c == b'+' => {
                let from = self.at;
                while self
                    .text
                    .get(self.at)
                    .is_some_and(|c| c.is_ascii_digit() || b".eE+-".contains(c))
                {
                    self.at += 1;
                }
                std::str::from_utf8(&self.text[from..self.at])
                    .ok()?
                    .parse()
                    .ok()
                    .map(Value::Number)
            }
            c if c.is_ascii_alphabetic() => {
                self.word();
                if self.peek()? == b'(' {
                    self.list(depth).map(Value::Typed)
                } else {
                    None
                }
            }
            _ => None,
        }
    }

    fn list(&mut self, depth: usize) -> Option<Vec<Value>> {
        self.at += 1;
        let mut out = Vec::new();
        loop {
            match self.peek()? {
                b')' => {
                    self.at += 1;
                    return Some(out);
                }
                b',' => self.at += 1,
                _ => out.push(self.value(depth + 1)?),
            }
        }
    }
}

/// `\X2\0414\X0\` and `\X\C4` back into letters.
fn decode(s: &str) -> String {
    let mut out = String::new();
    let mut rest = s;
    while let Some(i) = rest.find('\\') {
        out.push_str(&rest[..i]);
        rest = &rest[i..];
        if let Some(after) = rest.strip_prefix("\\X2\\") {
            let end = after.find("\\X0\\").unwrap_or(after.len());
            let hex: Vec<char> = after[..end].chars().collect();
            let units = hex
                .chunks(4)
                .filter_map(|c| u16::from_str_radix(&c.iter().collect::<String>(), 16).ok());
            out.extend(char::decode_utf16(units).map(|c| c.unwrap_or('\u{FFFD}')));
            rest = after.get(end + 4..).unwrap_or("");
        } else if let Some(after) = rest.strip_prefix("\\X\\") {
            let code = after.get(..2).and_then(|h| u8::from_str_radix(h, 16).ok());
            out.extend(code.map(char::from));
            rest = after.get(2..).unwrap_or("");
        } else if let Some(after) = rest.strip_prefix("\\\\") {
            out.push('\\');
            rest = after;
        } else {
            out.push('\\');
            rest = &rest[1..];
        }
    }
    out.push_str(rest);
    out
}

fn parse(bytes: &[u8]) -> Result<BTreeMap<usize, Entity>> {
    let data = bytes
        .windows(5)
        .position(|w| w == b"DATA;")
        .ok_or_else(|| Error::new("this is not an IFC file: it has no data section"))?;
    let mut p = Parser {
        text: bytes,
        at: data + 5,
    };
    let mut out = BTreeMap::new();
    while p.peek() == Some(b'#') {
        p.at += 1;
        let id: usize = p
            .word()
            .parse()
            .map_err(|_| Error::new("the IFC file is damaged"))?;
        let damaged = || Error::new(format!("the IFC file is damaged at #{id}"));
        if p.peek() != Some(b'=') {
            return Err(damaged());
        }
        p.at += 1;
        p.space();
        // A complex entity lists several types in brackets: skipped.
        let kind = p.word();
        if kind.is_empty() {
            while p.peek().is_some_and(|c| c != b';') {
                p.value(0).ok_or_else(damaged)?;
            }
        } else {
            if p.peek() != Some(b'(') {
                return Err(damaged());
            }
            let args = p.list(0).ok_or_else(damaged)?;
            out.insert(id, Entity { kind, args });
        }
        if p.peek() == Some(b';') {
            p.at += 1;
        }
    }
    Ok(out)
}

/// A turn and a shift: the columns are the new axes.
#[derive(Clone, Copy)]
struct Place {
    x: V3,
    y: V3,
    z: V3,
    origin: V3,
}

const HERE: Place = Place {
    x: [1.0, 0.0, 0.0],
    y: [0.0, 1.0, 0.0],
    z: [0.0, 0.0, 1.0],
    origin: [0.0; 3],
};

impl Place {
    fn turn(&self, v: V3) -> V3 {
        [0, 1, 2].map(|i| self.x[i] * v[0] + self.y[i] * v[1] + self.z[i] * v[2])
    }

    fn point(&self, p: V3) -> V3 {
        let t = self.turn(p);
        [0, 1, 2].map(|i| self.origin[i] + t[i])
    }

    /// `inner` given inside this place.
    fn then(&self, inner: &Place) -> Place {
        Place {
            x: self.turn(inner.x),
            y: self.turn(inner.y),
            z: self.turn(inner.z),
            origin: self.point(inner.origin),
        }
    }
}

fn dot(a: V3, b: V3) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn cross(a: V3, b: V3) -> V3 {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

fn unit(a: V3) -> V3 {
    let l = dot(a, a).sqrt();
    if l > 0.0 { a.map(|v| v / l) } else { a }
}

/// The normal of a polygon, by the sum over its sides.
fn newell(ring: &[V3]) -> V3 {
    let mut n = [0.0; 3];
    for i in 0..ring.len() {
        let (a, b) = (ring[i], ring[(i + 1) % ring.len()]);
        n[0] += (a[1] - b[1]) * (a[2] + b[2]);
        n[1] += (a[2] - b[2]) * (a[0] + b[0]);
        n[2] += (a[0] - b[0]) * (a[1] + b[1]);
    }
    unit(n)
}

struct Model {
    entities: BTreeMap<usize, Entity>,
    /// Millimetres in the file's unit of length.
    unit: f64,
    /// Kinds of shape that could not be read, with how often.
    unread: BTreeMap<String, usize>,
    triangles: usize,
}

impl Model {
    fn get(&self, v: &Value) -> Option<&Entity> {
        match v {
            Value::Ref(i) => self.entities.get(i),
            _ => None,
        }
    }

    fn arg(&self, e: &Entity, i: usize) -> Option<&Entity> {
        e.args.get(i).and_then(|v| self.get(v))
    }

    fn list(e: &Entity, i: usize) -> &[Value] {
        match e.args.get(i) {
            Some(Value::List(v)) => v,
            _ => &[],
        }
    }

    fn number(e: &Entity, i: usize) -> Option<f64> {
        match e.args.get(i) {
            Some(Value::Number(v)) => Some(*v),
            _ => None,
        }
    }

    fn triple(v: &[Value]) -> V3 {
        let at = |i: usize| match v.get(i) {
            Some(Value::Number(n)) => *n,
            _ => 0.0,
        };
        [at(0), at(1), at(2)]
    }

    /// An `IfcCartesianPoint` or `IfcDirection`.
    fn vector(&self, v: &Value) -> Option<V3> {
        self.get(v).map(|e| Self::triple(Self::list(e, 0)))
    }

    fn length(&self, p: V3) -> V3 {
        p.map(|v| v * self.unit)
    }

    /// An `IfcAxis2Placement3D` or `2D`.
    fn axes(&self, v: &Value) -> Place {
        let Some(e) = self.get(v) else { return HERE };
        let origin = e
            .args
            .first()
            .and_then(|v| self.vector(v))
            .map_or([0.0; 3], |p| self.length(p));
        let flat = e.kind == "IFCAXIS2PLACEMENT2D";
        let z = if flat {
            [0.0, 0.0, 1.0]
        } else {
            e.args
                .get(1)
                .and_then(|v| self.vector(v))
                .map_or([0.0, 0.0, 1.0], unit)
        };
        let across = e
            .args
            .get(if flat { 1 } else { 2 })
            .and_then(|v| self.vector(v))
            .unwrap_or([1.0, 0.0, 0.0]);
        let along = dot(across, z);
        let mut x = unit([0, 1, 2].map(|i| across[i] - z[i] * along));
        if dot(x, x) < 0.5 {
            x = unit(cross([0.0, 1.0, 0.0], z));
        }
        Place {
            x,
            y: cross(z, x),
            z,
            origin,
        }
    }

    /// An `IfcLocalPlacement`, placed within those it stands in.
    fn placement(&self, v: &Value, depth: usize) -> Place {
        let Some(e) = self.get(v) else { return HERE };
        if depth > DEPTH || e.kind != "IFCLOCALPLACEMENT" {
            return HERE;
        }
        let around = e
            .args
            .first()
            .map_or(HERE, |v| self.placement(v, depth + 1));
        around.then(&e.args.get(1).map_or(HERE, |v| self.axes(v)))
    }

    fn points(&self, list: &[Value]) -> Vec<V3> {
        list.iter()
            .filter_map(|v| self.vector(v))
            .map(|p| self.length(p))
            .collect()
    }

    /// A curve of a profile, as a ring of points in its plane.
    fn ring(&self, v: &Value) -> Vec<V3> {
        let Some(e) = self.get(v) else {
            return Vec::new();
        };
        let mut out = match e.kind.as_str() {
            "IFCPOLYLINE" | "IFCPOLYLOOP" => self.points(Self::list(e, 0)),
            "IFCINDEXEDPOLYCURVE" => {
                let Some(list) = self.arg(e, 0) else {
                    return Vec::new();
                };
                let all: Vec<V3> = Self::list(list, 0)
                    .iter()
                    .filter_map(|v| match v {
                        Value::List(c) => Some(self.length(Self::triple(c))),
                        _ => None,
                    })
                    .collect();
                // Segments name the points; an arc goes through its
                // middle one.
                let segments = Self::list(e, 1);
                if segments.is_empty() {
                    all
                } else {
                    segments
                        .iter()
                        .filter_map(|s| match s {
                            Value::Typed(a) => a.first(),
                            _ => None,
                        })
                        .filter_map(|v| match v {
                            Value::List(i) => Some(i),
                            _ => None,
                        })
                        .flatten()
                        .filter_map(|i| match i {
                            Value::Number(n) => all.get((*n as usize).checked_sub(1)?).copied(),
                            _ => None,
                        })
                        .collect()
                }
            }
            _ => Vec::new(),
        };
        out.dedup();
        if out.len() > 1 && out.first() == out.last() {
            out.pop();
        }
        out
    }

    /// The outline of a profile and its holes, in the profile's plane.
    fn profile(&mut self, v: &Value) -> Option<(Vec<V3>, Vec<Vec<V3>>)> {
        let e = self.get(v)?;
        match e.kind.as_str() {
            "IFCARBITRARYCLOSEDPROFILEDEF" => Some((self.ring(e.args.get(2)?), Vec::new())),
            "IFCARBITRARYPROFILEDEFWITHVOIDS" => {
                let outer = self.ring(e.args.get(2)?);
                let holes = Self::list(e, 3).iter().map(|h| self.ring(h)).collect();
                Some((outer, holes))
            }
            "IFCRECTANGLEPROFILEDEF" => {
                let at = e.args.get(2).map_or(HERE, |v| self.axes(v));
                let (w, h) = (
                    Self::number(e, 3)? * self.unit / 2.0,
                    Self::number(e, 4)? * self.unit / 2.0,
                );
                let ring = [[-w, -h], [w, -h], [w, h], [-w, h]]
                    .map(|[x, y]| at.point([x, y, 0.0]))
                    .to_vec();
                Some((ring, Vec::new()))
            }
            "IFCCIRCLEPROFILEDEF" => {
                let at = e.args.get(2).map_or(HERE, |v| self.axes(v));
                let r = Self::number(e, 3)? * self.unit;
                let ring = (0..48)
                    .map(|i| {
                        let a = f64::from(i) / 48.0 * std::f64::consts::TAU;
                        at.point([r * a.cos(), r * a.sin(), 0.0])
                    })
                    .collect();
                Some((ring, Vec::new()))
            }
            other => {
                let other = other.to_owned();
                *self.unread.entry(other).or_default() += 1;
                None
            }
        }
    }

    /// Adds a flat face with holes to `soup`.
    fn face(&mut self, soup: &mut Soup, outer: &[V3], holes: &[Vec<V3>]) {
        if outer.len() < 3 {
            return;
        }
        let normal = newell(outer);
        let mut ring = outer.to_vec();
        // Each hole is joined to the outline by a cut there and back, at
        // the closest pair of corners.
        for hole in holes.iter().filter(|h| h.len() >= 3) {
            let mut hole = hole.clone();
            if dot(newell(&hole), normal) > 0.0 {
                hole.reverse();
            }
            let far = |a: V3, b: V3| {
                let d = [0, 1, 2].map(|i| a[i] - b[i]);
                dot(d, d)
            };
            let Some((i, j)) = (0..ring.len())
                .flat_map(|i| (0..hole.len()).map(move |j| (i, j)))
                .min_by(|a, b| far(ring[a.0], hole[a.1]).total_cmp(&far(ring[b.0], hole[b.1])))
            else {
                continue;
            };
            let mut joined = ring[..=i].to_vec();
            joined.extend(hole[j..].iter().chain(&hole[..=j]));
            joined.extend_from_slice(&ring[i..]);
            ring = joined;
        }
        let base = soup.points.len() as u32;
        let cut = shapeit_mesh::repair::ear_clip(&ring, normal)
            .unwrap_or_else(|| (1..ring.len() - 1).map(|i| [0, i, i + 1]).collect());
        self.triangles += cut.len();
        soup.points.extend(&ring);
        soup.triangles
            .extend(cut.iter().map(|t| t.map(|v| base + v as u32)));
    }

    /// A profile pushed `depth` along `way`.
    fn extrusion(&mut self, soup: &mut Soup, e: &Entity) -> Option<()> {
        let swept = e.args.first()?.clone();
        let at = e.args.get(1).map_or(HERE, |v| self.axes(v));
        let way = e.args.get(2).and_then(|v| self.vector(v)).map(unit)?;
        let depth = Self::number(e, 3)? * self.unit;
        let (mut outer, mut holes) = self.profile(&swept)?;
        // Counter-clockwise seen from where it goes, holes the other way.
        let turn = |ring: &mut Vec<V3>, want: f64| {
            if dot(newell(ring), way) * want < 0.0 {
                ring.reverse();
            }
        };
        turn(&mut outer, 1.0);
        for h in &mut holes {
            turn(h, -1.0);
        }
        let low = |ring: &[V3]| ring.iter().map(|p| at.point(*p)).collect::<Vec<_>>();
        let high = |ring: &[V3]| {
            ring.iter()
                .map(|p| at.point([0, 1, 2].map(|i| p[i] + way[i] * depth)))
                .collect::<Vec<_>>()
        };
        let mut bottom = low(&outer);
        bottom.reverse();
        let under: Vec<Vec<V3>> = holes
            .iter()
            .map(|h| low(h).into_iter().rev().collect())
            .collect();
        self.face(soup, &bottom, &under);
        let over: Vec<Vec<V3>> = holes.iter().map(|h| high(h)).collect();
        self.face(soup, &high(&outer), &over);
        for ring in std::iter::once(&outer).chain(&holes) {
            let (a, b) = (low(ring), high(ring));
            for i in 0..ring.len() {
                let j = (i + 1) % ring.len();
                self.face(soup, &[a[i], a[j], b[j], b[i]], &[]);
            }
        }
        Some(())
    }

    fn shell(&mut self, soup: &mut Soup, v: &Value) {
        let Some(shell) = self.get(v) else { return };
        let faces: Vec<Value> = Self::list(shell, 0).to_vec();
        for face in &faces {
            let Some(face) = self.get(face) else { continue };
            let mut outer = Vec::new();
            let mut holes = Vec::new();
            for bound in Self::list(face, 0) {
                let Some(bound) = self.get(bound) else {
                    continue;
                };
                let mut ring = bound.args.first().map(|v| self.ring(v)).unwrap_or_default();
                if bound.args.get(1) == Some(&Value::Word("F".into())) {
                    ring.reverse();
                }
                if bound.kind == "IFCFACEOUTERBOUND" || outer.is_empty() {
                    if !outer.is_empty() {
                        holes.push(std::mem::take(&mut outer));
                    }
                    outer = ring;
                } else {
                    holes.push(ring);
                }
            }
            self.face(soup, &outer, &holes);
        }
    }

    /// One item of a representation, in the element's own coordinates.
    fn item(&mut self, soup: &mut Soup, v: &Value, depth: usize) {
        if depth > 8 || self.triangles > MAX_TRIANGLES {
            return;
        }
        let Value::Ref(id) = v else { return };
        let Some(e) = self.entities.remove(id) else {
            return;
        };
        match e.kind.as_str() {
            "IFCTRIANGULATEDFACESET" => self.triangle_set(soup, &e),
            "IFCPOLYGONALFACESET" => self.polygon_set(soup, &e),
            "IFCFACETEDBREP" => {
                if let Some(shell) = e.args.first() {
                    self.shell(soup, shell);
                }
            }
            "IFCFACEBASEDSURFACEMODEL" | "IFCSHELLBASEDSURFACEMODEL" => {
                for shell in Self::list(&e, 0) {
                    self.shell(soup, shell);
                }
            }
            "IFCEXTRUDEDAREASOLID" => {
                self.extrusion(soup, &e);
            }
            // The solid before it was cut: the cut is left out.
            "IFCBOOLEANCLIPPINGRESULT" | "IFCBOOLEANRESULT" => {
                *self.unread.entry(e.kind.clone()).or_default() += 1;
                if let Some(first) = e.args.get(1) {
                    self.item(soup, first, depth + 1);
                }
            }
            "IFCMAPPEDITEM" => self.mapped(soup, &e, depth),
            other => *self.unread.entry(other.to_owned()).or_default() += 1,
        }
        // Another element may show the same item.
        self.entities.insert(*id, e);
    }

    fn mapped(&mut self, soup: &mut Soup, e: &Entity, depth: usize) {
        let Some(map) = self.arg(e, 0) else { return };
        let origin = map.args.first().map_or(HERE, |v| self.axes(v));
        let items: Vec<Value> = self
            .arg(map, 1)
            .map(|rep| Self::list(rep, 3).to_vec())
            .unwrap_or_default();
        let target = self.arg(e, 1).map_or(HERE, |t| {
            let axis =
                |i: usize, or: V3| t.args.get(i).and_then(|v| self.vector(v)).map_or(or, unit);
            let x = axis(0, HERE.x);
            let y = axis(1, HERE.y);
            let z = axis(4, cross(x, y));
            let scale = Self::number(t, 3).unwrap_or(1.0);
            let shift = t
                .args
                .get(2)
                .and_then(|v| self.vector(v))
                .map_or([0.0; 3], |p| self.length(p));
            Place {
                x: x.map(|v| v * scale),
                y: y.map(|v| v * scale),
                z: z.map(|v| v * scale),
                origin: shift,
            }
        });
        let place = target.then(&origin);
        let from = soup.points.len();
        for item in &items {
            self.item(soup, item, depth + 1);
        }
        for p in &mut soup.points[from..] {
            *p = place.point(*p);
        }
    }

    fn corners_of(&self, set: &Entity) -> Vec<V3> {
        self.arg(set, 0)
            .map(|list| {
                Self::list(list, 0)
                    .iter()
                    .filter_map(|v| match v {
                        Value::List(c) => Some(self.length(Self::triple(c))),
                        _ => None,
                    })
                    .collect()
            })
            .unwrap_or_default()
    }

    fn triangle_set(&mut self, soup: &mut Soup, e: &Entity) {
        let points = self.corners_of(e);
        // An optional list may sit between the indices and the points.
        let through: Vec<usize> = Self::list(e, 4)
            .iter()
            .filter_map(|v| match v {
                Value::Number(n) => Some(*n as usize),
                _ => None,
            })
            .collect();
        let base = soup.points.len() as u32;
        let count = points.len();
        soup.points.extend(points);
        for t in Self::list(e, 3) {
            let Value::List(t) = t else { continue };
            let at = |i: usize| match t.get(i) {
                Some(Value::Number(n)) => {
                    let mut k = (*n as usize).checked_sub(1)?;
                    if !through.is_empty() {
                        k = through.get(k)?.checked_sub(1)?;
                    }
                    (k < count).then_some(base + k as u32)
                }
                _ => None,
            };
            if let (Some(a), Some(b), Some(c)) = (at(0), at(1), at(2)) {
                soup.triangles.push([a, b, c]);
                self.triangles += 1;
            }
        }
    }

    fn polygon_set(&mut self, soup: &mut Soup, e: &Entity) {
        let points = self.corners_of(e);
        let ring = |v: &Value| -> Vec<V3> {
            let Value::List(v) = v else { return Vec::new() };
            v.iter()
                .filter_map(|i| match i {
                    Value::Number(n) => points.get((*n as usize).checked_sub(1)?).copied(),
                    _ => None,
                })
                .collect()
        };
        let faces: Vec<(Vec<V3>, Vec<Vec<V3>>)> = Self::list(e, 2)
            .iter()
            .filter_map(|f| self.get(f))
            .map(|f| {
                let outer = f.args.first().map(&ring).unwrap_or_default();
                let holes = Self::list(f, 1).iter().map(&ring).collect();
                (outer, holes)
            })
            .collect();
        for (outer, holes) in faces {
            self.face(soup, &outer, &holes);
        }
    }

    /// The shapes of the element whose representation is `definition`.
    fn shape(&mut self, definition: &Value) -> Soup {
        let mut soup = Soup::default();
        let representations: Vec<Value> = self
            .get(definition)
            .map(|d| Self::list(d, 2).to_vec())
            .unwrap_or_default();
        let mut chosen: Vec<(bool, Vec<Value>)> = representations
            .iter()
            .filter_map(|r| self.get(r))
            .map(|r| {
                let body = matches!(r.args.get(1), Some(Value::Text(t)) if t == "Body");
                (body, Self::list(r, 3).to_vec())
            })
            .collect();
        // Axes and footprints are beside the body; without one, all count.
        if chosen.iter().any(|(body, _)| *body) {
            chosen.retain(|(body, _)| *body);
        }
        for (_, items) in chosen {
            for item in &items {
                self.item(&mut soup, item, 0);
            }
        }
        soup
    }

    /// Millimetres in the unit the file measures lengths in.
    fn units(entities: &BTreeMap<usize, Entity>) -> f64 {
        let word = |e: &Entity, i: usize| match e.args.get(i) {
            Some(Value::Word(w)) => w.clone(),
            Some(Value::Text(t)) => t.to_ascii_uppercase(),
            _ => String::new(),
        };
        // A conversion unit (feet) is defined over an SI one: it wins.
        for e in entities.values() {
            if e.kind == "IFCCONVERSIONBASEDUNIT" && word(e, 1) == "LENGTHUNIT" {
                match word(e, 2).as_str() {
                    "FOOT" => return 304.8,
                    "INCH" => return 25.4,
                    _ => {}
                }
            }
        }
        entities
            .values()
            .find(|e| e.kind == "IFCSIUNIT" && word(e, 1) == "LENGTHUNIT")
            .map_or(1000.0, |e| match word(e, 2).as_str() {
                "MILLI" => 1.0,
                "CENTI" => 10.0,
                "DECI" => 100.0,
                _ => 1000.0,
            })
    }
}

/// What a file held: a mesh per element, and what was left out.
pub fn read(bytes: &[u8]) -> Result<(Vec<Named>, Vec<String>)> {
    let entities = parse(bytes)?;
    let unit = Model::units(&entities);
    // Every product has its placement sixth and its shape seventh.
    let elements: Vec<(String, String, Value, Value)> = entities
        .values()
        .filter(|e| !matches!(e.kind.as_str(), "IFCOPENINGELEMENT" | "IFCSPACE"))
        .filter_map(|e| {
            let shape = e.args.get(6)?;
            let definition = match shape {
                Value::Ref(i) => entities.get(i)?,
                _ => return None,
            };
            (definition.kind == "IFCPRODUCTDEFINITIONSHAPE").then(|| {
                let name = match e.args.get(2) {
                    Some(Value::Text(t)) => t.clone(),
                    _ => String::new(),
                };
                let kind = e.kind.trim_start_matches("IFC").to_ascii_lowercase();
                (name, kind, e.args[5].clone(), shape.clone())
            })
        })
        .collect();
    let openings = entities
        .values()
        .filter(|e| e.kind == "IFCOPENINGELEMENT")
        .count();
    let mut model = Model {
        entities,
        unit,
        unread: BTreeMap::new(),
        triangles: 0,
    };
    let mut names: HashMap<String, usize> = HashMap::new();
    let mut out = Vec::new();
    for (name, kind, placement, definition) in elements {
        let place = model.placement(&placement, 0);
        let mut soup = model.shape(&definition);
        if model.triangles > MAX_TRIANGLES {
            return Err(Error::too_large(model.triangles));
        }
        if soup.triangles.is_empty() {
            continue;
        }
        for p in &mut soup.points {
            *p = place.point(*p);
        }
        let name = if name.is_empty() { kind } else { name };
        let n = names.entry(name.clone()).or_default();
        *n += 1;
        let name = if *n > 1 { format!("{name} {n}") } else { name };
        out.push(Named { name, soup });
    }
    let mut left: Vec<String> = model
        .unread
        .iter()
        .map(|(kind, n)| format!("{kind} × {n}"))
        .collect();
    if openings > 0 {
        left.push(format!("IFCOPENINGELEMENT × {openings} (not cut out)"));
    }
    if out.is_empty() {
        let what = if left.is_empty() {
            "the IFC file holds no shapes".to_owned()
        } else {
            format!("no shape of the IFC file can be read: {}", left.join(", "))
        };
        return Err(Error::new(what));
    }
    Ok((out, left))
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;
    use crate::ifc;

    fn extent(soup: &Soup) -> [f64; 3] {
        [0, 1, 2].map(|i| {
            let all = soup.points.iter().map(|p| p[i]);
            all.clone().fold(f64::NEG_INFINITY, f64::max) - all.fold(f64::INFINITY, f64::min)
        })
    }

    #[test]
    fn what_is_written_is_read_back() {
        let file = ifc::write(&ifc::Building {
            name: "Дом".into(),
            storeys: vec![ifc::Storey {
                name: "1".into(),
                elevation: 0.0,
            }],
            elements: vec![ifc::Element {
                class: ifc::Class::Wall,
                name: "Стена".into(),
                storey: 0,
                points: vec![[0.0, 0.0, 0.0], [1000.0, 0.0, 0.0], [0.0, 500.0, 0.0]],
                triangles: vec![[0, 1, 2]],
                opening: None,
            }],
        });
        let (parts, left) = read(file.as_bytes()).unwrap();
        assert!(left.is_empty(), "{left:?}");
        assert_eq!(parts[0].name, "Стена");
        assert_eq!(parts[0].soup.triangles, [[0, 1, 2]]);
        assert_eq!(extent(&parts[0].soup), [1000.0, 500.0, 0.0]);
    }

    /// A wall in metres: a rectangle 4 × 0.2 pushed 3 up, standing turned
    /// a quarter turn at (1, 2, 0).
    const WALL: &str = "ISO-10303-21;\nHEADER;\nENDSEC;\nDATA;\n\
#1=IFCSIUNIT(*,.LENGTHUNIT.,$,.METRE.);\n\
#2=IFCCARTESIANPOINT((1.,2.,0.));\n\
#3=IFCDIRECTION((0.,0.,1.));\n\
#4=IFCDIRECTION((0.,1.,0.));\n\
#5=IFCAXIS2PLACEMENT3D(#2,#3,#4);\n\
#6=IFCLOCALPLACEMENT($,#5);\n\
#7=IFCRECTANGLEPROFILEDEF(.AREA.,$,$,4.,0.2);\n\
#8=IFCEXTRUDEDAREASOLID(#7,$,#3,3.);\n\
#9=IFCSHAPEREPRESENTATION($,'Body','SweptSolid',(#8));\n\
#10=IFCPRODUCTDEFINITIONSHAPE($,$,(#9));\n\
#11=IFCWALL('a',$,'W',$,$,#6,#10,$);\n\
ENDSEC;\nEND-ISO-10303-21;\n";

    #[test]
    fn an_extruded_wall_stands_where_it_is_placed_in_millimetres() {
        let (parts, _) = read(WALL.as_bytes()).unwrap();
        let soup = &parts[0].soup;
        let size = extent(soup);
        assert!((size[0] - 200.0).abs() < 1e-6, "{size:?}");
        assert!((size[1] - 4000.0).abs() < 1e-6, "{size:?}");
        assert!((size[2] - 3000.0).abs() < 1e-6, "{size:?}");
        // Twelve triangles of a box facing out: its volume comes out.
        assert_eq!(soup.triangles.len(), 12);
        let volume: f64 = soup
            .triangles
            .iter()
            .map(|t| {
                let [a, b, c] = t.map(|i| soup.points[i as usize]);
                dot(a, cross(b, c)) / 6.0
            })
            .sum();
        assert!((volume - 200.0 * 4000.0 * 3000.0).abs() < 1.0, "{volume}");
    }

    #[test]
    fn a_damaged_file_is_refused_in_words() {
        assert!(read(b"hello").is_err());
        assert!(read(b"DATA;\n#1=IFCWALL((((").is_err());
        assert!(read(b"DATA;\nENDSEC;").is_err());
    }
}
