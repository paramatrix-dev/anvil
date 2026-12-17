use crate::{Axis, Error, IntoAngle, Part};

impl Part {
    /// Create multiple instances of the `Part` spaced evenly around a point.
    ///
    /// ```rust
    /// use anvil::{Axis, Cuboid, IntoAngle, IntoLength, point};
    ///
    /// let cuboid = Cuboid::from_corners(point!(1.m(), 1.m(), 0.m()), point!(2.m(), 2.m(), 1.m()));
    /// assert_eq!(
    ///     cuboid.circular_pattern(Axis::<3>::z(), 4)?,
    ///     cuboid
    ///         .add(&cuboid.rotate_around(Axis::<3>::z(), 90.deg()))?
    ///         .add(&cuboid.rotate_around(Axis::<3>::z(), 180.deg()))?
    ///         .add(&cuboid.rotate_around(Axis::<3>::z(), 270.deg()))?
    /// );
    /// # Ok::<(), anvil::Error>(())
    /// ```
    pub fn circular_pattern(&self, around: Axis<3>, instances: u8) -> Result<Self, Error> {
        let angle_step = 360.deg() / instances as f64;
        let mut new_shape = self.clone();
        let mut angle = 0.rad();
        for _ in 0..instances {
            new_shape = new_shape.add(&self.rotate_around(around, angle))?;
            angle += angle_step;
        }
        Ok(new_shape)
    }
}

#[cfg(test)]
mod tests {
    use approx::assert_relative_eq;
    use uom::si::volume::cubic_meter;

    use crate::{Axis, Cuboid, IntoLength, Part, point};

    #[test]
    fn instances_do_not_overlap() {
        let cube = Cuboid::from_corners(
            point!(2.m(), -0.5.m(), 0.m()),
            point!(3.m(), 0.5.m(), 1.m()),
        );
        let pattern = cube.circular_pattern(Axis::<3>::z(), 12).unwrap();
        assert_relative_eq!(
            pattern.volume().get::<cubic_meter>(),
            12.,
            max_relative = 1e-9
        );
        assert_eq!(pattern.faces().len(), 72);
    }

    #[test]
    fn empty() {
        assert_eq!(
            Part::empty().circular_pattern(Axis::<3>::z(), 4),
            Ok(Part::empty())
        )
    }
}
