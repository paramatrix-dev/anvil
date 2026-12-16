use truck_modeling::{Point3, Vector3};
use uom::si::length::meter;

use crate::{Dir, IntoLength, Point};

pub(super) fn point(point: Point<3>) -> Point3 {
    Point3::new(
        point.x().get::<meter>(),
        point.y().get::<meter>(),
        point.z().get::<meter>(),
    )
}

pub(super) fn vector(point: Point<3>) -> Vector3 {
    Vector3::new(
        point.x().get::<meter>(),
        point.y().get::<meter>(),
        point.z().get::<meter>(),
    )
}

pub(super) fn direction(dir: Dir<3>) -> Vector3 {
    Vector3::new(dir.x(), dir.y(), dir.z())
}

pub(super) fn from_point(point: Point3) -> Point<3> {
    Point::<3>::new([point.x.m(), point.y.m(), point.z.m()])
}
