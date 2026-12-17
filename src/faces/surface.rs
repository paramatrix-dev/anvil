use crate::{Angle, Axis, Dir, Length, Point, core::tolerance::COINCIDENCE};

/// An unbounded surface in 3D space that a `Face` is cut out of.
///
/// Every surface has a natural side its normals point to: the side the normal of a plane points
/// to and the outside of cylinders and spheres.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Surface {
    /// A flat surface through a point.
    Plane { origin: Point<3>, normal: Dir<3> },
    /// All points with the same distance to an axis.
    Cylinder { axis: Axis<3>, radius: Length },
    /// All points with the same distance to a center.
    Sphere { center: Point<3>, radius: Length },
}
impl Surface {
    /// Return the distance of a point to this `Surface`, which is negative on the side the
    /// normals point away from.
    pub(crate) fn distance_to(&self, point: Point<3>) -> Length {
        match *self {
            Self::Plane { origin, normal } => (point - origin).along(normal),
            Self::Cylinder { axis, radius } => radial_offset(axis, point).norm() - radius,
            Self::Sphere { center, radius } => point.distance_to(center) - radius,
        }
    }

    /// Return true if a point lies on this `Surface`.
    pub(crate) fn contains(&self, point: Point<3>) -> bool {
        self.distance_to(point).abs() < COINCIDENCE
    }

    /// Return the normal of this `Surface` at the location closest to a point.
    ///
    /// Points on the axis of a cylinder or at the center of a sphere have no closest location, so
    /// `None` is returned for them.
    pub(crate) fn normal_at(&self, point: Point<3>) -> Option<Dir<3>> {
        match *self {
            Self::Plane { normal, .. } => Some(normal),
            Self::Cylinder { axis, .. } => radial_offset(axis, point)
                .direction_from(Point::<3>::origin())
                .ok(),
            Self::Sphere { center, .. } => point.direction_from(center).ok(),
        }
    }

    /// Return this `Surface` moved by a displacement.
    pub(crate) fn translated(&self, displacement: Point<3>) -> Self {
        self.mapped(|point| point + displacement, |direction| direction, 1.)
    }

    /// Return this `Surface` rotated around an axis following the right-hand-rule.
    pub(crate) fn rotated_around(&self, axis: Axis<3>, angle: Angle) -> Self {
        self.mapped(
            |point| point.rotated_around(axis, angle),
            |direction| direction.rotated_around(axis.direction, angle),
            1.,
        )
    }

    /// Return this `Surface` scaled by a factor relative to a fixed point.
    ///
    /// Negative factors mirror the surface through the fixed point, which also mirrors the
    /// normals.
    pub(crate) fn scaled(&self, fixed_point: Point<3>, factor: f64) -> Self {
        self.mapped(
            |point| fixed_point + (point - fixed_point) * factor,
            |direction| {
                if factor < 0. {
                    direction.reversed()
                } else {
                    direction
                }
            },
            factor.abs(),
        )
    }

    fn mapped(
        &self,
        map_point: impl Fn(Point<3>) -> Point<3>,
        map_direction: impl Fn(Dir<3>) -> Dir<3>,
        size_factor: f64,
    ) -> Self {
        match *self {
            Self::Plane { origin, normal } => Self::Plane {
                origin: map_point(origin),
                normal: map_direction(normal),
            },
            Self::Cylinder { axis, radius } => Self::Cylinder {
                axis: Axis::<3>::new(map_point(axis.origin), map_direction(axis.direction)),
                radius: radius * size_factor,
            },
            Self::Sphere { center, radius } => Self::Sphere {
                center: map_point(center),
                radius: radius * size_factor,
            },
        }
    }
}

/// Return the displacement from the closest location on an axis to a point.
fn radial_offset(axis: Axis<3>, point: Point<3>) -> Point<3> {
    let from_origin = point - axis.origin;
    from_origin - axis.direction * from_origin.along(axis.direction)
}

#[cfg(test)]
mod tests {
    use approx::assert_abs_diff_eq;

    use super::*;
    use crate::{IntoAngle, IntoLength, dir, point};

    fn plane() -> Surface {
        Surface::Plane {
            origin: point!(0.m(), 0.m(), 1.m()),
            normal: dir!(0, 0, 1),
        }
    }

