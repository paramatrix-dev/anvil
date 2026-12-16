mod methods;
mod part;
pub mod primitives;
#[allow(dead_code)] // not used before parts are built without OpenCascade
mod solid;

pub use part::Part;
