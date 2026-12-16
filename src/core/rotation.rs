//! Rotations in 3D space.

use std::ops::{Add, Mul};

use crate::{Angle, Axis, Dir, Point};

/// Rotate a vector around a direction following the right-hand-rule.
///
/// This is Rodrigues' rotation formula, written for any quantity so lengths keep their unit.
fn rotate<T>(vector: [T; 3], around: Dir<3>, angle: Angle) -> [T; 3]
where
    T: Copy + Add<Output = T> + Mul<f64, Output = T>,
{
    let [kx, ky, kz] = around.components();
    let [x, y, z] = vector;
    let sin: f64 = angle.sin().into();
    let cos: f64 = angle.cos().into();

    let along = x * kx + y * ky + z * kz;
    let cross = [z * ky + y * -kz, x * kz + z * -kx, y * kx + x * -ky];
    [
        x * cos + cross[0] * sin + along * (kx * (1. - cos)),
        y * cos + cross[1] * sin + along * (ky * (1. - cos)),
        z * cos + cross[2] * sin + along * (kz * (1. - cos)),
    ]
}

impl Point<3> {
    /// Return this `Point` rotated around an axis following the right-hand-rule.
    pub(crate) fn rotated_around(self, axis: Axis<3>, angle: Angle) -> Self {
        let relative = self - axis.origin;
        let rotated = rotate(
            [relative.x(), relative.y(), relative.z()],
            axis.direction,
            angle,
        );
        axis.origin + Self::new(rotated)
    }
}

impl Dir<3> {
    /// Return this `Dir` rotated around another following the right-hand-rule.
    pub(crate) fn rotated_around(self, around: Dir<3>, angle: Angle) -> Self {
        // a rotation preserves the length, so the result can always be normalized
        Self::try_from(rotate(self.components(), around, angle)).unwrap_or(self)
    }
}

#[cfg(test)]
mod tests {
    use approx::assert_abs_diff_eq;

    use crate::{Axis, IntoAngle, IntoLength, dir, point};

    #[test]
    fn point_follows_right_hand_rule() {
        let rotated = point!(1.m(), 0.m(), 0.m()).rotated_around(Axis::<3>::z(), 90.deg());
        assert_abs_diff_eq!(rotated, point!(0.m(), 1.m(), 0.m()));
    }

    #[test]
    fn point_around_axis_not_through_origin() {
        let axis = Axis::<3>::new(point!(1.m(), 1.m(), 0.m()), dir!(0, 0, 1));
        let rotated = point!(2.m(), 1.m(), 5.m()).rotated_around(axis, 180.deg());
        assert_abs_diff_eq!(rotated, point!(0.m(), 1.m(), 5.m()));
    }

    #[test]
    fn point_around_diagonal_axis_permutes_coordinates() {
        let axis = Axis::<3>::new(point!(0, 0, 0), dir!(1, 1, 1));
        let rotated = point!(1.m(), 2.m(), 3.m()).rotated_around(axis, 120.deg());
        assert_abs_diff_eq!(rotated, point!(3.m(), 1.m(), 2.m()), epsilon = 1e-12);
    }

    #[test]
    fn dir_follows_right_hand_rule() {
        let rotated = dir!(0, 1, 0).rotated_around(dir!(1, 0, 0), 90.deg());
        assert_abs_diff_eq!(rotated, dir!(0, 0, 1));
    }
}
