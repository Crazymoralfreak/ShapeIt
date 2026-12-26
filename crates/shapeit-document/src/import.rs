//! Files into the document and bodies out to files (phase 7).
//!
//! An imported body is kept in the document as it was read, so the file
//! still opens when the original is gone: a STEP body as the STEP text of
//! that body alone, a mesh as its points and triangles (base64 of
//! little-endian `f32` and `u32`, a third of the size of JSON numbers). A
//! mesh is repaired on import and its triangles grouped into faces by the
//! surfaces they lie on (Д-9); it stays faceted (✅*: the faces are not
//! turned into exact surfaces).
//!
//! A scan (Д-37) is an underlay of points: it makes no body and has no
//! mass; planes, axes and primitives are fitted to the points the user
//! picks.

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use serde::{Deserialize, Serialize};
use shapeit_core::{Body, CoreError, ErrorKind};
use shapeit_io::{Format, Holds, Named};
use shapeit_mesh::{Cloud, Report, Soup};

use crate::model::Operation;

/// The most points a scan keeps; more are thinned evenly.
pub const SCAN_POINTS: usize = 2_000_000;

/// A body as it was read from a file.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Imported {
    /// STEP text of this one body.
    Step { text: String },
    /// A faceted body: points, triangles and the face of each triangle.
    Mesh {
        points: String,
        triangles: String,
        faces: String,
    },
}

fn invalid(message: impl Into<String>) -> CoreError {
    CoreError::new(ErrorKind::InvalidInput, message)
}

fn from_io(e: shapeit_io::Error) -> CoreError {
    invalid(e.0)
}

fn pack_f32(values: impl Iterator<Item = f64>) -> String {
    let bytes: Vec<u8> = values.flat_map(|v| (v as f32).to_le_bytes()).collect();
    STANDARD.encode(bytes)
}

fn pack_u32(values: impl Iterator<Item = u32>) -> String {
    let bytes: Vec<u8> = values.flat_map(u32::to_le_bytes).collect();
    STANDARD.encode(bytes)
}

fn unpack(text: &str) -> Result<Vec<[u8; 4]>, CoreError> {
    let bytes = STANDARD
        .decode(text)
        .map_err(|_| invalid("the imported data of the step is damaged"))?;
    if bytes.len() % 4 != 0 {
        return Err(invalid("the imported data of the step is cut off"));
    }
    Ok(bytes
        .as_chunks::<4>()
        .0
        .iter()
        .map(|c| [c[0], c[1], c[2], c[3]])
        .collect())
}

/// Points packed as `f32` triples.
pub fn pack_points(points: &[[f64; 3]]) -> String {
    pack_f32(points.iter().flatten().copied())
}

pub fn unpack_points(text: &str) -> Result<Vec<[f64; 3]>, CoreError> {
    let words = unpack(text)?;
    if words.len() % 3 != 0 {
        return Err(invalid("the imported points are cut off"));
    }
    Ok(words
        .as_chunks::<3>()
        .0
        .iter()
        .map(|c| [0, 1, 2].map(|i| f64::from(f32::from_le_bytes(c[i]))))
        .collect())
}

impl Imported {
    /// A mesh, with the face of each triangle.
    pub fn mesh(soup: &Soup, faces: &[u32]) -> Self {
        Imported::Mesh {
            points: pack_points(&soup.points),
            triangles: pack_u32(soup.triangles.iter().flatten().copied()),
            faces: pack_u32(faces.iter().copied()),
        }
    }

    /// The body, built again from what was kept.
    pub fn build(&self) -> Result<Body, CoreError> {
        match self {
            Imported::Step { text } => shapeit_core::exchange::read_step(text.as_bytes())?
                .bodies
                .into_iter()
                .next()
                .ok_or_else(|| invalid("the imported STEP holds no body")),
            Imported::Mesh {
                points,
                triangles,
                faces,
            } => {
                let points = unpack_points(points)?;
                let corners: Vec<usize> = unpack(triangles)?
                    .into_iter()
                    .map(|w| u32::from_le_bytes(w) as usize)
                    .collect();
                if !corners.len().is_multiple_of(3) {
                    return Err(invalid("the imported triangles are cut off"));
                }
                let faces: Vec<u32> = unpack(faces)?.into_iter().map(u32::from_le_bytes).collect();
                let triangles: Vec<([usize; 3], u32)> = corners
                    .as_chunks::<3>()
                    .0
                    .iter()
                    .enumerate()
                    .map(|(i, c)| ([c[0], c[1], c[2]], faces.get(i).copied().unwrap_or(0)))
                    .collect();
                Body::from_triangles(&points, &triangles)
            }
        }
    }

