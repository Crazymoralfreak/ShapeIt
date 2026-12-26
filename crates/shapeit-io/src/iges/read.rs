//! IGES in: a boundary representation as it stands, or trimmed surfaces
//! sewn into solids by the edges they share.

use std::collections::{BTreeMap, HashMap, HashSet};

use super::brep::{Edge, Face, Patch, Solid, Spline, Surface, V3, add, dot, square_to, sub, unit};
use crate::{Error, Result};

/// How far apart, in mm, two ends may be and still be one vertex.
const SEW: f64 = 1e-3;
/// The most entities a file may hold.
const MOST: usize = 2_000_000;

struct Item {
    kind: u32,
    matrix: usize,
    params: Vec<String>,
}

struct Iges {
    items: BTreeMap<usize, Item>,
    /// Millimetres in the file's unit.
    unit: f64,
}

/// The parameters of a record, with strings kept whole.
fn split(text: &str, delimiter: char, end: char) -> Vec<String> {
    let mut out = vec![String::new()];
    let mut chars = text.chars();
    while let Some(c) = chars.next() {
        let Some(last) = out.last_mut() else { break };
        if c == 'H' && !last.is_empty() && last.trim().chars().all(|d| d.is_ascii_digit()) {
            let n: usize = last.trim().parse().unwrap_or(0);
            last.clear();
            last.extend(chars.by_ref().take(n));
        } else if c == delimiter {
            out.push(String::new());
        } else if c == end {
            break;
        } else {
            last.push(c);
        }
    }
    out
}

impl Iges {
    fn parse(bytes: &[u8]) -> Result<Self> {
        let damaged = || Error::new("the IGES file is damaged");
        let mut global = String::new();
        let mut directory: Vec<String> = Vec::new();
        let mut parameters: HashMap<usize, String> = HashMap::new();
        for line in bytes.split(|b| *b == b'\n') {
            let line = String::from_utf8_lossy(line);
            let line = line.trim_end_matches('\r');
            if line.len() < 73 || !line.is_ascii() {
                continue;
            }
            match &line[72..73] {
                "G" => global.push_str(&line[..72]),
                "D" => directory.push(line[..72].to_owned()),
                "P" => {
                    let owner: usize = line[64..72].trim().parse().map_err(|_| damaged())?;
                    parameters.entry(owner).or_default().push_str(&line[..64]);
                }
                _ => {}
            }
            if directory.len() > 2 * MOST {
                return Err(Error::new("the IGES file is too large to open"));
            }
        }
        if directory.is_empty() {
            return Err(Error::new("this is not an IGES file"));
        }
        // The delimiters are named first, `1H,,1H;,`, or left as usual.
        let delimiter = global.strip_prefix("1H").and_then(|r| r.chars().next());
        let delimiter = delimiter.unwrap_or(',');
        let end = global
            .get(4..7)
            .and_then(|s| s.strip_prefix("1H"))
            .and_then(|r| r.chars().next())
            .unwrap_or(';');
        // The delimiters themselves are not parameters to split at.
        let rest = global
            .find(&format!("1H{end}{delimiter}"))
            .map_or(global.as_str(), |i| &global[i + 3 + 1..]);
        let fields = split(rest, delimiter, end);
        // Parameter 14 of the section, the twelfth after the delimiters.
        let unit = match fields.get(11).map(|s| s.trim()) {
            Some("1") => 25.4,
            Some("4") => 304.8,
            Some("6") => 1000.0,
            Some("10") => 10.0,
            _ => 1.0,
        };
        let field = |line: &str, i: usize| -> usize {
            line.get(i * 8..i * 8 + 8)
                .and_then(|s| s.trim().parse().ok())
                .unwrap_or(0)
        };
        let mut items = BTreeMap::new();
        for (i, pair) in directory.chunks(2).enumerate() {
            let de = 2 * i + 1;
            let first = &pair[0];
            let Some(text) = parameters.get(&de) else {
                continue;
            };
            let mut params = split(text, delimiter, end);
            if params.is_empty() {
                continue;
            }
            params.remove(0);
            items.insert(
                de,
                Item {
                    kind: field(first, 0) as u32,
                    matrix: field(first, 6),
                    params,
                },
            );
        }
        Ok(Iges { items, unit })
    }

    fn item(&self, de: usize) -> Result<&Item> {
        self.items
            .get(&de)
            .ok_or_else(|| Error::new("a reference of the IGES file leads nowhere"))
    }

