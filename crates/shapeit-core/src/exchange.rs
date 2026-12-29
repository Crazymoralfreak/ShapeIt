//! STEP in and out. Exact bodies go out with their surfaces; a faceted body
//! goes out as planar triangles, so every body of a document can be sent
//! to another CAD. Reading takes every solid of the file, and every closed
//! shell that is not inside a solid.

use std::collections::HashMap;
use std::panic::{AssertUnwindSafe, catch_unwind};

use monstertruck_io::step::load::Table;
use monstertruck_io::step::load::step_geometry::{Curve3D, Surface as StepSurface};
use monstertruck_io::step::save::{CompleteStepDisplay, StepHeaderDescriptor, StepModels};
use monstertruck_modeling::*;
use monstertruck_topology::compress::{
    CompressedEdge, CompressedEdgeIndex, CompressedFace, CompressedShell, CompressedSolid,
};

use crate::body::{Body, Shape};
use crate::error::{CoreError, ErrorKind, Result};
use crate::facets::Facets;

/// The largest STEP file read, in bytes.
pub const MAX_STEP: usize = 256 << 20;

/// What a read found: the bodies, and what could not be read.
#[derive(Debug, Default)]
pub struct StepImport {
    pub bodies: Vec<Body>,
    /// One line per solid or shell that was skipped, and why.
    pub skipped: Vec<String>,
}

fn bad(message: impl Into<String>) -> CoreError {
    CoreError::new(ErrorKind::InvalidInput, message)
}

/// Whether every face of the mesh is flat: a polyhedron, which exact planes
/// describe without loss.
pub(crate) fn all_flat(facets: &Facets) -> bool {
    let (lo, hi) = facets.bounds();
    let tolerance = (0..3).map(|i| hi[i] - lo[i]).fold(0.0, f64::max) * 1e-7;
    let point = |i: u32| {
        let p = facets.positions[i as usize];
        Point3::new(p[0], p[1], p[2])
    };
    // The plane of the largest triangle of each face.
    let mut planes: HashMap<u32, (f64, Point3, Vector3)> = HashMap::new();
    for (t, f) in facets.triangles.iter().zip(&facets.faces) {
        let [a, b, c] = t.map(point);
        let n = (b - a).cross(c - a);
        let size = n.magnitude();
        let entry = planes.entry(*f).or_insert((0.0, a, n));
        if size > entry.0 {
            *entry = (size, a, n / size);
        }
    }
    facets.triangles.iter().zip(&facets.faces).all(|(t, f)| {
        planes.get(f).is_some_and(|(_, origin, normal)| {
            t.iter()
                .all(|&i| (point(i) - *origin).dot(*normal).abs() <= tolerance)
        })
    })
}

/// The polyhedron of the mesh as an exact body, when the kernel takes it:
/// one surface for each closed part of the mesh.
pub(crate) fn polyhedron(facets: &Facets) -> Option<Body> {
    // Which closed part each triangle belongs to, by shared points.
    let mut root: Vec<u32> = (0..facets.positions.len() as u32).collect();
    fn find(root: &mut [u32], mut i: u32) -> u32 {
        while root[i as usize] != i {
            root[i as usize] = root[root[i as usize] as usize];
            i = root[i as usize];
        }
        i
    }
    for t in &facets.triangles {
        for k in 1..3 {
            let (a, b) = (find(&mut root, t[0]), find(&mut root, t[k]));
            root[b as usize] = a;
        }
    }
    let mut parts: std::collections::BTreeMap<u32, Facets> = std::collections::BTreeMap::new();
    for (t, f) in facets.triangles.iter().zip(&facets.faces) {
        let part = parts
            .entry(find(&mut root, t[0]))
            .or_insert_with(|| Facets {
                triangles: Vec::new(),
                faces: Vec::new(),
                ..facets.clone()
            });
        part.triangles.push(*t);
        part.faces.push(*f);
    }
    let boundaries = parts.values().map(planar_shell_of_used).collect();
    let solid = catch_unwind(AssertUnwindSafe(|| {
        Solid::extract(CompressedSolid {
            boundaries,
            id_allocator: None,
            attributes: None,
        })
    }))
    .ok()?
    .ok()?;
    let body = Body::checked(solid).ok()?;
    let expected = facets.mass_properties().volume;
    let (lo, hi) = facets.bounds();
    let tolerance = (0..3).map(|i| hi[i] - lo[i]).fold(1.0, f64::max) * 1e-3;
    let volume = body.mass_properties(tolerance).volume;
    ((volume - expected).abs() <= expected.abs() * 1e-6 + 1e-9).then_some(body)
}

