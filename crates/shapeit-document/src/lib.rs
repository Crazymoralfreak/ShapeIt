//! The ShapeIt document: a history of steps, the model rebuilt from it,
//! undo and redo, and `.shapeit` files.

pub mod assembly;
pub mod autosave;
pub mod bim;
pub mod blanks;
pub mod cam;
pub mod commands;
pub mod datums;
pub mod design_table;
pub mod drawing;
mod family;
pub mod features;
pub mod file;
pub mod fix;
pub mod history;
pub mod import;
pub mod model;
pub mod parts;
pub mod perf;
pub mod process;
pub mod proposal;
pub mod regen;
pub mod requirements;
pub mod scripts;
pub mod sheet;
pub mod sketching;
pub mod strength;
pub mod subd;
mod text;
pub mod threads;
pub mod variables;
pub mod variants;
pub mod versions;

pub use file::{FileError, Lock};
pub use history::Editor;
pub use model::{
    BodyLook, Document, Operation, PartKind, Pin, PinPart, PrintRole, Reference, SCHEMA, Scene,
    Step, StepId, Units,
};
pub use regen::{Bodies, Model, StepState, history_of};

#[cfg(test)]
mod tests;
