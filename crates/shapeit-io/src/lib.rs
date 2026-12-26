//! Files in and out (phase 7). Meshes: STL, OBJ, PLY, 3MF, glTF/GLB.
//! Scans: PLY and E57 point clouds (Д-37). Drawings: DXF and SVG, and
//! pictures traced into curves (Д-12). Boards for an enclosure: KiCad and
//! IDF (Д-3). STEP of exact bodies lives in `shapeit_core::exchange`,
//! next to the kernel.
//!
//! Every reader takes bytes, never panics, refuses with a sentence a person
//! can act on, and has a size limit so a hostile file cannot take all the
//! memory. Every writer gives the same bytes for the same input.

pub mod board;
pub mod drawing;
pub mod dxf;
pub mod e57;
pub mod gltf;
pub mod ifc;
pub mod ifc_read;
pub mod iges;
pub mod obj;
mod part21;
pub mod pdf;
pub mod ply;
pub mod slicer;
pub mod stl;
pub mod svg;
pub mod threemf;
pub mod trace;

use serde::{Deserialize, Serialize};
use shapeit_mesh::{Cloud, Soup};

pub use drawing::{Drawing, Element, Label, LineKind, SheetSource};

/// The most triangles a mesh file may hold.
pub const MAX_TRIANGLES: usize = 50_000_000;
/// The most points a scan may hold.
pub const MAX_POINTS: usize = 100_000_000;
/// The largest entry of a ZIP-based file after unpacking.
pub const MAX_ENTRY: usize = 1 << 30;

/// Why a file could not be read or written.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Error(pub String);

impl Error {
    pub fn new(message: impl Into<String>) -> Self {
        Self(message.into())
    }
    fn too_large(n: usize) -> Self {
        Self(format!("the file is too large to open ({n} items)"))
    }
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for Error {}

pub type Result<T> = std::result::Result<T, Error>;

/// A mesh with a name: one part of a file.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Named {
    pub name: String,
    pub soup: Soup,
}

/// What a scan file holds.
#[derive(Clone, Debug, PartialEq)]
pub enum Scan {
    Mesh(Soup),
    Cloud(Cloud),
}

/// The kinds of file ShapeIt reads or writes.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Format {
    Shapeit,
    Step,
    Stl,
    Obj,
    Ply,
    ThreeMf,
    Glb,
    Gltf,
    E57,
    Dxf,
    Svg,
    Png,
    Jpeg,
    Bmp,
    KicadPcb,
    Idf,
    Ifc,
    Iges,
}

/// What a format holds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Holds {
    Document,
    /// Exact bodies (STEP).
    Solids,
    Meshes,
    /// Meshes or point clouds.
    Scans,
    Drawing,
    Picture,
    Board,
}

impl Format {
    pub const ALL: [Format; 18] = [
        Format::Shapeit,
        Format::Step,
        Format::Stl,
        Format::Obj,
        Format::Ply,
        Format::ThreeMf,
        Format::Glb,
        Format::Gltf,
        Format::E57,
        Format::Dxf,
        Format::Svg,
        Format::Png,
        Format::Jpeg,
        Format::Bmp,
        Format::KicadPcb,
        Format::Idf,
        Format::Ifc,
        Format::Iges,
    ];

    /// The file name extensions, the usual one first.
    pub fn extensions(self) -> &'static [&'static str] {
        match self {
            Format::Shapeit => &["shapeit"],
            Format::Step => &["step", "stp"],
            Format::Stl => &["stl"],
            Format::Obj => &["obj"],
            Format::Ply => &["ply"],
            Format::ThreeMf => &["3mf"],
            Format::Glb => &["glb"],
            Format::Gltf => &["gltf"],
            Format::E57 => &["e57"],
            Format::Dxf => &["dxf"],
            Format::Svg => &["svg"],
            Format::Png => &["png"],
            Format::Jpeg => &["jpg", "jpeg"],
            Format::Bmp => &["bmp"],
            Format::KicadPcb => &["kicad_pcb"],
            Format::Idf => &["emn", "brd", "bdf", "idb"],
            Format::Ifc => &["ifc"],
            Format::Iges => &["igs", "iges"],
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Format::Shapeit => "ShapeIt",
            Format::Step => "STEP",
            Format::Stl => "STL",
            Format::Obj => "OBJ",
            Format::Ply => "PLY",
            Format::Ifc => "IFC",
            Format::Iges => "IGES",
            Format::ThreeMf => "3MF",
            Format::Glb => "glTF (GLB)",
            Format::Gltf => "glTF",
            Format::E57 => "E57",
            Format::Dxf => "DXF",
            Format::Svg => "SVG",
            Format::Png => "PNG",
            Format::Jpeg => "JPEG",
            Format::Bmp => "BMP",
            Format::KicadPcb => "KiCad PCB",
            Format::Idf => "IDF",
        }
    }

    pub fn holds(self) -> Holds {
        match self {
            Format::Shapeit => Holds::Document,
            Format::Step | Format::Iges => Holds::Solids,
            Format::Stl
            | Format::Obj
            | Format::ThreeMf
            | Format::Glb
            | Format::Gltf
            | Format::Ifc => Holds::Meshes,
            Format::Ply | Format::E57 => Holds::Scans,
            Format::Dxf | Format::Svg => Holds::Drawing,
            Format::Png | Format::Jpeg | Format::Bmp => Holds::Picture,
            Format::KicadPcb | Format::Idf => Holds::Board,
        }
    }

    /// The format of a file by its name.
    pub fn of_path(path: &std::path::Path) -> Option<Format> {
        let ext = path.extension()?.to_str()?.to_ascii_lowercase();
        Format::ALL
            .into_iter()
            .find(|f| f.extensions().contains(&ext.as_str()))
    }

    /// The formats bodies can be exported to.
    pub const EXPORT: [Format; 7] = [
        Format::Step,
        Format::Iges,
        Format::Stl,
        Format::ThreeMf,
        Format::Obj,
        Format::Glb,
        Format::Ply,
    ];
    /// The formats a sketch can be exported to.
    pub const SKETCH_EXPORT: [Format; 2] = [Format::Dxf, Format::Svg];
}

