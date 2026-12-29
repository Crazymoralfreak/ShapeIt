//! Solids out of STEP text and back into it: the entities the kernel
//! writes and reads.

use std::collections::{BTreeMap, HashMap};
use std::fmt::Write as _;

use super::brep::{
    Edge, Face, Patch, Solid, Spline, Surface, V3, add, cross, dot, scale, sub, unit,
};
use crate::part21::{Entity, Value, parse};
use crate::{Error, Result};

struct Step {
    entities: BTreeMap<usize, Entity>,
}

fn unreadable(what: &str) -> Error {
    Error::new(format!("a body has {what} that IGES cannot be given"))
}

fn list(v: Option<&Value>) -> &[Value] {
    match v {
        Some(Value::List(l)) => l,
        _ => &[],
    }
}

fn number(v: Option<&Value>) -> f64 {
    match v {
        Some(Value::Number(n)) => *n,
        _ => 0.0,
    }
}

fn truth(v: Option<&Value>) -> bool {
    !matches!(v, Some(Value::Word(w)) if w == "F")
}

fn knots(counts: Option<&Value>, values: Option<&Value>) -> Vec<f64> {
    list(counts)
        .iter()
        .zip(list(values))
        .flat_map(|(n, k)| {
            let n = number(Some(n)).clamp(0.0, 64.0) as usize;
            std::iter::repeat_n(number(Some(k)), n)
        })
        .collect()
}

impl Step {
    fn get(&self, v: Option<&Value>) -> Result<&Entity> {
        match v {
            Some(Value::Ref(i)) => self
                .entities
                .get(i)
                .ok_or_else(|| Error::new("a reference of the STEP data leads nowhere")),
            _ => Err(Error::new("the STEP data is missing a reference")),
        }
    }

    fn vector(&self, v: Option<&Value>) -> Result<V3> {
        let e = self.get(v)?;
        let c = list(e.args.get(1));
        Ok([number(c.first()), number(c.get(1)), number(c.get(2))])
    }

    /// Origin, axis and reference direction of a placement.
    fn placement(&self, v: Option<&Value>) -> Result<(V3, V3, V3)> {
        let e = self.get(v)?;
        let origin = self.vector(e.args.get(1))?;
        let z = self.vector(e.args.get(2)).map_or([0.0, 0.0, 1.0], unit);
        let across = self.vector(e.args.get(3)).unwrap_or([1.0, 0.0, 0.0]);
        let x = unit(sub(across, scale(z, dot(across, z))));
        Ok((origin, z, x))
    }

