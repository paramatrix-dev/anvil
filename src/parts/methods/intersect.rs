use crate::{Error, Part};

impl Part {
    /// Return the `Part` that is created from the overlapping volume between this one and another.
    ///
    /// ```rust
    /// use anvil::{Cuboid, IntoLength};
    ///
    /// let cuboid1 = Cuboid::from_dim(5.m(), 5.m(), 1.m());
    /// let cuboid2 = Cuboid::from_dim(1.m(), 1.m(), 5.m());
    /// assert_eq!(
    ///     cuboid1.intersect(&cuboid2)?,
    ///     Cuboid::from_dim(1.m(), 1.m(), 1.m())
    /// );
    /// # Ok::<(), anvil::Error>(())
    /// ```
    pub fn intersect(&self, other: &Self) -> Result<Self, Error> {
        Ok(match (&self.inner, &other.inner) {
            (Some(self_inner), Some(other_inner)) => {
                Self::from_solid(self_inner.intersect(other_inner)?)
            }
            _ => Part { inner: None },
        })
    }
}

#[cfg(test)]
mod tests {
    use core::f64::consts::PI;

    use approx::assert_relative_eq;
    use uom::si::volume::cubic_meter;

    use crate::{Axis, Cube, Cuboid, Cylinder, Error, IntoAngle, IntoLength, Part, Sphere, point};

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
    fn disjoint_parts() {
        let intersection = unit_cube_at(0., 0., 0.)
            .intersect(&unit_cube_at(5., 5., 5.))
            .unwrap();
        assert!(intersection.is_empty());
        assert_eq!(volume(&intersection), 0.);
    }

    #[test]
    fn parts_touching_on_a_face() {
        let intersection = unit_cube_at(0., 0., 0.)
            .intersect(&unit_cube_at(1., 0., 0.))
            .unwrap();
        assert!(intersection.is_empty());
    }

    #[test]
    fn contained_part_is_returned() {
        let small = Sphere::from_radius(0.5.m());
        assert_eq!(Cube::from_size(2.m()).intersect(&small).unwrap(), small);
    }

    #[test]
    fn is_commutative() {
        let sphere = Sphere::from_radius(1.m());
        let cube = unit_cube_at(0., 0., 0.);
        assert_eq!(
            sphere.intersect(&cube).unwrap(),
            cube.intersect(&sphere).unwrap()
        );
    }

    #[test]
    fn sphere_octant() {
        let octant = Sphere::from_radius(1.m())
            .intersect(&Cuboid::from_corners(
                point!(0, 0, 0),
                point!(2.m(), 2.m(), 2.m()),
            ))
            .unwrap();
        assert_relative_eq!(volume(&octant), PI / 6., max_relative = 1e-6);
    }

    #[test]
    fn rotated_cubes_form_octagonal_prism() {
        let cube = Cube::from_size(1.m());
        let prism = cube
            .intersect(&cube.rotate_around(Axis::<3>::z(), 45.deg()))
            .unwrap();
        assert_relative_eq!(
            volume(&prism),
            2. * (f64::sqrt(2.) - 1.),
            max_relative = 1e-9
        );
        assert_eq!(prism.faces().len(), 10);
    }

    #[test]
    fn perpendicular_cylinders_form_steinmetz_solid() {
        let cylinder = Cylinder::from_radius(1.m(), 4.m());
        let solid = cylinder
            .intersect(&cylinder.rotate_around(Axis::<3>::x(), 90.deg()))
            .unwrap();
        assert_relative_eq!(volume(&solid), 16. / 3., max_relative = 1e-6);
    }

    #[test]
    fn overlapping_spheres_form_lens() {
        let sphere = Sphere::from_radius(1.m());
        let lens = sphere
            .intersect(&sphere.move_to(point!(1.m(), 0.m(), 0.m())))
            .unwrap();
        assert_relative_eq!(volume(&lens), 5. * PI / 12., max_relative = 1e-6);
    }

    #[test]
    fn far_from_origin() {
        let intersection = unit_cube_at(1000., 1000., 1000.)
            .intersect(&unit_cube_at(1000.5, 1000., 1000.))
            .unwrap();
        assert_relative_eq!(volume(&intersection), 0.5, max_relative = 1e-6);
    }

    #[test]
    fn empty_operands() {
        let cube = Cube::from_size(1.m());
        assert_eq!(cube.intersect(&Part::empty()).unwrap(), Part::empty());
        assert_eq!(Part::empty().intersect(&cube).unwrap(), Part::empty());
    }
    #[test]
    fn disjoint_parts_give_empty_part() {
        assert_eq!(
            unit_cube_at(0., 0., 0.)
                .intersect(&unit_cube_at(5., 5., 5.))
                .unwrap(),
            Part::empty()
        );
        assert_eq!(
            unit_cube_at(0., 0., 0.)
                .intersect(&unit_cube_at(1., 0., 0.))
                .unwrap(),
            Part::empty()
        );
    }

    #[test]
    fn round_surfaces_that_touch_in_a_point_are_not_supported() {
        let wide = Cylinder::from_radius(1.m(), 4.m());
        // the thin cylinder touches the wall of the wide one from inside
        let thin = Cylinder::from_radius(0.5.m(), 4.m())
            .rotate_around(Axis::<3>::x(), 90.deg())
            .move_to(point!(0.5.m(), 0.m(), 0.m()));
        assert_eq!(wide.intersect(&thin), Err(Error::UnsupportedCombination));
    }
}
