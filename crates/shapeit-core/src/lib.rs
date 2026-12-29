//! The facade of ShapeIt over its geometry kernel (`kernel/`, a fork of
//! monstertruck). The rest of the program sees bodies, operations, meshes
//! and errors, never kernel types; every kernel call is meant to go through
//! [`isolate::run`] (plan, Д-33).

pub mod body;
mod boss;
pub mod clash;
mod coaxial;
pub mod compare;
pub mod error;
pub mod exchange;
pub mod faces;
mod facets;
pub mod fillet;
pub mod hole;
pub mod isolate;
pub mod loft;
mod logical;
pub mod mate;
pub mod measure;
mod mend;
pub mod mesh;
mod mesh_fillet;
pub mod mold;
mod patches;
mod plates;
mod pockets;
pub mod profile;
pub mod push_pull;
mod rays;
pub mod reshape;
mod seated;
pub mod shell;
pub mod split;
mod store;
mod symmetry;
pub mod thread;

pub use body::{Body, Boolean, Primitive};
pub use error::{CoreError, ErrorKind, Result};
pub use fillet::EdgeProfile;
pub use hole::{Head, Hole};
pub use isolate::Cancel;
pub use mesh::{FaceInfo, MassProperties, Mesh};
pub use mold::{Mold, MoldOptions};
pub use profile::{Extent, Profile};
pub use thread::{RoundWall, Thread, ThreadPlace};
pub mod building;
pub mod route;

#[cfg(test)]
mod tests;
