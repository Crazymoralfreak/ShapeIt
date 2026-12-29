//! Analysis of parts for making them (plan phase 10): how to stand a part
//! on the printer (Д-5), what the print costs and takes (Д-6), filling
//! bodies with lattices (Д-10) and raising a picture as relief (Д-11).
//! Everything works on triangle meshes, millimetres, Z up.

pub mod estimate;
pub mod lattice;
pub mod orient;
pub mod relief;

pub use estimate::{Estimate, Material, Profile, estimate};
pub use lattice::{Lattice, Pattern, fill};
pub use orient::{Orientation, orient};
pub use relief::{Relief, raise};

/// Why an analysis could not be done.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error {
    /// The mesh has no triangles.
    Empty,
    /// The mesh is not closed, so it has no inside.
    Open,
    /// A number is out of the range it can have.
    Range,
    /// The result would be too large to compute.
    TooLarge,
}
