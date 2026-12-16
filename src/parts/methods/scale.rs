use opencascade_sys::ffi;

use crate::Part;

impl Part {
    /// Return a clone of this `Part` with the size scaled by a factor.
    ///
    /// ```rust
    /// use anvil::{Cuboid, IntoLength};
    ///
    /// let cuboid = Cuboid::from_dim(1.m(), 1.m(), 1.m());
    /// assert_eq!(
    ///     cuboid.scale(2.),
    ///     Cuboid::from_dim(2.m(), 2.m(), 2.m())
    /// )
    /// ```
    pub fn scale(&self, factor: f64) -> Self {
        match &self.inner {
            Some(inner) => {
                let mut transform = ffi::new_transform();
                transform.pin_mut().SetScale(
                    &self.center().expect("shape is not empty").to_occt_point(),
                    factor,
                );
                let mut operation = ffi::BRepBuilderAPI_Transform_ctor(inner, &transform, false);
                Self::from_occt(operation.pin_mut().Shape())
            }
            None => Self { inner: None },
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::{Cuboid, IntoLength, Part, Sphere, point};

    #[test]
    fn center_stays_in_place() {
        let cuboid = Cuboid::from_corners(point!(0, 0, 0), point!(2.m(), 2.m(), 2.m()));
        assert_eq!(
            cuboid.scale(0.5),
            Cuboid::from_corners(
                point!(0.5.m(), 0.5.m(), 0.5.m()),
                point!(1.5.m(), 1.5.m(), 1.5.m())
            )
        )
    }

    #[test]
    fn curved_part() {
        assert_eq!(
            Sphere::from_radius(1.m()).scale(3.),
            Sphere::from_radius(3.m())
        )
    }

    #[test]
    fn empty() {
        assert_eq!(Part::empty().scale(2.), Part::empty())
    }
}
