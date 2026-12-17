mod methods;
mod part;
pub mod primitives;
mod solid;

pub use part::Part;
pub(crate) use solid::{Chart, FaceId, Failure, Solid};
