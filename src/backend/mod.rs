//! The geometry kernel that performs the actual modeling operations.
//!
//! The rest of the crate only talks to the types exported here, so the kernel can be exchanged
//! without touching the public API.

mod occt;

pub(crate) use occt::{Region, Solid, deep_copy};
