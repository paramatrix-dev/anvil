//! Backend based on OpenCascade.

mod region;
mod solid;

pub(crate) use region::Region;
pub(crate) use solid::{Solid, deep_copy};