    /// Triangles of a mesh, or `None` for an exact body.
    pub fn triangles(&self) -> Option<usize> {
        match self {
            Imported::Step { .. } => None,
            Imported::Mesh { triangles, .. } => Some(triangles.len() * 3 / 4 / 12),
        }
    }
}

/// How meshes are brought in.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct MeshOptions {
    /// Faces are found by the surfaces the triangles lie on; otherwise each
    /// separate patch is one face.
    pub recognise: bool,
    /// Simplified to at most this many triangles.
    pub simplify_to: Option<usize>,
    /// How far, in mm, a triangle may be from a surface it is put on.
    pub tolerance: f64,
}

impl Default for MeshOptions {
    fn default() -> Self {
        Self {
            recognise: true,
            simplify_to: None,
            tolerance: 0.05,
        }
    }
}

/// A body of a file, ready to become an `Import` step.
#[derive(Clone, Debug)]
pub struct Incoming {
    pub name: String,
    pub operation: Operation,
    /// What was mended in a mesh.
    pub report: Option<Report>,
    /// Faces of a mesh by surface: plane, cylinder, sphere, cone, free.
    pub surfaces: Option<[usize; 5]>,
}

/// What a file held, for the import card.
#[derive(Clone, Debug, Default)]
pub struct Read {
    pub bodies: Vec<Incoming>,
    /// What could not be read, by kind.
    pub skipped: Vec<String>,
}

/// A mesh repaired and grouped into faces, as an `Import` step.
pub fn mesh_step(name: &str, soup: &Soup, options: &MeshOptions) -> Result<Incoming, CoreError> {
    let (mut soup, mut report) = shapeit_mesh::repair(soup);
    if let Some(target) = options.simplify_to
        && soup.triangles.len() > target
    {
        soup = shapeit_mesh::simplify::simplify(&soup, target);
        let (again, more) = shapeit_mesh::repair(&soup);
        soup = again;
        report.holes_filled += more.holes_filled;
        report.closed = more.closed;
    }
    if soup.triangles.is_empty() {
        return Err(invalid("the mesh has no triangles left after repair"));
    }
    let (faces, surfaces) = if options.recognise {
        let s = shapeit_mesh::segment(&soup, options.tolerance.max(1e-6));
        let counts = s.counts();
        (s.faces, Some(counts))
    } else {
        (patches(&soup), None)
    };
    let data = Imported::mesh(&soup, &faces);
    // The body must build now, so a broken mesh is refused at once.
    data.build()?;
    Ok(Incoming {
        name: name.to_owned(),
        operation: Operation::Import {
            name: name.to_owned(),
            data,
        },
        report: Some(report),
        surfaces,
    })
}

/// Each connected patch of triangles as one face.
fn patches(soup: &Soup) -> Vec<u32> {
    let n = soup.triangles.len();
    let mut parent: Vec<usize> = (0..n).collect();
    fn root(p: &mut [usize], mut i: usize) -> usize {
        while p[i] != i {
            p[i] = p[p[i]];
            i = p[i];
        }
        i
    }
    let mut by_point: std::collections::HashMap<u32, usize> = std::collections::HashMap::new();
    for (t, tri) in soup.triangles.iter().enumerate() {
        for &v in tri {
            if let Some(&other) = by_point.get(&v) {
                let (a, b) = (root(&mut parent, t), root(&mut parent, other));
                parent[a] = b;
            } else {
                by_point.insert(v, t);
            }
        }
    }
    let mut ids: std::collections::HashMap<usize, u32> = std::collections::HashMap::new();
    (0..n)
        .map(|t| {
            let r = root(&mut parent, t);
            let next = ids.len() as u32;
            *ids.entry(r).or_insert(next)
        })
        .collect()
}

