use crate::backend::Surface;

/// A 2D surface that has a clear bound.
#[derive(Clone)]
pub struct Face(pub(crate) Surface);