    fn real(item: &Item, i: usize) -> f64 {
        item.params
            .get(i)
            .and_then(|s| s.trim().replace(['D', 'd'], "E").parse().ok())
            .filter(|v: &f64| v.is_finite())
            .unwrap_or(0.0)
    }

    fn index(item: &Item, i: usize) -> usize {
        item.params
            .get(i)
            .and_then(|s| s.trim().parse::<i64>().ok())
            .map_or(0, |v| v.unsigned_abs() as usize)
    }

    fn count(item: &Item, i: usize) -> Result<usize> {
        let n = Self::index(item, i);
        if n > item.params.len() {
            return Err(Error::new("the IGES file is damaged: a count is too large"));
        }
        Ok(n)
    }

    fn triple(item: &Item, i: usize) -> V3 {
        [0, 1, 2].map(|k| Self::real(item, i + k))
    }

    /// `p` as entity `item` places it, in millimetres.
    fn place(&self, item: &Item, p: V3) -> V3 {
        let mut p = p;
        let mut matrix = item.matrix;
        for _ in 0..16 {
            let Some(m) = self.items.get(&matrix).filter(|m| m.kind == 124) else {
                break;
            };
            p = [0, 1, 2].map(|r| {
                let at = |c: usize| Self::real(m, r * 4 + c);
                at(0) * p[0] + at(1) * p[1] + at(2) * p[2] + at(3)
            });
            matrix = m.matrix;
        }
        p.map(|v| v * self.unit)
    }

    /// The curves at `de`, more than one for a composite.
    fn curves(&self, de: usize, depth: usize) -> Result<Vec<Spline>> {
        let e = self.item(de)?;
        match e.kind {
            110 => Ok(vec![Spline::line(
                self.place(e, Self::triple(e, 0)),
                self.place(e, Self::triple(e, 3)),
            )]),
            100 => {
                let z = Self::real(e, 0);
                let at = |i: usize| [Self::real(e, i), Self::real(e, i + 1)];
                let (c, a, b) = (at(1), at(3), at(5));
                let angle = |p: [f64; 2]| (p[1] - c[1]).atan2(p[0] - c[0]);
                let from = angle(a);
                let mut to = angle(b);
                while to <= from + 1e-9 {
                    to += std::f64::consts::TAU;
                }
                let radius = (a[0] - c[0]).hypot(a[1] - c[1]);
                let mut arc = Spline::arc(
                    [c[0], c[1], z],
                    [1.0, 0.0, 0.0],
                    [0.0, 1.0, 0.0],
                    radius,
                    from,
                    to,
                );
                // A placement keeps the weights: only the points move.
                for p in &mut arc.points {
                    *p = self.place(e, *p);
                }
                Ok(vec![arc])
            }
            126 => {
                let k = Self::count(e, 0)?;
                let degree = Self::count(e, 1)?;
                let points = k + 1;
                let knots = points + degree + 1;
                let weights_at = 6 + knots;
                let points_at = weights_at + points;
                if degree == 0 || points_at + 3 * points > e.params.len() {
                    return Err(Error::new("the IGES file has a damaged curve"));
                }
                let mut s = Spline {
                    degree,
                    knots: (0..knots).map(|i| Self::real(e, 6 + i)).collect(),
                    weights: (0..points).map(|i| Self::real(e, weights_at + i)).collect(),
                    points: (0..points)
                        .map(|i| self.place(e, Self::triple(e, points_at + 3 * i)))
                        .collect(),
                };
                for w in &mut s.weights {
                    if *w <= 0.0 {
                        *w = 1.0;
                    }
                }
                Ok(vec![s])
            }
            102 if depth < 4 => {
                let mut out = Vec::new();
                for i in 0..Self::count(e, 0)? {
                    out.extend(self.curves(Self::index(e, 1 + i), depth + 1)?);
                }
                Ok(out)
            }
            other => Err(Error::new(format!(
                "a curve of IGES type {other} is not read"
            ))),
        }
    }

