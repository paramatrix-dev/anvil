use crate::backend::Solid;

/// A 3D object in space.
pub struct Part {
    pub(crate) inner: Option<Solid>,
}
impl Part {
    /// Construct a `Part` from a backend solid, where `None` results in an empty `Part`.
    pub(crate) fn from_solid(solid: Option<Solid>) -> Self {
        Self { inner: solid }
    }
}
