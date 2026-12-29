//! What went wrong in a kernel operation, said so a person can act on it.

use std::fmt;

/// Why an operation produced no body. Each kind has a message and a hint
/// in the translations (`core-error-*` and `core-hint-*`), so the user
/// reads what happened and what to try.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ErrorKind {
    /// The input cannot make a body: a zero or negative size, a radius
    /// larger than the part.
    InvalidInput,
    /// The kernel reported that it cannot do this operation on this
    /// geometry, with a reason.
    Unsupported,
    /// The kernel built something that is not a closed, manifold solid.
    InvalidResult,
    /// The kernel crashed (a panic). The document is not touched.
    Crashed,
    /// The operation ran longer than the time limit.
    TimedOut,
    /// The user stopped it.
    Cancelled,
    /// A cut that takes the whole body: there is nothing to keep.
    NothingLeft,
    /// The step names a body that is not there at that point of the
    /// history: deleted, used up by a boolean, or never made.
    MissingBody,
    /// The face a step was made on is not where the step says: a change
    /// further back has moved or removed it.
    MissingFace,
    /// The walls asked for leave no room for the hollow between them.
    WallTooThick,
}

impl ErrorKind {
    /// Translation id of the sentence saying what happened.
    pub const fn message_key(self) -> &'static str {
        match self {
            Self::InvalidInput => "core-error-invalid-input",
            Self::Unsupported => "core-error-unsupported",
            Self::InvalidResult => "core-error-invalid-result",
            Self::Crashed => "core-error-crashed",
            Self::TimedOut => "core-error-timed-out",
            Self::Cancelled => "core-error-cancelled",
            Self::NothingLeft => "core-error-nothing-left",
            Self::MissingBody => "core-error-missing-body",
            Self::MissingFace => "core-error-missing-face",
            Self::WallTooThick => "core-error-wall-too-thick",
        }
    }

    /// Translation id of the sentence saying what to try.
    pub const fn hint_key(self) -> &'static str {
        match self {
            Self::InvalidInput => "core-hint-invalid-input",
            Self::Unsupported => "core-hint-unsupported",
            Self::InvalidResult => "core-hint-invalid-result",
            Self::Crashed => "core-hint-crashed",
            Self::TimedOut => "core-hint-timed-out",
            Self::Cancelled => "core-hint-cancelled",
            Self::NothingLeft => "core-hint-nothing-left",
            Self::MissingBody => "core-hint-missing-body",
            Self::MissingFace => "core-hint-missing-face",
            Self::WallTooThick => "core-hint-wall-too-thick",
        }
    }
}

/// An operation that produced no body.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CoreError {
    pub kind: ErrorKind,
    /// Technical detail for the problem report: the kernel's own message
    /// or the panic text. English, not shown as the main message.
    pub detail: String,
}

impl CoreError {
    pub fn new(kind: ErrorKind, detail: impl Into<String>) -> Self {
        Self {
            kind,
            detail: detail.into(),
        }
    }
}

impl fmt::Display for CoreError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{:?}: {}", self.kind, self.detail)
    }
}

impl std::error::Error for CoreError {}

pub type Result<T> = std::result::Result<T, CoreError>;
