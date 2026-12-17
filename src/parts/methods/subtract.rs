use crate::{Error, Part};

impl Part {
    /// Return a copy of this `Part` with the intersection of another removed.
    ///
    /// ```rust
    /// use anvil::{Cuboid, IntoLength, point};
    ///
    /// let cuboid1 = Cuboid::from_corners(point!(0, 0, 0), point!(1.m(), 1.m(), 2.m()));
    /// let cuboid2 = Cuboid::from_corners(point!(0.m(), 0.m(), 1.m()), point!(1.m(), 1.m(), 2.m()));
    /// assert_eq!(
    ///     cuboid1.subtract(&cuboid2)?,
    ///     Cuboid::from_corners(point!(0, 0, 0), point!(1.m(), 1.m(), 1.m()))
    /// );
    /// # Ok::<(), anvil::Error>(())
    /// ```
    pub fn subtract(&self, other: &Self) -> Result<Self, Error> {
        Ok(match (&self.inner, &other.inner) {
            (Some(self_inner), Some(other_inner)) => {
                Self::from_solid(self_inner.subtract(other_inner)?)
            }
            (Some(_), None) => self.clone(),
            (None, _) => Part { inner: None },
        })
    }
}

#[cfg(test)]
mod tests {
    use core::f64::consts::PI;

    use approx::assert_relative_eq;
    use uom::si::volume::cubic_meter;

    use crate::{Cube, Cuboid, Cylinder, Error, IntoLength, Part, Sphere, point};

    fn volume(part: &Part) -> f64 {
        part.volume().get::<cubic_meter>()
    }

    #[test]
    fn non_overlapping_part_changes_nothing() {
        let cube = Cube::from_size(1.m());
        let other = Cuboid::from_corners(point!(5.m(), 5.m(), 5.m()), point!(6.m(), 6.m(), 6.m()));
        assert_eq!(cube.subtract(&other).unwrap(), cube);
    }

    #[test]
    fn enclosing_part_leaves_nothing() {
        let difference = Cube::from_size(1.m())
            .subtract(&Cube::from_size(2.m()))
            .unwrap();
        assert!(difference.is_empty());
        assert!(difference.faces().is_empty());
    }

    #[test]
    fn through_hole() {
        let difference = Cube::from_size(2.m())
            .subtract(&Cylinder::from_radius(0.5.m(), 4.m()))
            .unwrap();
        assert_relative_eq!(volume(&difference), 8. - PI / 2., max_relative = 1e-6);
        assert_eq!(difference.faces().len(), 7);
    }

    #[test]
    fn blind_pocket_flush_with_top() {
        let pocket = Cuboid::from_corners(
            point!(-0.5.m(), -0.5.m(), 0.m()),
            point!(0.5.m(), 0.5.m(), 1.m()),
        );
        let difference = Cube::from_size(2.m()).subtract(&pocket).unwrap();
        assert_relative_eq!(volume(&difference), 7., max_relative = 1e-9);
        assert_eq!(difference.faces().len(), 11);
    }

    #[test]
    fn internal_void() {
        let difference = Cube::from_size(2.m())
            .subtract(&Cube::from_size(1.m()))
            .unwrap();
        assert_relative_eq!(volume(&difference), 7., max_relative = 1e-9);
        assert_eq!(difference.faces().len(), 12);
        assert_eq!(difference.center(), Ok(point!(0, 0, 0)));
    }

    #[test]
    fn tangent_cylinder_with_flush_ends() {
        let difference = Cube::from_size(2.m())
            .subtract(&Cylinder::from_radius(1.m(), 2.m()))
            .unwrap();
        assert_relative_eq!(volume(&difference), 8. - 2. * PI, max_relative = 1e-6);
    }

    #[test]
    fn split_into_two_bodies() {
        let slab = Cuboid::from_dim(1.m(), 4.m(), 4.m());
        let difference = Cube::from_size(3.m()).subtract(&slab).unwrap();
        assert_relative_eq!(volume(&difference), 18., max_relative = 1e-9);
        assert_eq!(difference.faces().len(), 12);
    }

    #[test]
    fn volume_is_reduced_by_intersection() {
        let sphere = Sphere::from_radius(1.m());
        let cube = Cuboid::from_corners(
            point!(0.25.m(), 0.25.m(), 0.25.m()),
            point!(1.25.m(), 1.25.m(), 1.25.m()),
        );
        assert_relative_eq!(
            volume(&sphere.subtract(&cube).unwrap()),
            volume(&sphere) - volume(&sphere.intersect(&cube).unwrap()),
            max_relative = 1e-6
        );
    }

    #[test]
    fn empty_operands() {
        let cube = Cube::from_size(1.m());
        assert_eq!(cube.subtract(&Part::empty()).unwrap(), cube);
        assert_eq!(Part::empty().subtract(&cube).unwrap(), Part::empty());
    }
    #[test]
    fn subtracting_everything_gives_empty_part() {
        let cube = Cube::from_size(1.m());
        assert_eq!(cube.subtract(&cube).unwrap(), Part::empty());
        assert_eq!(
            cube.subtract(&cube).unwrap().center(),
            Err(Error::EmptyPart)
        );
    }
}