/// The meshes of a mesh file of `format` (`resolve` finds files beside a
/// `.gltf`).
pub fn read_meshes(
    format: Format,
    bytes: &[u8],
    resolve: &dyn Fn(&str) -> Option<Vec<u8>>,
) -> Result<Vec<Named>> {
    match format {
        Format::Stl => stl::read(bytes).map(|soup| {
            vec![Named {
                name: String::new(),
                soup,
            }]
        }),
        Format::Obj => obj::read(bytes),
        Format::Ifc => ifc_read::read(bytes).map(|(parts, _)| parts),
        Format::ThreeMf => threemf::read(bytes),
        Format::Glb | Format::Gltf => gltf::read(bytes, resolve),
        Format::Ply => match ply::read(bytes)? {
            Scan::Mesh(soup) => Ok(vec![Named {
                name: String::new(),
                soup,
            }]),
            Scan::Cloud(_) => Err(Error::new(
                "this PLY holds points, not a mesh: open it as a scan",
            )),
        },
        other => Err(Error::new(format!(
            "{} is not a mesh format",
            other.label()
        ))),
    }
}

/// The meshes written as `format`.
pub fn write_meshes(format: Format, parts: &[Named]) -> Result<Vec<u8>> {
    match format {
        Format::Stl => Ok(stl::write(parts)),
        Format::Obj => Ok(obj::write(parts)),
        Format::ThreeMf => threemf::write(parts),
        Format::Glb => Ok(gltf::write(parts)),
        Format::Ply => {
            let mut all = Soup::default();
            for p in parts {
                let base = all.points.len() as u32;
                all.points.extend(&p.soup.points);
                all.triangles
                    .extend(p.soup.triangles.iter().map(|t| t.map(|v| v + base)));
            }
            Ok(ply::write(&all))
        }
        other => Err(Error::new(format!("{} cannot hold meshes", other.label()))),
    }
}

/// A scan: a PLY or OBJ mesh, or a PLY or E57 point cloud.
pub fn read_scan(format: Format, bytes: &[u8]) -> Result<Scan> {
    match format {
        Format::Ply => ply::read(bytes),
        Format::E57 => e57::read(bytes).map(Scan::Cloud),
        Format::Obj | Format::Stl => {
            let parts = read_meshes(format, bytes, &|_| None)?;
            let mut all = Soup::default();
            for p in parts {
                let base = all.points.len() as u32;
                all.points.extend(p.soup.points);
                all.triangles
                    .extend(p.soup.triangles.iter().map(|t| t.map(|v| v + base)));
            }
            Ok(Scan::Mesh(all))
        }
        other => Err(Error::new(format!(
            "{} is not a scan format",
            other.label()
        ))),
    }
}

/// A drawing sheet from a DXF or vector PDF file, by its first bytes.
pub fn read_sheet(bytes: &[u8]) -> Result<SheetSource> {
    if bytes.starts_with(b"%PDF") {
        pdf::read_sheet(bytes)
    } else if bytes.starts_with(b"AC10") {
        Err(Error::new(
            "DWG is not read: save the drawing as DXF in the program that made it",
        ))
    } else {
        dxf::read_sheet(bytes)
    }
}

/// A drawing from a DXF or SVG file.
pub fn read_drawing(format: Format, bytes: &[u8]) -> Result<Drawing> {
    match format {
        Format::Dxf => dxf::read(bytes),
        Format::Svg => svg::read(bytes),
        other => Err(Error::new(format!(
            "{} is not a drawing format",
            other.label()
        ))),
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// A tetrahedron facing out.
    pub fn tetra() -> Named {
        Named {
            name: "Tetra".into(),
            soup: Soup {
                points: vec![
                    [0.0, 0.0, 0.0],
                    [10.0, 0.0, 0.0],
                    [0.0, 10.0, 0.0],
                    [0.0, 0.0, 10.0],
                ],
                triangles: vec![[0, 2, 1], [0, 1, 3], [0, 3, 2], [1, 2, 3]],
            },
        }
    }

    #[test]
    fn formats_by_name() {
        let f = |n: &str| Format::of_path(std::path::Path::new(n));
        assert_eq!(f("Деталь 1.STP"), Some(Format::Step));
        assert_eq!(f("board.kicad_pcb"), Some(Format::KicadPcb));
        assert_eq!(f("x.unknown"), None);
        for format in Format::EXPORT {
            assert_ne!(format.holds(), Holds::Picture);
        }
    }

    #[test]
    fn every_mesh_writer_is_read_back() {
        for format in [
            Format::Stl,
            Format::Obj,
            Format::ThreeMf,
            Format::Glb,
            Format::Ply,
        ] {
            let bytes = write_meshes(format, &[tetra()]).unwrap_or_default();
            let back = read_meshes(format, &bytes, &|_| None).unwrap_or_default();
            let (fixed, report) = shapeit_mesh::repair(&back[0].soup);
            assert!(report.closed, "{format:?}");
            assert!((fixed.volume() - 1000.0 / 6.0).abs() < 1e-3, "{format:?}");
        }
    }
}
