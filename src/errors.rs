use std::{error::Error as StdError, fmt, path::PathBuf};

use crate::{Dir, parts::Failure};

/// The errors that can occurr.
#[derive(Clone, Debug, PartialEq)]
pub enum Error {
    /// Occurs when a `Sketch` consisting of multiple separate areas is converted to a single `Face`.
    DisjointSketch,

    /// Occurs when a function that requires a non-empty `Part` is called on an empty one.
    EmptyPart,

    /// Occurs when a function that requires a non-empty `Sketch` is called on an empty one.
    EmptySketch,

    /// Occurs when combining two `Part`s results in something that does not enclose a volume.
    ///
    /// This points to a bug in the way the parts are combined and not to a mistake in their
    /// use.
    FailedCombination,

    /// Occurs when a `Part` could not be written to a .step file at a given path.
    StepWrite(PathBuf),

    /// Occurs when a `Part` could not be written to a .stl file at a given path.
    StlWrite(PathBuf),

    /// Occurs when a `Face` or `Part` can not be triangulated.
    Triangulation,

    /// Occurs when two `Part`s are combined that meet in a way that is not supported yet, like
    /// round surfaces that touch each other in a single point.
    UnsupportedCombination,

    /// Occurs when two vectors that are required to be orthogonal, are not.
    VectorsNotOrthogonal(Dir<3>, Dir<3>),

    /// Occurs when an operation that requires a length is performed on a `Dir3D` with a magnitude of zero.
    ZeroVector,
}
impl StdError for Error {}
impl From<Failure> for Error {
    fn from(failure: Failure) -> Self {
        match failure {
            Failure::Unsupported => Self::UnsupportedCombination,
            Failure::Broken(_) => Self::FailedCombination,
        }
    }
}
impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        write!(f, "Under construction")
    }
}