    fn cylinder() -> Surface {
        Surface::Cylinder {
            axis: Axis::<3>::new(point!(1.m(), 0.m(), 0.m()), dir!(0, 0, 1)),
            radius: 2.m(),
        }
    }

    fn sphere() -> Surface {
        Surface::Sphere {
            center: point!(1.m(), 1.m(), 1.m()),
            radius: 2.m(),
        }
    }

    #[test]
    fn distance_to_plane_is_signed() {
        assert_eq!(plane().distance_to(point!(5.m(), 5.m(), 3.m())), 2.m());
        assert_eq!(plane().distance_to(point!(5.m(), 5.m(), 0.m())), -1.m());
    }

    #[test]
    fn distance_to_cylinder_is_signed() {
        assert_eq!(cylinder().distance_to(point!(4.m(), 0.m(), 7.m())), 1.m());
        assert_eq!(cylinder().distance_to(point!(1.m(), 0.m(), 7.m())), -2.m());
    }

    #[test]
    fn distance_to_sphere_is_signed() {
        assert_eq!(sphere().distance_to(point!(1.m(), 1.m(), 4.m())), 1.m());
        assert_eq!(sphere().distance_to(point!(1.m(), 1.m(), 1.m())), -2.m());
    }

    #[test]
    fn contains_points_on_the_surface() {
        assert!(plane().contains(point!(3.m(), -4.m(), 1.m())));
        assert!(!plane().contains(point!(3.m(), -4.m(), 1.001.m())));
        assert!(cylinder().contains(point!(1.m(), 2.m(), -9.m())));
        assert!(!cylinder().contains(point!(1.m(), 2.001.m(), -9.m())));
        assert!(sphere().contains(point!(3.m(), 1.m(), 1.m())));
        assert!(!sphere().contains(point!(3.001.m(), 1.m(), 1.m())));
    }

    #[test]
    fn normals_point_to_the_natural_side() {
        assert_eq!(
            plane().normal_at(point!(3.m(), 3.m(), 3.m())),
            Some(dir!(0, 0, 1))
        );
        assert_eq!(
            cylinder().normal_at(point!(1.m(), -5.m(), 3.m())),
            Some(dir!(0, -1, 0))
        );
        assert_eq!(
            sphere().normal_at(point!(0.m(), 1.m(), 1.m())),
            Some(dir!(-1, 0, 0))
        );
    }

    #[test]
    fn normals_do_not_exist_on_axis_and_center() {
        assert_eq!(cylinder().normal_at(point!(1.m(), 0.m(), 3.m())), None);
        assert_eq!(sphere().normal_at(point!(1.m(), 1.m(), 1.m())), None);
    }

    #[test]
    fn translated() {
        let moved = cylinder().translated(point!(1.m(), 2.m(), 3.m()));
        assert!(moved.contains(point!(4.m(), 2.m(), 0.m())));
        assert!(!moved.contains(point!(3.m(), 0.m(), 0.m())));
    }

    #[test]
    fn rotated_around() {
        let axis = Axis::<3>::new(point!(0, 0, 0), dir!(1, 0, 0));
        let rotated = plane().rotated_around(axis, 90.deg());
        assert!(rotated.contains(point!(7.m(), -1.m(), 7.m())));
        let normal = rotated.normal_at(point!(0, 0, 0)).unwrap();
        assert_abs_diff_eq!(normal, dir!(0, -1, 0));
    }

    #[test]
    fn scaled() {
        let scaled = sphere().scaled(point!(0, 0, 0), 2.);
        assert_eq!(
            scaled,
            Surface::Sphere {
                center: point!(2.m(), 2.m(), 2.m()),
                radius: 4.m()
            }
        );
    }

    #[test]
    fn scaled_by_negative_factor_mirrors_normals() {
        let mirrored = plane().scaled(point!(0, 0, 0), -1.);
        assert_eq!(
            mirrored,
            Surface::Plane {
                origin: point!(0.m(), 0.m(), -1.m()),
                normal: dir!(0, 0, -1)
            }
        );
        let mirrored = sphere().scaled(point!(0, 0, 0), -1.);
        assert_eq!(
            mirrored,
            Surface::Sphere {
                center: point!(-1.m(), -1.m(), -1.m()),
                radius: 2.m()
            }
        );
    }
}