    fn surface(&self, de: usize) -> Result<Surface> {
        let e = self.item(de)?;
        match e.kind {
            128 => {
                let (k1, k2) = (Self::count(e, 0)?, Self::count(e, 1)?);
                let (m1, m2) = (Self::count(e, 2)?, Self::count(e, 3)?);
                let (nu, nv) = (k1 + 1, k2 + 1);
                let (ku, kv) = (nu + m1 + 1, nv + m2 + 1);
                let weights_at = 9 + ku + kv;
                let points_at = weights_at + nu * nv;
                if m1 == 0 || m2 == 0 || points_at + 3 * nu * nv > e.params.len() {
                    return Err(Error::new("the IGES file has a damaged surface"));
                }
                let weight = |u: usize, v: usize| {
                    let w = Self::real(e, weights_at + v * nu + u);
                    if w > 0.0 { w } else { 1.0 }
                };
                Ok(Surface::Patch(Patch {
                    u_degree: m1,
                    v_degree: m2,
                    u_knots: (0..ku).map(|i| Self::real(e, 9 + i)).collect(),
                    v_knots: (0..kv).map(|i| Self::real(e, 9 + ku + i)).collect(),
                    points: (0..nu)
                        .map(|u| {
                            (0..nv)
                                .map(|v| {
                                    let at = points_at + 3 * (v * nu + u);
                                    self.place(e, Self::triple(e, at))
                                })
                                .collect()
                        })
                        .collect(),
                    weights: (0..nu)
                        .map(|u| (0..nv).map(|v| weight(u, v)).collect())
                        .collect(),
                }))
            }
            120 => {
                let axis = self.item(Self::index(e, 0))?;
                let a = self.place(axis, Self::triple(axis, 0));
                let b = self.place(axis, Self::triple(axis, 3));
                let profile = self
                    .curves(Self::index(e, 1), 0)?
                    .into_iter()
                    .next()
                    .ok_or_else(|| Error::new("the IGES file has an empty surface"))?;
                Ok(Surface::Patch(Patch::revolve(&profile, a, sub(b, a))))
            }
            108 => {
                let n = [0, 1, 2].map(|i| Self::real(e, i));
                let d = Self::real(e, 3);
                let along = dot(n, n);
                if along <= 0.0 {
                    return Err(Error::new("the IGES file has a damaged plane"));
                }
                let origin = self.place(e, n.map(|v| v * d / along));
                let tip = self.place(e, add(n.map(|v| v * d / along), unit(n)));
                let normal = unit(sub(tip, origin));
                Ok(Surface::Plane {
                    origin,
                    normal,
                    x: square_to(normal),
                })
            }
            190 => {
                let at = self.item(Self::index(e, 0))?;
                let way = self.item(Self::index(e, 1))?;
                let origin = self.place(at, Self::triple(at, 0));
                let normal = unit(Self::triple(way, 0));
                Ok(Surface::Plane {
                    origin,
                    normal,
                    x: square_to(normal),
                })
            }
            other => Err(Error::new(format!(
                "a surface of IGES type {other} is not read"
            ))),
        }
    }

    /// A solid of a boundary representation (entity 186).
    fn brep(&self, shell: usize) -> Result<Solid> {
        let shell = self.item(shell)?;
        let mut solid = Solid::default();
        // Vertex and edge lists, by where they stand and the place in them.
        let mut vertices: HashMap<(usize, usize), usize> = HashMap::new();
        let mut edges: HashMap<(usize, usize), usize> = HashMap::new();
        for f in 0..Self::count(shell, 0)? {
            let face = self.item(Self::index(shell, 1 + 2 * f))?;
            let same_sense = Self::index(shell, 2 + 2 * f) != 0;
            let mut loops = Vec::new();
            for l in 0..Self::count(face, 1)? {
                let ring = self.item(Self::index(face, 3 + l))?;
                let mut out = Vec::new();
                let mut at = 1;
                for _ in 0..Self::count(ring, 0)? {
                    let kind = Self::index(ring, at);
                    let list = Self::index(ring, at + 1);
                    let place = Self::index(ring, at + 2);
                    let forward = Self::index(ring, at + 3) != 0;
                    at += 5 + 2 * Self::count(ring, at + 4)?;
                    // A loop may name a lone vertex, the tip of a cone.
                    if kind != 0 {
                        continue;
                    }
                    let edge = match edges.get(&(list, place)) {
                        Some(e) => *e,
                        None => {
                            let e = self.item(list)?;
                            let row = place
                                .checked_sub(1)
                                .filter(|r| *r < Self::index(e, 0))
                                .ok_or_else(|| Error::new("the IGES file names a missing edge"))?;
                            let base = 1 + 5 * row;
                            let mut vertex = |list: usize, place: usize| -> Result<usize> {
                                if let Some(v) = vertices.get(&(list, place)) {
                                    return Ok(*v);
                                }
                                let l = self.item(list)?;
                                let row = place
                                    .checked_sub(1)
                                    .filter(|r| *r < Self::index(l, 0))
                                    .ok_or_else(|| {
                                    Error::new("the IGES file names a missing vertex")
                                })?;
                                let p = self.place(l, Self::triple(l, 1 + 3 * row));
                                solid.vertices.push(p);
                                vertices.insert((list, place), solid.vertices.len() - 1);
                                Ok(solid.vertices.len() - 1)
                            };
                            let from = vertex(Self::index(e, base + 1), Self::index(e, base + 2))?;
                            let to = vertex(Self::index(e, base + 3), Self::index(e, base + 4))?;
                            let curve = self
                                .curves(Self::index(e, base), 0)?
                                .into_iter()
                                .next()
                                .ok_or_else(|| Error::new("the IGES file has an empty edge"))?;
                            solid.edges.push(Edge { from, to, curve });
                            edges.insert((list, place), solid.edges.len() - 1);
                            solid.edges.len() - 1
                        }
                    };
                    out.push((edge, forward));
                }
                loops.push(out);
            }
            solid.faces.push(Face {
                surface: self.surface(Self::index(face, 0))?,
                same_sense,
                loops,
            });
        }
        Ok(solid)
    }