/// The bodies of a STEP or mesh file. `resolve` finds files beside a
/// `.gltf`.
pub fn read(
    format: Format,
    bytes: &[u8],
    resolve: &dyn Fn(&str) -> Option<Vec<u8>>,
    options: &MeshOptions,
) -> Result<Read, CoreError> {
    match format.holds() {
        Holds::Solids => {
            // IGES is turned into the STEP the kernel reads.
            let turned;
            let mut left = Vec::new();
            let bytes = if format == Format::Iges {
                let (step, skipped) = shapeit_io::iges::to_step(bytes).map_err(from_io)?;
                (turned, left) = (step, skipped);
                turned.as_bytes()
            } else {
                bytes
            };
            let read = shapeit_core::exchange::read_step(bytes)?;
            left.extend(read.skipped);
            let mut out = Read {
                skipped: left,
                ..Read::default()
            };
            for (i, body) in read.bodies.iter().enumerate() {
                let name = format!("STEP {}", i + 1);
                let text = shapeit_core::exchange::write_step(&[body], &name)?;
                out.bodies.push(Incoming {
                    name: name.clone(),
                    operation: Operation::Import {
                        name,
                        data: Imported::Step { text },
                    },
                    report: None,
                    surfaces: None,
                });
            }
            Ok(out)
        }
        Holds::Meshes | Holds::Scans => {
            let parts = shapeit_io::read_meshes(format, bytes, resolve).map_err(from_io)?;
            let mut out = Read::default();
            // What of a building could not be read is said too.
            if format == Format::Ifc {
                out.skipped = shapeit_io::ifc_read::read(bytes).map_err(from_io)?.1;
            }
            for (i, part) in parts.iter().enumerate() {
                let name = if part.name.is_empty() {
                    format!("{} {}", format.label(), i + 1)
                } else {
                    part.name.clone()
                };
                match mesh_step(&name, &part.soup, options) {
                    Ok(step) => out.bodies.push(step),
                    Err(e) => out.skipped.push(format!("{name}: {}", e.detail)),
                }
            }
            if out.bodies.is_empty() {
                return Err(invalid(
                    out.skipped
                        .first()
                        .cloned()
                        .unwrap_or_else(|| "the file has no meshes".into()),
                ));
            }
            Ok(out)
        }
        _ => Err(invalid(format!(
            "{} holds no bodies to import",
            format.label()
        ))),
    }
}

/// The shown bodies of another `.shapeit`, to be put in as parts (plan
/// phase 13). They are copied: the other file may change or go.
pub fn insert_document(path: &std::path::Path) -> Result<Read, CoreError> {
    let document = crate::file::load(path).map_err(|e| invalid(e.to_string()))?;
    let mut model = crate::regen::Model::new();
    model.rebuild_all(&document);
    let stem = path
        .file_stem()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    let shown: Vec<_> = model
        .bodies()
        .into_iter()
        .filter(|(id, _)| !document.looks.get(id).is_some_and(|l| l.hidden))
        .collect();
    let one = shown.len() == 1;
    let mut out = Read::default();
    for (i, (id, body)) in shown.into_iter().enumerate() {
        let name = document
            .looks
            .get(&id)
            .map(|l| l.name.clone())
            .filter(|n| !n.is_empty())
            .unwrap_or_else(|| {
                if one {
                    stem.clone()
                } else {
                    format!("{stem} {}", i + 1)
                }
            });
        let data = if body.is_exact() {
            Imported::Step {
                text: shapeit_core::exchange::write_step(&[&body], &name)?,
            }
        } else {
            let mesh = body.mesh(0.01);
            let soup = Soup {
                points: mesh.positions.iter().map(|p| p.map(f64::from)).collect(),
                triangles: mesh.indices.as_chunks::<3>().0.to_vec(),
            };
            let (soup, _) = shapeit_mesh::repair(&soup);
            let faces = shapeit_mesh::segment(&soup, 0.05).faces;
            Imported::mesh(&soup, &faces)
        };
        data.build()?;
        out.bodies.push(Incoming {
            name: name.clone(),
            operation: Operation::Import { name, data },
            report: None,
            surfaces: None,
        });
    }
    if out.bodies.is_empty() {
        return Err(invalid("the document has no shown bodies"));
    }
    Ok(out)
}

/// What an enclosure is built around, from a board read from a file.
pub fn board_shape(
    board: &shapeit_io::board::Board,
) -> Option<shapeit_library::enclosure::BoardShape> {
    use shapeit_io::board::{Edge, Side};
    let (min, max) = board.bounds()?;
    Some(shapeit_library::enclosure::BoardShape {
        min,
        max,
        thickness: board.thickness,
        holes: board
            .holes
            .iter()
            .filter(|h| h.mounting)
            .map(|h| (h.center, h.diameter))
            .collect(),
        openings: board
            .parts
            .iter()
            .filter_map(|p| {
                let (edge, from, to) = match p.edge? {
                    Edge::Left => (0, p.min[1], p.max[1]),
                    Edge::Right => (1, p.min[1], p.max[1]),
                    Edge::Front => (2, p.min[0], p.max[0]),
                    Edge::Back => (3, p.min[0], p.max[0]),
                };
                Some(shapeit_library::enclosure::Opening {
                    edge,
                    from,
                    to,
                    bottom: p.side == Side::Bottom,
                })
            })
            .collect(),
    })
}

