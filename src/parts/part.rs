use std::sync::Arc;

use super::Solid;

/// A 3D object in space.
pub struct Part {
    /// The solid is shared with the faces of this `Part` and with its clones.
    pub(crate) inner: Option<Arc<Solid>>,
}
impl Part {
    /// Construct a `Part` from a solid, where `None` results in an empty `Part`.
    pub(crate) fn from_solid(solid: Option<Solid>) -> Self {
        Self {
            inner: solid.map(Arc::new),
        }
    }
}