/// [`planar_shell`] of one part, with only the points that part uses.
fn planar_shell_of_used(part: &Facets) -> CompressedShell<Point3, Curve, Surface> {
    let mut index: HashMap<u32, u32> = HashMap::new();
    let mut positions = Vec::new();
    let triangles = part
        .triangles
        .iter()
        .map(|t| {
            t.map(|i| {
                *index.entry(i).or_insert_with(|| {
                    positions.push(part.positions[i as usize]);
                    positions.len() as u32 - 1
                })
            })
        })
        .collect();
    planar_shell(&Facets {
        positions,
        triangles,
        ..part.clone()
    })
}

/// The faces of a faceted body as a shell of the kernel's own kinds that
/// STEP writes as `ADVANCED_FACE`s on `PLANE`s: a flat face of the body is
/// one polygon (with its holes), a curved one stays triangles.
fn planar_shell(facets: &Facets) -> CompressedShell<Point3, Curve, Surface> {
    let vertices: Vec<Point3> = facets
        .positions
        .iter()
        .map(|p| Point3::new(p[0], p[1], p[2]))
        .collect();
    let mut edges: Vec<CompressedEdge<Curve>> = Vec::new();
    let mut index: HashMap<(u32, u32), usize> = HashMap::new();
    let mut edge = |a: u32, b: u32, edges: &mut Vec<CompressedEdge<Curve>>| {
        let key = (a.min(b), a.max(b));
        let i = *index.entry(key).or_insert_with(|| {
            edges.push(CompressedEdge {
                vertices: (key.0 as usize, key.1 as usize),
                curve: Curve::Line(Line(vertices[key.0 as usize], vertices[key.1 as usize])),
            });
            edges.len() - 1
        });
        CompressedEdgeIndex {
            index: i,
            orientation: a < b,
        }
    };
    let size = {
        let (lo, hi) = facets.bounds();
        (0..3).map(|i| hi[i] - lo[i]).fold(0.0, f64::max).max(1e-9)
    };
    let mut by_face: Vec<Vec<usize>> = vec![Vec::new(); facets.face_count as usize];
    for (t, f) in facets.faces.iter().enumerate() {
        if let Some(list) = by_face.get_mut(*f as usize) {
            list.push(t);
        }
    }
    let mut faces = Vec::new();
    for list in by_face {
        let tris: Vec<[u32; 3]> = list.iter().map(|&t| facets.triangles[t]).collect();
        match flat_loops(&tris, &vertices, size) {
            Some((plane, loops)) => {
                let boundaries = loops
                    .iter()
                    .map(|l| {
                        (0..l.len())
                            .map(|i| edge(l[i], l[(i + 1) % l.len()], &mut edges))
                            .collect()
                    })
                    .collect();
                faces.push(CompressedFace {
                    boundaries,
                    orientation: true,
                    surface: Surface::Plane(plane),
                });
            }
            None => {
                for t in tris {
                    let boundary = vec![
                        edge(t[0], t[1], &mut edges),
                        edge(t[1], t[2], &mut edges),
                        edge(t[2], t[0], &mut edges),
                    ];
                    let [a, b, c] = t.map(|i| vertices[i as usize]);
                    faces.push(CompressedFace {
                        boundaries: vec![boundary],
                        orientation: true,
                        surface: Surface::Plane(Plane::new(a, b, c)),
                    });
                }
            }
        }
    }
    CompressedShell {
        vertices,
        edges,
        faces,
        vertex_stable_ids: None,
        edge_stable_ids: None,
        face_stable_ids: None,
    }
}