/// A scan as a `Scan` step: its points, thinned to [`SCAN_POINTS`].
pub fn scan_step(name: &str, format: Format, bytes: &[u8]) -> Result<Operation, CoreError> {
    let points = match shapeit_io::read_scan(format, bytes).map_err(from_io)? {
        shapeit_io::Scan::Mesh(soup) => soup.points,
        shapeit_io::Scan::Cloud(cloud) => cloud.points,
    };
    if points.is_empty() {
        return Err(invalid("the scan has no points"));
    }
    let step = points.len().div_ceil(SCAN_POINTS).max(1);
    let kept: Vec<[f64; 3]> = points.into_iter().step_by(step).collect();
    if !kept.iter().flatten().all(|v| v.is_finite()) {
        return Err(invalid("a point of the scan is not a number"));
    }
    Ok(Operation::Scan {
        name: name.to_owned(),
        points: pack_points(&kept),
    })
}

/// The points of a scan near a picked point: within `radius` of it.
pub fn near(points: &[[f64; 3]], at: [f64; 3], radius: f64) -> Cloud {
    let r2 = radius * radius;
    let kept: Vec<[f64; 3]> = points
        .iter()
        .filter(|p| (0..3).map(|i| (p[i] - at[i]).powi(2)).sum::<f64>() <= r2)
        .copied()
        .collect();
    let normals = shapeit_mesh::fit::estimate_normals(&kept, 12);
    Cloud {
        points: kept,
        normals,
    }
}

/// An exported STEP file with the document's annotations (PMI) in it; the
/// other formats have no place for them.
pub fn annotate(format: Format, bytes: Vec<u8>, notes: &[([f64; 3], String)]) -> Vec<u8> {
    if format != Format::Step || notes.is_empty() {
        return bytes;
    }
    match String::from_utf8(bytes) {
        Ok(step) => shapeit_core::exchange::with_notes(step, notes).into_bytes(),
        Err(e) => e.into_bytes(),
    }
}

/// The bodies written as `format`. Meshes are made at `tolerance` mm.
pub fn export(
    format: Format,
    bodies: &[(String, &Body)],
    tolerance: f64,
) -> Result<Vec<u8>, CoreError> {
    if bodies.is_empty() {
        return Err(invalid("there is nothing to export"));
    }
    if matches!(format, Format::Step | Format::Iges) {
        let list: Vec<&Body> = bodies.iter().map(|b| b.1).collect();
        let name = bodies.first().map(|b| b.0.as_str()).unwrap_or("ShapeIt");
        let step = shapeit_core::exchange::write_step(&list, name)?;
        return match format {
            Format::Iges => shapeit_io::iges::from_step(&step).map_err(from_io),
            _ => Ok(step.into_bytes()),
        };
    }
    let parts: Vec<Named> = bodies
        .iter()
        .map(|(name, body)| Named {
            name: name.clone(),
            soup: soup_of(body, tolerance),
        })
        .collect();
    shapeit_io::write_meshes(format, &parts).map_err(from_io)
}

/// The sketches of `document` as DXF (a layer each) or SVG (all in one
/// picture), in their own planes' coordinates; with how many there were.
pub fn export_sketches(
    document: &crate::Document,
    format: Format,
) -> Result<(Vec<u8>, usize), CoreError> {
    let sketches: Vec<(String, shapeit_io::Drawing)> = document
        .steps
        .iter()
        .filter(|s| !s.suppressed)
        .filter_map(|s| match &s.operation {
            Operation::Sketch { sketch } => Some((
                format!("S{}", s.id.0),
                shapeit_io::Drawing::from_sketch(sketch),
            )),
            _ => None,
        })
        .filter(|(_, d)| !d.elements.is_empty())
        .collect();
    if sketches.is_empty() {
        return Err(invalid("the document has no sketches to export"));
    }
    let bytes = match format {
        Format::Dxf => {
            let layers: Vec<(&str, &shapeit_io::Drawing)> =
                sketches.iter().map(|(n, d)| (n.as_str(), d)).collect();
            shapeit_io::dxf::write(&layers)
        }
        Format::Svg => {
            let mut all = shapeit_io::Drawing::default();
            for (_, d) in &sketches {
                all.elements.extend(d.elements.iter().cloned());
            }
            shapeit_io::svg::write(&all)
        }
        other => return Err(invalid(format!("{} cannot hold sketches", other.label()))),
    };
    Ok((bytes, sketches.len()))
}