    fn part<'a>(e: &'a Entity, kind: &str) -> Option<&'a [Value]> {
        e.parts
            .iter()
            .find(|(k, _)| k == kind)
            .map(|(_, a)| a.as_slice())
    }

    fn points(&self, v: Option<&Value>) -> Result<Vec<V3>> {
        list(v).iter().map(|p| self.vector(Some(p))).collect()
    }

    /// The curve of an edge running from `a` to `b`.
    fn curve(&self, v: Option<&Value>, a: V3, b: V3, same: bool) -> Result<Spline> {
        let e = self.get(v)?;
        match e.kind.as_str() {
            "SURFACE_CURVE" | "SEAM_CURVE" | "INTERSECTION_CURVE" => {
                self.curve(e.args.get(1), a, b, same)
            }
            "LINE" => Ok(Spline::line(a, b)),
            "CIRCLE" => {
                let (centre, z, x) = self.placement(e.args.get(1))?;
                let y = cross(z, x);
                let angle = |p: V3| dot(sub(p, centre), y).atan2(dot(sub(p, centre), x));
                let (start, end) = if same { (a, b) } else { (b, a) };
                let from = angle(start);
                let mut to = angle(end);
                while to <= from + 1e-9 {
                    to += std::f64::consts::TAU;
                }
                let mut arc = Spline::arc(centre, x, y, number(e.args.get(2)), from, to);
                if !same {
                    arc.reverse();
                }
                Ok(arc)
            }
            _ => {
                let mut spline = self.spline(e)?;
                if !same {
                    spline.reverse();
                }
                Ok(spline)
            }
        }
    }

    fn spline(&self, e: &Entity) -> Result<Spline> {
        let (degree, points, counts, values, weights) = if e.kind == "B_SPLINE_CURVE_WITH_KNOTS" {
            (
                e.args.get(1),
                e.args.get(2),
                e.args.get(6),
                e.args.get(7),
                None,
            )
        } else {
            let base = Self::part(e, "B_SPLINE_CURVE").ok_or_else(|| unreadable("a curve"))?;
            let with =
                Self::part(e, "B_SPLINE_CURVE_WITH_KNOTS").ok_or_else(|| unreadable("a curve"))?;
            let weights = Self::part(e, "RATIONAL_B_SPLINE_CURVE").and_then(<[_]>::first);
            (
                base.first(),
                base.get(1),
                with.first(),
                with.get(1),
                weights,
            )
        };
        let points = self.points(points)?;
        let weights = match weights {
            Some(w) => list(Some(w)).iter().map(|w| number(Some(w))).collect(),
            None => vec![1.0; points.len()],
        };
        let spline = Spline {
            degree: number(degree) as usize,
            knots: knots(counts, values),
            points,
            weights,
        };
        if spline.knots.len() != spline.points.len() + spline.degree + 1
            || spline.weights.len() != spline.points.len()
        {
            return Err(unreadable("a damaged curve"));
        }
        Ok(spline)
    }

    /// A whole curve given by itself, as the profile of a swept surface.
    fn profile(&self, v: Option<&Value>) -> Result<Spline> {
        let e = self.get(v)?;
        match e.kind.as_str() {
            "CIRCLE" => {
                let (centre, z, x) = self.placement(e.args.get(1))?;
                let r = number(e.args.get(2));
                Ok(Spline::arc(
                    centre,
                    x,
                    cross(z, x),
                    r,
                    0.0,
                    std::f64::consts::TAU,
                ))
            }
            "SURFACE_CURVE" | "SEAM_CURVE" => self.profile(e.args.get(1)),
            "LINE" => {
                let from = self.vector(e.args.get(1))?;
                let way = self.get(e.args.get(2))?;
                let by = scale(self.vector(way.args.get(1))?, number(way.args.get(2)));
                Ok(Spline::line(from, add(from, by)))
            }
            _ => self.spline(e),
        }
    }

    /// `corners` bound the face: the straight profiles of the round
    /// surfaces are made long enough to hold them.
    fn surface(&self, v: Option<&Value>, corners: &[V3]) -> Result<Surface> {
        let e = self.get(v)?;
        let reach = |origin: V3, z: V3| {
            corners
                .iter()
                .map(|p| dot(sub(*p, origin), z))
                .fold((f64::INFINITY, f64::NEG_INFINITY), |(lo, hi), h| {
                    (lo.min(h), hi.max(h))
                })
        };
        match e.kind.as_str() {
            "PLANE" => {
                let (origin, normal, x) = self.placement(e.args.get(1))?;
                Ok(Surface::Plane { origin, normal, x })
            }
            "CYLINDRICAL_SURFACE" => {
                let (origin, z, x) = self.placement(e.args.get(1))?;
                let side = add(origin, scale(x, number(e.args.get(2))));
                let (lo, hi) = reach(origin, z);
                let profile = Spline::line(add(side, scale(z, lo)), add(side, scale(z, hi)));
                Ok(Surface::Patch(Patch::revolve(&profile, origin, z)))
            }
            "SPHERICAL_SURFACE" => {
                let (origin, z, x) = self.placement(e.args.get(1))?;
                let quarter = std::f64::consts::FRAC_PI_2;
                let r = number(e.args.get(2));
                let profile = Spline::arc(origin, x, z, r, -quarter, quarter);
                Ok(Surface::Patch(Patch::revolve(&profile, origin, z)))
            }
            "TOROIDAL_SURFACE" => {
                let (origin, z, x) = self.placement(e.args.get(1))?;
                let centre = add(origin, scale(x, number(e.args.get(2))));
                let r = number(e.args.get(3));
                let profile = Spline::arc(centre, x, z, r, 0.0, std::f64::consts::TAU);
                Ok(Surface::Patch(Patch::revolve(&profile, origin, z)))
            }
            "SURFACE_OF_REVOLUTION" => {
                let profile = self.profile(e.args.get(1))?;
                let axis = self.get(e.args.get(2))?;
                let origin = self.vector(axis.args.get(1))?;
                let z = self.vector(axis.args.get(2))?;
                Ok(Surface::Patch(Patch::revolve(&profile, origin, z)))
            }
            "SURFACE_OF_LINEAR_EXTRUSION" => {
                let profile = self.profile(e.args.get(1))?;
                let way = self.get(e.args.get(2))?;
                let by = scale(self.vector(way.args.get(1))?, number(way.args.get(2)));
                Ok(Surface::Patch(Patch::extrude(&profile, by)))
            }
            _ => self.patch(e).map(Surface::Patch),
        }
    }

    fn patch(&self, e: &Entity) -> Result<Patch> {
        let no = || unreadable("a surface");
        let (du, dv, points, um, vm, uk, vk, weights) = if e.kind == "B_SPLINE_SURFACE_WITH_KNOTS" {
            let a = |i: usize| e.args.get(i);
            (a(1), a(2), a(3), a(8), a(9), a(10), a(11), None)
        } else {
            let base = Self::part(e, "B_SPLINE_SURFACE").ok_or_else(no)?;
            let with = Self::part(e, "B_SPLINE_SURFACE_WITH_KNOTS").ok_or_else(no)?;
            let weights = Self::part(e, "RATIONAL_B_SPLINE_SURFACE").and_then(<[_]>::first);
            (
                base.first(),
                base.get(1),
                base.get(2),
                with.first(),
                with.get(1),
                with.get(2),
                with.get(3),
                weights,
            )
        };
        let points = list(points)
            .iter()
            .map(|row| self.points(Some(row)))
            .collect::<Result<Vec<_>>>()?;
        let weights = match weights {
            Some(w) => list(Some(w))
                .iter()
                .map(|r| list(Some(r)).iter().map(|w| number(Some(w))).collect())
                .collect(),
            None => points.iter().map(|r| vec![1.0; r.len()]).collect(),
        };
        let patch = Patch {
            u_degree: number(du) as usize,
            v_degree: number(dv) as usize,
            u_knots: knots(um, uk),
            v_knots: knots(vm, vk),
            points,
            weights,
        };
        let across = patch.points.first().map_or(0, Vec::len);
        if patch.points.iter().any(|r| r.len() != across)
            || patch.weights.len() != patch.points.len()
            || patch.weights.iter().any(|r| r.len() != across)
            || patch.u_knots.len() != patch.points.len() + patch.u_degree + 1
            || patch.v_knots.len() != across + patch.v_degree + 1
        {
            return Err(no());
        }
        Ok(patch)
    }

    fn solid(&self, shell: Option<&Value>) -> Result<Solid> {
        let shell = self.get(shell)?;
        let mut solid = Solid::default();
        let mut vertices: HashMap<usize, usize> = HashMap::new();
        let mut edges: HashMap<usize, usize> = HashMap::new();
        for face in list(shell.args.get(1)) {
            let face = self.get(Some(face))?;
            let mut loops = Vec::new();
            let mut corners = Vec::new();
            for bound in list(face.args.get(1)) {
                let bound = self.get(Some(bound))?;
                let ring = self.get(bound.args.get(1))?;
                let mut out = Vec::new();
                for oriented in list(ring.args.get(1)) {
                    let oriented = self.get(Some(oriented))?;
                    let Some(Value::Ref(id)) = oriented.args.get(3) else {
                        return Err(unreadable("a loop without edges"));
                    };
                    let edge = match edges.get(id) {
                        Some(e) => *e,
                        None => {
                            let e = self.get(oriented.args.get(3))?;
                            let mut vertex = |v: Option<&Value>| -> Result<usize> {
                                let Some(Value::Ref(i)) = v else {
                                    return Err(unreadable("an edge without ends"));
                                };
                                if let Some(n) = vertices.get(i) {
                                    return Ok(*n);
                                }
                                let p = self.vector(self.get(v)?.args.get(1))?;
                                solid.vertices.push(p);
                                vertices.insert(*i, solid.vertices.len() - 1);
                                Ok(solid.vertices.len() - 1)
                            };
                            let from = vertex(e.args.get(1))?;
                            let to = vertex(e.args.get(2))?;
                            let curve = self.curve(
                                e.args.get(3),
                                solid.vertices[from],
                                solid.vertices[to],
                                truth(e.args.get(4)),
                            )?;
                            solid.edges.push(Edge { from, to, curve });
                            edges.insert(*id, solid.edges.len() - 1);
                            solid.edges.len() - 1
                        }
                    };
                    corners.extend(solid.edges[edge].curve.points.iter().copied());
                    out.push((edge, truth(oriented.args.get(4))));
                }
                if !truth(bound.args.get(2)) {
                    out.reverse();
                    for e in &mut out {
                        e.1 = !e.1;
                    }
                }
                if bound.kind == "FACE_OUTER_BOUND" {
                    loops.insert(0, out);
                } else {
                    loops.push(out);
                }
            }
            solid.faces.push(Face {
                surface: self.surface(face.args.get(2), &corners)?,
                same_sense: truth(face.args.get(3)),
                loops,
            });
        }
        Ok(solid)
    }
}

