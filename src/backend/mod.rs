//! The geometry kernel that performs the actual modeling operations.
//!
//! The rest of the crate only talks to the types exported here, so the kernel can be exchanged
//! without touching the public API.

#[cfg(not(any(feature = "occt", feature = "truck")))]
compile_error!("one of the features `builtin`, `occt` or `truck` has to be enabled");

#[cfg(all(feature = "occt", not(feature = "truck")))]
mod occt;
#[cfg(feature = "truck")]
mod truck;

#[cfg(all(feature = "occt", not(feature = "truck")))]
pub(crate) use occt::{Region, Solid, Surface};
#[cfg(feature = "truck")]
pub(crate) use truck::{Region, Solid, Surface};

use crate::Edge;

/// A flat area that is enclosed by a closed chain of edges and may contain holes.
///
/// The boundary runs counter-clockwise and the holes run clockwise. Neither of them intersect
/// themselves or each other.
pub(crate) struct Area {
    pub(crate) boundary: Vec<Edge>,
    pub(crate) holes: Vec<Vec<Edge>>,
}
