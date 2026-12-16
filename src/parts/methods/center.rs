use opencascade_sys::ffi;
use uom::si::length::meter;

use crate::{Error, Length, Part, Point, point};

impl Part {
    /// Return the center of mass of the `Part`.
    ///
    /// If the `Part` is empty, an `Err(Error::EmptyPart)` is returned.
    ///
    /// ```rust
    /// use anvil::{Cuboid, IntoLength, point};
    ///
    /// let centered_cuboid = Cuboid::from_dim(1.m(), 1.m(), 1.m());
    /// assert_eq!(centered_cuboid.center(), Ok(point!(0, 0, 0)));
    ///
    /// let non_centered_cuboid = Cuboid::from_corners(
    ///     point!(0, 0, 0),
    ///     point!(2.m(), 2.m(), 2.m())
    /// );
    /// assert_eq!(non_centered_cuboid.center(), Ok(point!(1.m(), 1.m(), 1.m())));
    /// ```
    pub fn center(&self) -> Result<Point<3>, Error> {
        match &self.inner {
            Some(inner) => {
                let mut gprops = ffi::GProp_GProps_ctor();
                ffi::BRepGProp_VolumeProperties(inner, gprops.pin_mut());
                let centre_of_mass = ffi::GProp_GProps_CentreOfMass(&gprops);

                Ok(point!(
                    Length::new::<meter>(round(centre_of_mass.X(), 9)),
                    Length::new::<meter>(round(centre_of_mass.Y(), 9)),
                    Length::new::<meter>(round(centre_of_mass.Z(), 9))
                ))
            }
            None => Err(Error::EmptyPart),
        }
    }
}

/// Round a number to a certain number of digits after the decimal point.
fn round(x: f64, n_digits: u8) -> f64 {
    let factor = 10f64.powi(n_digits.into());
    (x * factor).round() / factor
}
#[cfg(test)]
mod tests {
    use approx::assert_relative_eq;

    use crate::{Cuboid, Error, IntoLength, Part, Sphere, point};

    #[test]
    fn centre_at_origin() {
        let cuboid = Cuboid::from_dim(1.m(), 1.m(), 1.m());
        assert_eq!(cuboid.center(), Ok(point!(0, 0, 0)))
    }

    #[test]
    fn centre_not_at_origin() {
        let cuboid = Cuboid::from_corners(point!(0, 0, 0), point!(2.m(), 2.m(), 2.m()));
        assert_eq!(cuboid.center(), Ok(point!(1.m(), 1.m(), 1.m())))
    }
    #[test]
    fn empty() {
        assert_eq!(Part::empty().center(), Err(Error::EmptyPart))
    }
    #[test]
    fn centre_at_fraction_of_meter() {
        let cuboid = Cuboid::from_corners(point!(0, 0, 0), point!(1.m(), 1.m(), 1.m()));
        assert_eq!(cuboid.center(), Ok(point!(0.5.m(), 0.5.m(), 0.5.m())))
    }

    #[test]
    fn centre_of_l_shape() {
        let part = Cuboid::from_corners(point!(0, 0, 0), point!(2.m(), 1.m(), 1.m())).add(
            &Cuboid::from_corners(point!(0.m(), 1.m(), 0.m()), point!(1.m(), 2.m(), 1.m())),
        );
        assert_relative_eq!(
            part.center().unwrap(),
            point!((2.5 / 3.).m(), (2.5 / 3.).m(), 0.5.m()),
            max_relative = 1e-8
        )
    }

    #[test]
    fn centre_of_hemisphere() {
        let hemisphere = Sphere::from_radius(1.m()).intersect(&Cuboid::from_corners(
            point!(-2.m(), -2.m(), 0.m()),
            point!(2.m(), 2.m(), 2.m()),
        ));
        assert_relative_eq!(
            hemisphere.center().unwrap(),
            point!(0.m(), 0.m(), 0.375.m()),
            epsilon = 1e-6
        )
    }
}
