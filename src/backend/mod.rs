//! The geometry kernel that performs the actual modeling operations.
//!
//! The rest of the crate only talks to the types exported here, so the kernel can be exchanged
//! without touching the public API.

#[cfg(not(feature = "occt"))]
compile_error!("one of the features `builtin` or `occt` has to be enabled");

mod occt;

pub(crate) use occt::{Region, Solid, Surface};

use crate::Edge;

/// A flat area that is enclosed by a closed chain of edges and may contain holes.
///
/// The boundary runs counter-clockwise and the holes run clockwise. Neither of them intersect
/// themselves or each other.
pub(crate) struct Area {
    pub(crate) boundary: Vec<Edge>,
    pub(crate) holes: Vec<Vec<Edge>>,
}
