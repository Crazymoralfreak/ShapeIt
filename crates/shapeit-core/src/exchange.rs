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

/// The faces of a faceted body as planar triangles: a shell of the kernel's
/// own kinds that STEP writes as `ADVANCED_FACE`s on `PLANE`s.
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
    let faces = facets
        .triangles
        .iter()
        .map(|t| {
            let boundary = vec![
                edge(t[0], t[1], &mut edges),
                edge(t[1], t[2], &mut edges),
                edge(t[2], t[0], &mut edges),
            ];
            let [a, b, c] = t.map(|i| vertices[i as usize]);
            CompressedFace {
                boundaries: vec![boundary],
                orientation: true,
                surface: Surface::Plane(Plane::new(a, b, c)),
            }
        })
        .collect();
    CompressedShell {
        vertices,
        edges,
        faces,
        vertex_stable_ids: None,
        edge_stable_ids: None,
        face_stable_ids: None,
    }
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

/// A solid of the kernel's own geometry from one read from STEP.
fn to_modeling(
    shell: &CompressedShell<Point3, Curve3D, StepSurface>,
) -> std::result::Result<Shell, String> {
    let step: monstertruck_topology::Shell<Point3, Curve3D, StepSurface> =
        monstertruck_topology::Shell::extract(shell.clone()).map_err(|e| format!("{e:?}"))?;
    step.try_mapped(
        |p| Some(*p),
        |c: &Curve3D| Curve::try_from(c).ok(),
        |s: &StepSurface| Surface::try_from(s).ok(),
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
    fn rubbish_is_refused_not_a_crash() {
        assert!(read_step(b"").is_err());
        assert!(read_step(b"ISO-10303-21;\nHEADER;ENDSEC;DATA;#1=FOO(;ENDSEC;").is_err());
        assert!(write_step(&[], "x").is_err());
    }
}