    /// The boundaries of a trimmed surface (entity 144): the outline and
    /// then the holes, each as curves in order.
    fn trimmed(&self, item: &Item) -> Result<(Surface, Vec<Vec<Spline>>)> {
        let surface = self.surface(Self::index(item, 0))?;
        let holes = Self::count(item, 2)?;
        let mut rings = Vec::new();
        if Self::index(item, 1) != 0 {
            rings.push(Self::index(item, 3));
        }
        rings.extend((0..holes).map(|i| Self::index(item, 4 + i)));
        let mut out = Vec::new();
        for ring in rings {
            let on = self.item(ring)?;
            // A curve on a surface: its fourth parameter is the curve in
            // space.
            let curve = if on.kind == 142 {
                Self::index(on, 3)
            } else {
                ring
            };
            out.push(self.curves(curve, 0)?);
        }
        if out.is_empty() {
            return Err(Error::new(
                "a trimmed surface without a boundary is not read",
            ));
        }
        Ok((surface, out))
    }
}

/// Faces with their own edges made into solids: ends that meet are one
/// vertex, curves with the same ends and middle one edge, and each piece
/// of faces joined by edges one solid.
fn sew(faces: Vec<(Surface, Vec<Vec<Spline>>)>) -> (Vec<Solid>, usize) {
    let mut vertices: Vec<V3> = Vec::new();
    let mut at: HashMap<[i64; 3], Vec<usize>> = HashMap::new();
    let mut vertex = |p: V3, vertices: &mut Vec<V3>| -> usize {
        let cell = p.map(|v| (v / SEW).floor() as i64);
        for dx in -1..=1 {
            for dy in -1..=1 {
                for dz in -1..=1 {
                    let near = [cell[0] + dx, cell[1] + dy, cell[2] + dz];
                    for &i in at.get(&near).into_iter().flatten() {
                        let d = sub(vertices[i], p);
                        if dot(d, d) <= SEW * SEW {
                            return i;
                        }
                    }
                }
            }
        }
        vertices.push(p);
        at.entry(cell).or_default().push(vertices.len() - 1);
        vertices.len() - 1
    };
    let mut edges: Vec<Edge> = Vec::new();
    let mut between: HashMap<(usize, usize), Vec<usize>> = HashMap::new();
    let mut built: Vec<Face> = Vec::new();
    for (surface, rings) in faces {
        let mut loops = Vec::new();
        for ring in rings {
            let mut out = Vec::new();
            for curve in ring {
                let from = vertex(curve.at(0.0), &mut vertices);
                let to = vertex(curve.at(1.0), &mut vertices);
                let middle = curve.at(0.5);
                let pair = (from.min(to), from.max(to));
                let same = between
                    .get(&pair)
                    .into_iter()
                    .flatten()
                    .copied()
                    .find(|&e| {
                        let d = sub(edges[e].curve.at(0.5), middle);
                        dot(d, d) <= (10.0 * SEW) * (10.0 * SEW)
                    });
                match same {
                    Some(e) => out.push((e, edges[e].from == from)),
                    None => {
                        // A curve too short to have a middle of its own is
                        // the point of a cone or sphere.
                        let d = sub(curve.at(0.0), middle);
                        if from == to && dot(d, d) <= SEW * SEW {
                            continue;
                        }
                        edges.push(Edge { from, to, curve });
                        between.entry(pair).or_default().push(edges.len() - 1);
                        out.push((edges.len() - 1, true));
                    }
                }
            }
            loops.push(out);
        }
        built.push(Face {
            surface,
            same_sense: true,
            loops,
        });
    }
    // Which faces use each edge, and which way.
    let mut users: Vec<Vec<usize>> = vec![Vec::new(); edges.len()];
    for (f, face) in built.iter().enumerate() {
        for (e, _) in face.loops.iter().flatten() {
            users[*e].push(f);
        }
    }
    let way = |face: &Face, edge: usize| {
        face.loops
            .iter()
            .flatten()
            .find(|u| u.0 == edge)
            .map(|u| u.1)
    };
    let mut seen = vec![false; built.len()];
    let mut solids = Vec::new();
    let mut open = 0;
    for first in 0..built.len() {
        if seen[first] {
            continue;
        }
        seen[first] = true;
        let mut piece = vec![first];
        let mut next = 0;
        let mut closed = true;
        while next < piece.len() {
            let f = piece[next];
            next += 1;
            let used: Vec<usize> = built[f].loops.iter().flatten().map(|u| u.0).collect();
            for e in used {
                closed &= users[e].len() == 2;
                for &g in &users[e] {
                    if g == f || seen[g] {
                        continue;
                    }
                    // Neighbours run their shared edge opposite ways.
                    if way(&built[f], e) == way(&built[g], e) {
                        let face = &mut built[g];
                        face.same_sense = !face.same_sense;
                        for ring in &mut face.loops {
                            ring.reverse();
                            for u in ring {
                                u.1 = !u.1;
                            }
                        }
                    }
                    seen[g] = true;
                    piece.push(g);
                }
            }
        }
        if !closed {
            open += piece.len();
            continue;
        }
        let mut solid = Solid::default();
        let mut point_of: HashMap<usize, usize> = HashMap::new();
        let mut edge_of: HashMap<usize, usize> = HashMap::new();
        for f in piece {
            let mut face = built[f].clone();
            for u in face.loops.iter_mut().flatten() {
                let old = u.0;
                u.0 = *edge_of.entry(old).or_insert_with(|| {
                    let e = &edges[old];
                    let mut keep = |v: usize| {
                        *point_of.entry(v).or_insert_with(|| {
                            solid.vertices.push(vertices[v]);
                            solid.vertices.len() - 1
                        })
                    };
                    let (from, to) = (keep(e.from), keep(e.to));
                    solid.edges.push(Edge {
                        from,
                        to,
                        curve: e.curve.clone(),
                    });
                    solid.edges.len() - 1
                });
            }
            solid.faces.push(face);
        }
        solids.push(solid);
    }
    (solids, open)
}