/// When the triangles lie in one plane: that plane, with the outline and
/// holes of the region as loops of vertices, turning the way the triangles
/// do. `None` for a curved face, or one whose outline does not close.
fn flat_loops(tris: &[[u32; 3]], vertices: &[Point3], size: f64) -> Option<(Plane, Vec<Vec<u32>>)> {
    if tris.len() < 2 {
        return None;
    }
    let at = |i: u32| vertices[i as usize];
    // The normal of the largest triangle, for a steady plane.
    let (mut best, mut normal) = (0.0, Vector3::new(0.0, 0.0, 0.0));
    let mut origin = at(tris[0][0]);
    for t in tris {
        let n = (at(t[1]) - at(t[0])).cross(at(t[2]) - at(t[0]));
        let m = n.magnitude();
        if m > best {
            best = m;
            normal = n / m;
            origin = at(t[0]);
        }
    }
    if best <= 0.0 {
        return None;
    }
    let tolerance = size * 1e-7;
    for t in tris {
        for &i in t {
            if (at(i) - origin).dot(normal).abs() > tolerance {
                return None;
            }
        }
    }
    // Edges used once in the region are its outline.
    let mut count: HashMap<(u32, u32), i32> = HashMap::new();
    for t in tris {
        for k in 0..3 {
            let (a, b) = (t[k], t[(k + 1) % 3]);
            *count.entry((a.min(b), a.max(b))).or_insert(0) += 1;
        }
    }
    let mut next: HashMap<u32, Vec<u32>> = HashMap::new();
    let mut left = 0usize;
    for t in tris {
        for k in 0..3 {
            let (a, b) = (t[k], t[(k + 1) % 3]);
            if count.get(&(a.min(b), a.max(b))) == Some(&1) {
                next.entry(a).or_default().push(b);
                left += 1;
            }
        }
    }
    let mut loops = Vec::new();
    while left > 0 {
        let start = *next.iter().find(|(_, v)| !v.is_empty())?.0;
        let mut l = vec![start];
        let mut here = start;
        loop {
            let to = next.get_mut(&here)?.pop()?;
            left -= 1;
            if to == start {
                break;
            }
            l.push(to);
            here = to;
        }
        if l.len() < 3 {
            return None;
        }
        loops.push(l);
    }
    // The plane's own axes give the face the triangles' turning.
    let p = Plane::new(
        origin,
        origin + any_perpendicular(normal),
        origin + normal.cross(any_perpendicular(normal)),
    );
    Some((p, loops))
}

fn any_perpendicular(n: Vector3) -> Vector3 {
    let other = if n.x.abs() < 0.9 {
        Vector3::unit_x()
    } else {
        Vector3::unit_y()
    };
    let p = n.cross(other);
    p / p.magnitude()
}

/// The bodies as one STEP AP214 file in millimetres. `name` goes into the
/// header; no author, no organisation and no time, so the same bodies
/// always give the same text.
pub fn write_step(bodies: &[&Body], name: &str) -> Result<String> {
    if bodies.is_empty() {
        return Err(bad("there are no bodies to write"));
    }
    let solids: Vec<CompressedSolid<Point3, Curve, Surface>> = bodies
        .iter()
        .map(|body| match &body.shape {
            Shape::Exact(solid) => solid.compress(),
            Shape::Faceted(facets) => CompressedSolid {
                boundaries: vec![planar_shell(facets)],
                id_allocator: None,
                attributes: None,
            },
        })
        .collect();
    let mut models = StepModels::default();
    for solid in &solids {
        models.push_solid(solid);
    }
    let header = StepHeaderDescriptor {
        file_name: name.replace('\'', ""),
        time_stamp: String::new(),
        organization_system: "ShapeIt".to_owned(),
        ..StepHeaderDescriptor::default()
    };
    catch_unwind(AssertUnwindSafe(|| {
        CompleteStepDisplay::new(models, header).to_string()
    }))
    .map_err(|_| CoreError::new(ErrorKind::Crashed, "the kernel failed writing STEP"))
}