/// The solids of STEP text.
pub fn read(bytes: &[u8]) -> Result<Vec<Solid>> {
    let step = Step {
        entities: parse(bytes, "STEP")?,
    };
    step.entities
        .values()
        .filter(|e| e.kind == "MANIFOLD_SOLID_BREP" || e.kind == "BREP_WITH_VOIDS")
        .map(|e| step.solid(e.args.get(1)))
        .collect()
}

struct Writer {
    out: String,
    last: usize,
}

impl Writer {
    fn add(&mut self, entity: &str) -> usize {
        self.last += 1;
        let _ = writeln!(self.out, "#{} = {entity};", self.last);
        self.last
    }

    fn point(&mut self, p: V3) -> usize {
        let [x, y, z] = p.map(real);
        self.add(&format!("CARTESIAN_POINT('', ({x}, {y}, {z}))"))
    }

    fn direction(&mut self, d: V3) -> usize {
        let [x, y, z] = d.map(real);
        self.add(&format!("DIRECTION('', ({x}, {y}, {z}))"))
    }

    fn curve(&mut self, c: &Spline) -> usize {
        if c.is_line() {
            let way = sub(c.points[1], c.points[0]);
            let origin = self.point(c.points[0]);
            let direction = self.direction(unit(way));
            let length = real(dot(way, way).sqrt());
            let vector = self.add(&format!("VECTOR('', #{direction}, {length})"));
            return self.add(&format!("LINE('', #{origin}, #{vector})"));
        }
        let points: Vec<usize> = c.points.iter().map(|p| self.point(*p)).collect();
        let points = refs(&points);
        let (mults, values) = counted(&c.knots);
        let weights = reals(&c.weights);
        self.add(&format!(
            "(BOUNDED_CURVE() B_SPLINE_CURVE({}, {points}, .UNSPECIFIED., .U., .U.) B_SPLINE_CURVE_WITH_KNOTS({mults}, {values}, .UNSPECIFIED.) CURVE() GEOMETRIC_REPRESENTATION_ITEM() RATIONAL_B_SPLINE_CURVE({weights}) REPRESENTATION_ITEM(''))",
            c.degree
        ))
    }

