use opencascade_sys::ffi;
use uom::si::angle::radian;

use crate::{Angle, Axis, Part};

impl Part {
    /// Return a clone of this `Part` rotated around an `Axis::<3>`.
    ///
    /// For positive angles, the right-hand-rule applies for the direction of rotation.
    ///
    /// ```rust
    /// use anvil::{Axis, Cuboid, IntoAngle, IntoLength, point};
    ///
    /// let cuboid = Cuboid::from_corners(point!(0, 0, 0), point!(1.m(), 1.m(), 1.m()));
    /// assert_eq!(
    ///     cuboid.rotate_around(Axis::<3>::x(), 90.deg()),
    ///     Cuboid::from_corners(point!(0, 0, 0), point!(1.m(), -1.m(), 1.m()))
    /// )
    /// ```
    pub fn rotate_around(&self, axis: Axis<3>, angle: Angle) -> Self {
        match &self.inner {
            Some(inner) => {
                let mut transform = ffi::new_transform();
                transform
                    .pin_mut()
                    .SetRotation(&axis.to_occt_ax1(), angle.get::<radian>());
                let mut operation = ffi::BRepBuilderAPI_Transform_ctor(inner, &transform, false);
                Self::from_occt(operation.pin_mut().Shape())
            }
            None => Self { inner: None },
        }
    }
}

#[cfg(test)]
mod tests {
    use core::f64::consts::PI;

    use approx::assert_relative_eq;
    use uom::si::volume::cubic_meter;

    use crate::{Axis, Cuboid, Cylinder, IntoAngle, IntoLength, Part, dir, point};

    #[test]
    fn axis_not_through_origin() {
        let cube = Cuboid::from_corners(point!(0, 0, 0), point!(1.m(), 1.m(), 1.m()));
        let axis = Axis::<3>::new(point!(1.m(), 1.m(), 0.m()), dir!(0, 0, 1));
        assert_eq!(
            cube.rotate_around(axis, 180.deg()),
            Cuboid::from_corners(point!(1.m(), 1.m(), 0.m()), point!(2.m(), 2.m(), 1.m()))
        )
    }

    #[test]
    fn diagonal_axis_permutes_dimensions() {
        let axis = Axis::<3>::new(point!(0, 0, 0), dir!(1, 1, 1));
        assert_eq!(
            Cuboid::from_dim(1.m(), 2.m(), 3.m()).rotate_around(axis, 120.deg()),
            Cuboid::from_dim(3.m(), 1.m(), 2.m())
        )
    }

    #[test]
    fn right_hand_rule() {
        let cube = Cuboid::from_corners(point!(1.m(), 0.m(), 0.m()), point!(2.m(), 1.m(), 1.m()));
        assert_eq!(
            cube.rotate_around(Axis::<3>::z(), 90.deg()),
            Cuboid::from_corners(point!(0.m(), 1.m(), 0.m()), point!(-1.m(), 2.m(), 1.m()))
        );
        assert_eq!(
            cube.rotate_around(Axis::<3>::neg_z(), 90.deg()),
            Cuboid::from_corners(point!(0.m(), -1.m(), 0.m()), point!(1.m(), -2.m(), 1.m()))
        );
    }

    #[test]
    fn full_turn_and_back() {
        let part = Cuboid::from_dim(1.m(), 2.m(), 3.m());
        let axis = Axis::<3>::new(point!(1.m(), 0.m(), 0.m()), dir!(1, 2, 3));
        assert_eq!(part.rotate_around(axis, 360.deg()), part);
        assert_eq!(
            part.rotate_around(axis, 37.deg())
                .rotate_around(axis, -37.deg()),
            part
        );
    }

    #[test]
    fn volume_is_preserved() {
        let axis = Axis::<3>::new(point!(1.m(), 0.m(), 0.m()), dir!(1, 2, 3));
        let part = Cylinder::from_radius(1.m(), 2.m()).rotate_around(axis, 37.deg());
        assert_relative_eq!(
            part.volume().get::<cubic_meter>(),
            2. * PI,
            max_relative = 1e-9
        );
    }

    #[test]
    fn empty() {
        assert_eq!(
            Part::empty().rotate_around(Axis::<3>::x(), 90.deg()),
            Part::empty()
        )
    }
}