/// Text as STEP writes it: ASCII as it is, the rest as UTF-16 in `\X2\`.
fn step_string(text: &str) -> String {
    let mut out = String::new();
    let mut wide = String::new();
    let close = |out: &mut String, wide: &mut String| {
        if !wide.is_empty() {
            out.push_str("\\X2\\");
            out.push_str(wide);
            out.push_str("\\X0\\");
            wide.clear();
        }
    };
    for ch in text.chars() {
        if ch.is_ascii() && !ch.is_ascii_control() {
            close(&mut out, &mut wide);
            match ch {
                '\'' => out.push_str("''"),
                '\\' => out.push_str("\\\\"),
                _ => out.push(ch),
            }
        } else {
            for unit in ch.encode_utf16(&mut [0; 2]) {
                wide.push_str(&format!("{unit:04X}"));
            }
        }
    }
    close(&mut out, &mut wide);
    out
}

/// A STEP file of [`write_step`] with the model's annotations: each is a
/// point and a text, written as a property of an aspect of the first
/// part's shape (the form for user defined attributes). The text travels
/// with the model; no graphics are drawn for it.
pub fn with_notes(step: String, notes: &[([f64; 3], String)]) -> String {
    let id = |line: &str| -> Option<u64> {
        let rest = line.trim_start().strip_prefix('#')?;
        rest.split(['=', ' ']).next()?.parse().ok()
    };
    let shape = step
        .lines()
        .find(|l| l.contains("= PRODUCT_DEFINITION_SHAPE("))
        .and_then(id);
    // `ADVANCED_BREP_SHAPE_REPRESENTATION('', (...), #context);`
    let context = step
        .lines()
        .find(|l| l.contains("SHAPE_REPRESENTATION(") && !l.contains("DEFINITION"))
        .and_then(|l| {
            l.rsplit_once('#')?
                .1
                .split([')', ';'])
                .next()?
                .parse::<u64>()
                .ok()
        });
    let (Some(shape), Some(context), Some(end)) = (shape, context, step.rfind("ENDSEC;")) else {
        return step;
    };
    let mut next = step.lines().filter_map(id).max().unwrap_or(0) + 1;
    let mut added = String::new();
    for (k, (at, text)) in notes.iter().enumerate() {
        if !at.iter().all(|v| v.is_finite()) {
            continue;
        }
        let [point, aspect, property, item, representation, link] =
            std::array::from_fn(|i| next + i as u64);
        next += 6;
        added.push_str(&format!(
            "#{point} = CARTESIAN_POINT('', ({:?}, {:?}, {:?}));\n\
             #{aspect} = SHAPE_ASPECT('annotation {}', '', #{shape}, .F.);\n\
             #{property} = PROPERTY_DEFINITION('pmi', 'annotation', #{aspect});\n\
             #{item} = DESCRIPTIVE_REPRESENTATION_ITEM('text', '{}');\n\
             #{representation} = REPRESENTATION('pmi', (#{point}, #{item}), #{context});\n\
             #{link} = PROPERTY_DEFINITION_REPRESENTATION(#{property}, #{representation});\n",
            at[0],
            at[1],
            at[2],
            k + 1,
            step_string(text),
        ));
    }
    let mut out = step;
    out.insert_str(end, &added);
    out
}

/// A spline net that is a straight profile turned a whole turn (a cone, a
/// disc, a cylinder), as the surface of revolution it was written from. As
/// a net the kernel loses the tip of a cone and the body reads back with
/// half its volume.
fn turned(surface: Surface) -> Surface {
    let Surface::NurbsSurface(net) = &surface else {
        return surface;
    };
    match straight_revolution(net) {
        Some(turned) => turned,
        None => surface,
    }
}