    fn surface(&mut self, s: &Surface) -> usize {
        match s {
            Surface::Plane { origin, normal, x } => {
                let o = self.point(*origin);
                let z = self.direction(*normal);
                let x = self.direction(*x);
                let at = self.add(&format!("AXIS2_PLACEMENT_3D('', #{o}, #{z}, #{x})"));
                self.add(&format!("PLANE('', #{at})"))
            }
            Surface::Patch(p) => {
                let rows: Vec<String> = p
                    .points
                    .iter()
                    .map(|row| {
                        let ids: Vec<usize> = row.iter().map(|q| self.point(*q)).collect();
                        refs(&ids)
                    })
                    .collect();
                let weights: Vec<String> = p.weights.iter().map(|r| reals(r)).collect();
                let (um, uk) = counted(&p.u_knots);
                let (vm, vk) = counted(&p.v_knots);
                self.add(&format!(
                    "(BOUNDED_SURFACE() B_SPLINE_SURFACE({}, {}, ({}), .UNSPECIFIED., .U., .U., .U.) B_SPLINE_SURFACE_WITH_KNOTS({um}, {vm}, {uk}, {vk}, .UNSPECIFIED.) GEOMETRIC_REPRESENTATION_ITEM() RATIONAL_B_SPLINE_SURFACE(({})) REPRESENTATION_ITEM('') SURFACE())",
                    p.u_degree,
                    p.v_degree,
                    rows.join(", "),
                    weights.join(", ")
                ))
            }
        }
    }
}

