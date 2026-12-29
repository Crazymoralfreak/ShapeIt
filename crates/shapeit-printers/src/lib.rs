//! Sending a part to the printer (plan Д-19): slicing with PrusaSlicer or
//! OrcaSlicer installed on the computer, and uploading the G-code to
//! OctoPrint, Moonraker (Klipper) or PrusaLink over their HTTP APIs.
//!
//! The address of a printer is the person's own; the API key lives in the
//! system keyring and is given to each call. Nothing here runs unless a
//! person presses a button: there is no polling.

mod send;
mod slicer;

pub use send::{Kind, Printer, Status, send, status};
pub use slicer::{SliceJob, Slicer, find_slicers, slice};

/// Why a print could not be sent.
#[derive(Debug, PartialEq, Eq)]
pub enum Error {
    /// The address is not `http://host[:port]`.
    Address,
    /// A file name that cannot be used.
    Name,
    /// The printer could not be reached.
    Network(String),
    /// It answered with an error: status and what it said.
    Refused(u16, String),
    /// The answer was not what the protocol says.
    Answer(String),
    /// The slicer could not be run or failed.
    Slicer(String),
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Error::Address => write!(f, "the address must look like http://192.168.1.20:7125"),
            Error::Name => write!(f, "the file name cannot be used"),
            Error::Network(e) => write!(f, "the printer cannot be reached: {e}"),
            Error::Refused(s, e) => write!(f, "the printer refused ({s}): {e}"),
            Error::Answer(e) => write!(f, "the printer answered oddly: {e}"),
            Error::Slicer(e) => write!(f, "slicing failed: {e}"),
        }
    }
}

impl std::error::Error for Error {}