fn straight_revolution(net: &NurbsSurface<Vector4>) -> Option<Surface> {
    let rows = net.control_points();
    let [first, second] = rows.as_slice() else {
        return None;
    };
    if first.len() != 9 || second.len() != 9 || net.vdegree() != 2 {
        return None;
    }
    let at = |p: Vector4| (p.w > 0.0).then(|| Point3::new(p.x / p.w, p.y / p.w, p.z / p.w));
    let mut circles = Vec::new();
    for row in [first, second] {
        let points: Vec<Point3> = row.iter().map(|p| at(*p)).collect::<Option<_>>()?;
        // A full circle as four quarters: the corners weigh half a root of
        // two against the points on the circle.
        let quarter = (0..4).all(|i| {
            (row[2 * i + 1].w / row[2 * i].w - std::f64::consts::FRAC_1_SQRT_2).abs() < 1e-9
        });
        if !quarter {
            return None;
        }
        let centre = points[0] + (points[4] - points[0]) / 2.0;
        circles.push((points, centre));
    }
    let size = circles
        .iter()
        .map(|(p, c)| (p[0] - *c).magnitude())
        .fold(0.0, f64::max);
    let near = size * 1e-7 + 1e-12;
    let wide = circles
        .iter()
        .find(|(p, c)| (p[0] - *c).magnitude() > near)?;
    let axis = (wide.0[0] - wide.1).cross(wide.0[2] - wide.1).normalize();
    let origin = wide.1;
    for (points, centre) in &circles {
        let radius = (points[0] - *centre).magnitude();
        // Centred on the axis, and every even point a quarter further on.
        let off = *centre - origin;
        if (off - axis * off.dot(axis)).magnitude() > near {
            return None;
        }
        let mut arm = points[0] - *centre;
        for i in 1..5 {
            arm = axis.cross(arm);
            if (points[(2 * i) % 8] - *centre - arm).magnitude() > near {
                return None;
            }
        }
        if (arm.magnitude() - radius).abs() > near {
            return None;
        }
    }
    let profile = Curve::Line(Line(circles[0].0[0], circles[1].0[0]));
    Some(Surface::RevolutionSurface(Processor::new(
        RevolutionSurface::by_revolution(profile, origin, axis),
    )))
}

/// A solid of the kernel's own geometry from one read from STEP.
fn to_modeling(
    shell: &CompressedShell<Point3, Curve3D, StepSurface>,
) -> std::result::Result<Shell, String> {
    let step: monstertruck_topology::Shell<Point3, Curve3D, StepSurface> =
        monstertruck_topology::Shell::extract(shell.clone()).map_err(|e| format!("{e:?}"))?;
    step.try_mapped(
        |p| Some(*p),
        |c: &Curve3D| Curve::try_from(c).ok(),
        |s: &StepSurface| Surface::try_from(s).ok().map(turned),
    )
    .ok_or_else(|| "a curve or surface of a kind ShapeIt does not model".to_owned())
}

fn solid_of(shells: Vec<Shell>) -> std::result::Result<Body, String> {
    let solid = Solid::try_new(shells).map_err(|e| format!("{e:?}"))?;
    Body::checked(solid).map_err(|e| e.to_string())
}

/// Every solid in a STEP file, and the closed shells that stand alone.
pub fn read_step(bytes: &[u8]) -> Result<StepImport> {
    if bytes.len() > MAX_STEP {
        return Err(bad(format!(
            "the file is larger than {} MiB",
            MAX_STEP >> 20
        )));
    }
    catch_unwind(AssertUnwindSafe(|| read_step_inner(bytes))).unwrap_or_else(|_| {
        Err(CoreError::new(
            ErrorKind::Crashed,
            "the kernel failed reading this STEP file",
        ))
    })
}

