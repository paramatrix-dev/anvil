use crate::{Error, Part};

impl Part {
    /// Merge this `Part` with another.
    ///
    /// ```rust
    /// use anvil::{Cuboid, point, IntoLength};
    ///
    /// let cuboid1 = Cuboid::from_corners(point!(0, 0, 0), point!(1.m(), 1.m(), 1.m()));
    /// let cuboid2 = Cuboid::from_corners(point!(0.m(), 0.m(), 1.m()), point!(1.m(), 1.m(), 2.m()));
    ///
    /// assert_eq!(
    ///     cuboid1.add(&cuboid2)?,
    ///     Cuboid::from_corners(point!(0, 0, 0), point!(1.m(), 1.m(), 2.m()))
    /// );
    /// # Ok::<(), anvil::Error>(())
    /// ```
    pub fn add(&self, other: &Self) -> Result<Self, Error> {
        Ok(match (&self.inner, &other.inner) {
            (Some(self_inner), Some(other_inner)) => Self::from_solid(self_inner.add(other_inner)?),
            (Some(_), None) => self.clone(),
            (None, Some(_)) => other.clone(),
            (None, None) => self.clone(),
        })
    }
}

#[cfg(test)]
mod tests {
    use core::f64::consts::PI;

    use approx::assert_relative_eq;
    use uom::si::volume::cubic_meter;

    use crate::{Cube, Cuboid, IntoLength, Part, Sphere, point};

    fn volume(part: &Part) -> f64 {
        part.volume().get::<cubic_meter>()
    }

    fn unit_cube_at(x: f64, y: f64, z: f64) -> Part {
        Cuboid::from_corners(
            point!(x.m(), y.m(), z.m()),
            point!((x + 1.).m(), (y + 1.).m(), (z + 1.).m()),
        )
    }

    #[test]
    fn partial_overlap() {
        let union = unit_cube_at(0., 0., 0.)
            .add(&unit_cube_at(0.5, 0.5, 0.5))
            .unwrap();
        assert_relative_eq!(volume(&union), 1.875, max_relative = 1e-9);
    }

    #[test]
    fn partial_overlap_with_coplanar_faces() {
        let union = unit_cube_at(0., 0., 0.)
            .add(&unit_cube_at(0.5, 0., 0.))
            .unwrap();
        assert_eq!(
            union,
            Cuboid::from_corners(point!(0, 0, 0), point!(1.5.m(), 1.m(), 1.m()))
        );
    }

    #[test]
    fn disjoint_parts_keep_both_bodies() {
        let part1 = unit_cube_at(0., 0., 0.);
        let part2 = unit_cube_at(5., 0., 0.);
        let union = part1.add(&part2).unwrap();
        assert_relative_eq!(volume(&union), 2., max_relative = 1e-9);
        assert_eq!(union.intersect(&part1).unwrap(), part1);
        assert_eq!(union.intersect(&part2).unwrap(), part2);
        assert_eq!(union.faces().len(), 12);
    }

    #[test]
    fn touching_on_edge_only() {
        let union = unit_cube_at(0., 0., 0.)
            .add(&unit_cube_at(1., 1., 0.))
            .unwrap();
        assert_relative_eq!(volume(&union), 2., max_relative = 1e-9);
    }

    #[test]
    fn contained_part_changes_nothing() {
        let big = Cube::from_size(2.m());
        let small = Cube::from_size(1.m());
        assert_eq!(big.add(&small).unwrap(), big);
        assert_eq!(small.add(&big).unwrap(), big);
    }

    #[test]
    fn is_commutative() {
        let sphere = Sphere::from_radius(1.m());
        let cube = unit_cube_at(0., 0., 0.);
        assert_eq!(sphere.add(&cube).unwrap(), cube.add(&sphere).unwrap());
    }

    #[test]
    fn volume_follows_inclusion_exclusion() {
        let sphere = Sphere::from_radius(1.m());
        let cube = unit_cube_at(0.25, 0.25, 0.25);
        assert_relative_eq!(
            volume(&sphere.add(&cube).unwrap()),
            volume(&sphere) + volume(&cube) - volume(&sphere.intersect(&cube).unwrap()),
            max_relative = 1e-6
        );
    }

    #[test]
    fn overlapping_spheres() {
        let sphere = Sphere::from_radius(1.m());
        let union = sphere
            .add(&sphere.move_to(point!(1.m(), 0.m(), 0.m())))
            .unwrap();
        let lens_volume = 5. * PI / 12.;
        assert_relative_eq!(
            volume(&union),
            2. * 4. / 3. * PI - lens_volume,
            max_relative = 1e-6
        );
    }

    #[test]
    fn empty_operands() {
        let cube = Cube::from_size(1.m());
        assert_eq!(cube.add(&Part::empty()).unwrap(), cube);
        assert_eq!(Part::empty().add(&cube).unwrap(), cube);
        assert_eq!(Part::empty().add(&Part::empty()).unwrap(), Part::empty());
    }
}
