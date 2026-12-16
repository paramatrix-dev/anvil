//! Backend based on the pure Rust kernel truck.

mod convert;
mod region;
mod solid;
mod surface;

pub(crate) use region::Region;
pub(crate) use solid::Solid;
pub(crate) use surface::Surface;