fn read_step_inner(bytes: &[u8]) -> Result<StepImport> {
    let table = Table::from_step_bytes(bytes).map_err(|e| bad(format!("not STEP: {e}")))?;
    let mut found = StepImport::default();
    let mut breps: Vec<_> = table.manifold_solid_brep.iter().collect();
    breps.sort_by_key(|(id, _)| **id);
    for (id, brep) in breps {
        let shells = table
            .to_compressed_solid(brep)
            .map_err(|e| format!("{e:?}"))
            .and_then(|s| {
                s.boundaries
                    .iter()
                    .map(to_modeling)
                    .collect::<std::result::Result<Vec<_>, _>>()
            })
            .and_then(solid_of);
        match shells {
            Ok(body) => found.bodies.push(body),
            Err(e) => found.skipped.push(format!("solid #{id}: {e}")),
        }
    }
    // Shells on their own, when the file has no solid (a surface model
    // whose shells close).
    let mut shells: Vec<_> = table.shell.iter().collect();
    shells.sort_by_key(|(id, _)| **id);
    for (id, shell) in shells
        .into_iter()
        .filter(|_| table.manifold_solid_brep.is_empty())
    {
        let body = table
            .to_compressed_shell(shell)
            .map_err(|e| format!("{e:?}"))
            .and_then(|s| to_modeling(&s))
            .and_then(|s| solid_of(vec![s]));
        match body {
            Ok(body) => found.bodies.push(body),
            Err(e) => found.skipped.push(format!("shell #{id}: {e}")),
        }
    }
    if found.bodies.is_empty() {
        let why = found
            .skipped
            .first()
            .cloned()
            .unwrap_or_else(|| "no solid or closed shell in it".to_owned());
        return Err(bad(format!("nothing could be read: {why}")));
    }
    Ok(found)
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use crate::body::Primitive;

    fn volume(body: &Body) -> f64 {
        body.mass_properties(0.01).volume
    }

    #[test]
    fn an_exact_body_comes_back_from_step_with_its_volume() {
        let cube = Primitive::Box {
            size: [20.0, 30.0, 40.0],
        }
        .build([0.0; 3])
        .unwrap();
        let cylinder = Primitive::Cylinder {
            radius: 5.0,
            height: 10.0,
        }
        .build([50.0, 0.0, 0.0])
        .unwrap();
        let text = write_step(&[&cube, &cylinder], "parts").unwrap();
        assert!(text.starts_with("ISO-10303-21;"));
        assert_eq!(text, write_step(&[&cube, &cylinder], "parts").unwrap());
        let back = read_step(text.as_bytes()).unwrap();
        assert_eq!(back.bodies.len(), 2, "{:?}", back.skipped);
        assert!(back.bodies.iter().all(Body::is_exact));
        assert!((volume(&back.bodies[0]) - 24_000.0).abs() < 1.0);
        let cyl = std::f64::consts::PI * 25.0 * 10.0;
        assert!((volume(&back.bodies[1]) - cyl).abs() / cyl < 0.01);
    }

    #[test]
    fn a_faceted_body_goes_out_as_planar_triangles() {
        // A tetrahedron of four faces.
        let points = [
            [0.0, 0.0, 0.0],
            [10.0, 0.0, 0.0],
            [0.0, 10.0, 0.0],
            [0.0, 0.0, 10.0],
        ];
        let triangles = [
            ([0, 2, 1], 0),
            ([0, 1, 3], 1),
            ([0, 3, 2], 2),
            ([1, 2, 3], 3),
        ];
        let body = Body::from_triangles(&points, &triangles).unwrap();
        let text = write_step(&[&body], "tetra").unwrap();
        let back = read_step(text.as_bytes()).unwrap();
        assert_eq!(back.bodies.len(), 1, "{:?}", back.skipped);
        assert!((volume(&back.bodies[0]) - 1000.0 / 6.0).abs() < 0.5);
    }

    #[test]
    fn a_flat_face_of_a_faceted_body_is_one_step_face() {
        // A box with a ball cut from a corner goes faceted; its six flat
        // faces (one with a round notch) stay six faces, the ball's
        // triangles stay triangles.
        let block = Primitive::Box {
            size: [20.0, 20.0, 20.0],
        }
        .build([0.0; 3])
        .unwrap();
        let ball = Primitive::Sphere { radius: 6.0 }
            .build([20.0, 20.0, 20.0])
            .unwrap();
        let cut = block.boolean(crate::Boolean::Difference, &ball).unwrap();
        assert!(!cut.is_exact());
        let text = write_step(&[&cut], "notched").unwrap();
        let faces = text.matches("ADVANCED_FACE").count();
        let Shape::Faceted(f) = &cut.shape else {
            unreachable!()
        };
        assert!(
            faces < f.triangles.len(),
            "{faces} of {}",
            f.triangles.len()
        );
        let back = read_step(text.as_bytes()).unwrap();
        let v0 = cut.mass_properties(0.01).volume;
        let v1 = back.bodies[0].mass_properties(0.01).volume;
        assert!((v0 - v1).abs() / v0 < 1e-3, "{v0} {v1}");
    }

    #[test]
    fn rubbish_is_refused_not_a_crash() {
        assert!(read_step(b"").is_err());
        assert!(read_step(b"ISO-10303-21;\nHEADER;ENDSEC;DATA;#1=FOO(;ENDSEC;").is_err());
        assert!(write_step(&[], "x").is_err());
    }
}
