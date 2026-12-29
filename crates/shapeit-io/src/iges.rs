//! IGES (own code): solids out as a boundary representation (entity 186)
//! and in from it, or from trimmed surfaces (144) sewn together. Both ways
//! go through the STEP text the kernel reads and writes, so the geometry
//! stays exact: planes, lines and rational B-splines.

use crate::{Error, Result};

mod brep;
mod read;
mod step;
mod write;

/// A file of solids as IGES, from the same solids as STEP text.
pub fn from_step(step: &str) -> Result<Vec<u8>> {
    let solids = step::read(step.as_bytes())?;
    if solids.is_empty() {
        return Err(Error::new("there are no bodies to write"));
    }
    write::write(&solids)
}

/// The solids of an IGES file as STEP text, and what of the file was not
/// read.
pub fn to_step(bytes: &[u8]) -> Result<(String, Vec<String>)> {
    let (solids, skipped) = read::read(bytes)?;
    Ok((step::write(&solids), skipped))
}

#[cfg(test)]
mod tests;