pub fn read(bytes: &[u8]) -> Result<(Vec<Solid>, Vec<String>)> {
    let iges = Iges::parse(bytes)?;
    let mut solids = Vec::new();
    let mut skipped = Vec::new();
    let mut taken: HashSet<usize> = HashSet::new();
    for (de, e) in &iges.items {
        if e.kind != 186 {
            continue;
        }
        let mut shells = vec![Iges::index(e, 0)];
        for v in 0..Iges::count(e, 2)? {
            shells.push(Iges::index(e, 3 + 2 * v));
        }
        taken.insert(*de);
        match iges.brep(shells[0]) {
            Ok(solid) => solids.push(solid),
            Err(err) => skipped.push(format!("solid at line {de}: {err}")),
        }
        if shells.len() > 1 {
            skipped.push(format!("the inner voids of the solid at line {de}"));
        }
    }
    if taken.is_empty() {
        let mut faces = Vec::new();
        for (de, e) in iges.items.iter().filter(|(_, e)| e.kind == 144) {
            match iges.trimmed(e) {
                Ok(face) => faces.push(face),
                Err(err) => skipped.push(format!("surface at line {de}: {err}")),
            }
        }
        let (sewn, open) = sew(faces);
        solids.extend(sewn);
        if open > 0 {
            skipped.push(format!("{open} surfaces that do not close into a solid"));
        }
    }
    if solids.is_empty() {
        let why = if skipped.is_empty() {
            "it holds no solids or trimmed surfaces".to_owned()
        } else {
            skipped.join("; ")
        };
        return Err(Error::new(format!(
            "nothing of the IGES file can be read: {why}"
        )));
    }
    Ok((solids, skipped))
}
