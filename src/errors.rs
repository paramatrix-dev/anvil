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
        match self {
            Self::DisjointSketch => write!(f, "the sketch consists of separate areas"),
            Self::EmptyPart => write!(f, "the part is empty"),
            Self::EmptySketch => write!(f, "the sketch is empty"),
            Self::FailedCombination => {
                write!(f, "combining the parts did not result in a closed part")
            }
            Self::StepWrite(path) => {
                write!(f, "could not write a STEP file to {}", path.display())
            }
            Self::StlWrite(path) => write!(f, "could not write an STL file to {}", path.display()),
            Self::Triangulation => write!(f, "the shape can not be divided into triangles"),
            Self::UnsupportedCombination => {
                write!(f, "the parts meet in a way that is not supported yet")
            }
            Self::VectorsNotOrthogonal(first, second) => {
                write!(
                    f,
                    "the directions {first:?} and {second:?} are not orthogonal"
                )
            }
            Self::ZeroVector => write!(f, "a vector without a length has no direction"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::parts::Failure;

    #[test]
    fn messages_name_what_went_wrong() {
        assert_eq!(Error::EmptyPart.to_string(), "the part is empty");
        assert_eq!(
            Error::StlWrite(PathBuf::from("/tmp/part.stl")).to_string(),
            "could not write an STL file to /tmp/part.stl"
        );
    }

    #[test]
    fn unsupported_combinations_are_told_apart_from_failed_ones() {
        assert_eq!(
            Error::from(Failure::Unsupported),
            Error::UnsupportedCombination
        );
        assert_ne!(
            Error::UnsupportedCombination.to_string(),
            Error::FailedCombination.to_string()
        );
    }
}