/// The triangles of a body.
pub fn soup_of(body: &Body, tolerance: f64) -> Soup {
    let mesh = body.mesh(tolerance);
    let mut soup = Soup {
        points: mesh.positions.iter().map(|p| p.map(f64::from)).collect(),
        triangles: mesh
            .indices
            .as_chunks::<3>()
            .0
            .iter()
            .map(|c| [c[0], c[1], c[2]])
            .collect(),
    };
    // The display mesh splits points along sharp edges; files want them
    // shared.
    let (welded, _) = shapeit_mesh::repair(&soup);
    if welded.is_closed_manifold() {
        soup = welded;
    }
    soup
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::panic)]
    use super::*;
    use shapeit_core::Primitive;

    fn block() -> Body {
        Primitive::Box {
            size: [20.0, 10.0, 5.0],
        }
        .build([0.0; 3])
        .unwrap()
    }

    #[test]
    fn every_export_format_imports_back_with_its_volume() {
        let body = block();
        for format in Format::EXPORT {
            let bytes = export(format, &[("Block".into(), &body)], 0.01).unwrap();
            let read = read(format, &bytes, &|_| None, &MeshOptions::default()).unwrap();
            assert_eq!(read.bodies.len(), 1, "{format:?}");
            let Operation::Import { data, .. } = &read.bodies[0].operation else {
                panic!()
            };
            let back = data.build().unwrap();
            let v = back.mass_properties(0.01).volume;
            assert!((v - 1000.0).abs() < 1e-2, "{format:?}: {v}");
        }
    }

    #[test]
    fn a_meshed_box_gets_six_flat_faces_and_survives_json() {
        let soup = soup_of(&block(), 0.01);
        let step = mesh_step("box", &soup, &MeshOptions::default()).unwrap();
        assert_eq!(step.surfaces, Some([6, 0, 0, 0, 0]));
        let json = serde_json::to_string(&step.operation).unwrap();
        let back: Operation = serde_json::from_str(&json).unwrap();
        assert_eq!(back, step.operation);
        let Operation::Import { data, .. } = back else {
            panic!()
        };
        assert!(!data.build().unwrap().is_exact());
    }

    #[test]
    fn a_scan_keeps_its_points_and_fits_a_plane() {
        let cloud: Vec<[f64; 3]> = (0..400)
            .map(|i| [f64::from(i % 20), f64::from(i / 20), 3.0])
            .collect();
        let mut ply = b"ply\nformat ascii 1.0\nelement vertex 400\nproperty float x\nproperty float y\nproperty float z\nend_header\n".to_vec();
        for p in &cloud {
            ply.extend(format!("{} {} {}\n", p[0], p[1], p[2]).bytes());
        }
        let Operation::Scan { points, .. } = scan_step("scan", Format::Ply, &ply).unwrap() else {
            panic!()
        };
        let back = unpack_points(&points).unwrap();
        assert_eq!(back.len(), 400);
        let local = near(&back, [10.0, 10.0, 3.0], 5.0);
        let fit = shapeit_mesh::fit::fit(
            shapeit_mesh::Kind::Plane,
            &local.points,
            &local.normals,
            0.01,
        )
        .unwrap();
        let shapeit_mesh::Primitive::Plane { normal, .. } = fit.primitive else {
            panic!()
        };
        assert!(normal[2].abs() > 0.999);
    }

    #[test]
    fn damaged_data_is_an_error_not_a_crash() {
        let bad = Imported::Mesh {
            points: "!!".into(),
            triangles: String::new(),
            faces: String::new(),
        };
        assert!(bad.build().is_err());
        assert!(
            read(
                Format::Stl,
                b"solid x\nendsolid",
                &|_| None,
                &MeshOptions::default()
            )
            .is_err()
        );
        assert!(read(Format::Dxf, b"", &|_| None, &MeshOptions::default()).is_err());
    }
}
