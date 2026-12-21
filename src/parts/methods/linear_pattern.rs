use crate::{Axis, Error, Part, Point};

impl Part {
    /// Create multiple instances of the `Part` spaced evenly until a point.
    ///
    /// The original `Part` counts as the first instance and the last instance is centered at
    /// `until`.
    ///
    /// ```rust
    /// use anvil::{Cuboid, IntoLength, point};
    ///
    /// let cuboid = Cuboid::from_dim(1.m(), 1.m(), 1.m());
    /// assert_eq!(
    ///     cuboid.linear_pattern(point!(4.m(), 0.m(), 0.m()), 5)?,
    ///     cuboid
    ///         .add(&cuboid.move_to(point!(1.m(), 0.m(), 0.m())))?
    ///         .add(&cuboid.move_to(point!(2.m(), 0.m(), 0.m())))?
    ///         .add(&cuboid.move_to(point!(3.m(), 0.m(), 0.m())))?
    ///         .add(&cuboid.move_to(point!(4.m(), 0.m(), 0.m())))?
    /// );
    /// # Ok::<(), anvil::Error>(())
    /// ```
    pub fn linear_pattern(&self, until: Point<3>, instances: u8) -> Result<Self, Error> {
        if instances < 2 {
            return Ok(self.clone());
        }
        let start = match self.center() {
            Ok(p) => p,
            Err(_) => return Ok(self.clone()),
        };
        let axis = match Axis::<3>::between(start, until) {
            Ok(axis) => axis,
            Err(_) => return Ok(self.clone()),
        };

        let len_step = start.distance_to(until) / (instances - 1) as f64;
        let mut new_part = self.clone();
        for instance in 1..instances {
            new_part = new_part.add(&self.move_to(axis.point_at(len_step * instance as f64)))?;
        }
        Ok(new_part)
    }
}

#[cfg(test)]
mod tests {
    use approx::assert_relative_eq;
    use uom::si::volume::cubic_meter;

    use crate::{Cube, IntoLength, Part, point};

    #[test]
    fn instances_do_not_overlap() {
        let cube = Cube::from_size(1.m());
        let pattern = cube.linear_pattern(point!(6.m(), 0.m(), 0.m()), 4).unwrap();
        assert_relative_eq!(
            pattern.volume().get::<cubic_meter>(),
            4.,
            max_relative = 1e-9
        );
        assert_eq!(
            pattern,
            cube.add(&cube.move_to(point!(2.m(), 0.m(), 0.m())))
                .unwrap()
                .add(&cube.move_to(point!(4.m(), 0.m(), 0.m())))
                .unwrap()
                .add(&cube.move_to(point!(6.m(), 0.m(), 0.m())))
                .unwrap()
        )
    }

    #[test]
    fn single_instance() {
        let cube = Cube::from_size(1.m());
        assert_eq!(
            cube.linear_pattern(point!(6.m(), 0.m(), 0.m()), 1),
            Ok(cube)
        )
    }

    #[test]
    fn empty() {
        assert_eq!(
            Part::empty().linear_pattern(point!(1.m(), 0.m(), 0.m()), 4),
            Ok(Part::empty())
        )
    }
}
