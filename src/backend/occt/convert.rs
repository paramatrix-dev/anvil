//! Conversions from anvil types to their OpenCascade counterparts.

use cxx::UniquePtr;
use opencascade_sys::ffi;
use uom::si::length::meter;

use crate::{Axis, Dir, Point};

pub(super) fn point(point: Point<3>) -> UniquePtr<ffi::gp_Pnt> {
    ffi::new_point(
        point.x().get::<meter>(),
        point.y().get::<meter>(),
        point.z().get::<meter>(),
    )
}

pub(super) fn vector(vector: Point<3>) -> UniquePtr<ffi::gp_Vec> {
    ffi::new_vec(
        vector.x().get::<meter>(),
        vector.y().get::<meter>(),
        vector.z().get::<meter>(),
    )
}

pub(super) fn direction(dir: Dir<3>) -> UniquePtr<ffi::gp_Dir> {
    ffi::gp_Dir_ctor(dir.x(), dir.y(), dir.z())
}

pub(super) fn axis(axis: Axis<3>) -> UniquePtr<ffi::gp_Ax1> {
    ffi::gp_Ax1_ctor(&point(axis.origin), &direction(axis.direction))
}