fn real(v: f64) -> String {
    let v = if v.is_finite() { v } else { 0.0 };
    // STEP wants a point before the exponent: `1.0E-17`.
    let text = format!("{v:?}").to_ascii_uppercase();
    match text.find('E') {
        Some(e) if !text[..e].contains('.') => format!("{}.0{}", &text[..e], &text[e..]),
        _ => text,
    }
}

fn reals(values: &[f64]) -> String {
    let all: Vec<String> = values.iter().map(|v| real(*v)).collect();
    format!("({})", all.join(", "))
}

fn refs(ids: &[usize]) -> String {
    let all: Vec<String> = ids.iter().map(|i| format!("#{i}")).collect();
    format!("({})", all.join(", "))
}

/// Knots as STEP counts them: how often each value stands.
fn counted(knots: &[f64]) -> (String, String) {
    let mut values: Vec<(f64, usize)> = Vec::new();
    for k in knots {
        match values.last_mut() {
            Some((v, n)) if (*v - *k).abs() < 1e-12 => *n += 1,
            _ => values.push((*k, 1)),
        }
    }
    let counts: Vec<String> = values.iter().map(|v| v.1.to_string()).collect();
    let only: Vec<f64> = values.iter().map(|v| v.0).collect();
    (format!("({})", counts.join(", ")), reals(&only))
}

fn word(b: bool) -> &'static str {
    if b { ".T." } else { ".F." }
}

/// The solids as STEP text.
pub fn write(solids: &[Solid]) -> String {
    let mut w = Writer {
        out: String::new(),
        last: 0,
    };
    for solid in solids {
        let vertices: Vec<usize> = solid
            .vertices
            .iter()
            .map(|p| {
                let p = w.point(*p);
                w.add(&format!("VERTEX_POINT('', #{p})"))
            })
            .collect();
        let edges: Vec<usize> = solid
            .edges
            .iter()
            .map(|e| {
                let c = w.curve(&e.curve);
                let (a, b) = (vertices[e.from], vertices[e.to]);
                w.add(&format!("EDGE_CURVE('', #{a}, #{b}, #{c}, .T.)"))
            })
            .collect();
        let faces: Vec<usize> = solid
            .faces
            .iter()
            .map(|f| {
                let bounds: Vec<usize> = f
                    .loops
                    .iter()
                    .map(|ring| {
                        let oriented: Vec<usize> = ring
                            .iter()
                            .map(|(e, forward)| {
                                let (edge, forward) = (edges[*e], word(*forward));
                                w.add(&format!("ORIENTED_EDGE('', *, *, #{edge}, {forward})"))
                            })
                            .collect();
                        let ring = w.add(&format!("EDGE_LOOP('', {})", refs(&oriented)));
                        w.add(&format!("FACE_BOUND('', #{ring}, .T.)"))
                    })
                    .collect();
                let surface = w.surface(&f.surface);
                let bounds = refs(&bounds);
                let sense = word(f.same_sense);
                w.add(&format!("ADVANCED_FACE('', {bounds}, #{surface}, {sense})"))
            })
            .collect();
        let shell = w.add(&format!("CLOSED_SHELL('', {})", refs(&faces)));
        w.add(&format!("MANIFOLD_SOLID_BREP('', #{shell})"));
    }
    format!(
        "ISO-10303-21;\nHEADER;\nFILE_DESCRIPTION(('ShapeIt'), '2;1');\nFILE_NAME('iges', '', (''), (''), 'ShapeIt', 'ShapeIt', '');\nFILE_SCHEMA(('AUTOMOTIVE_DESIGN'));\nENDSEC;\nDATA;\n{}ENDSEC;\nEND-ISO-10303-21;\n",
        w.out
    )
}
