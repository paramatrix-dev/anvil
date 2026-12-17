use crate::{Length, Part, core::is_zero, parts::Solid};

/// Builder for a spherical `Part`.
///
/// While the `Sphere` struct itself is not used, its constructor methods like `Sphere::from_radius()`
/// can be used to build this primitive `Part`.
#[derive(Debug, PartialEq, Clone)]
pub struct Sphere;
impl Sphere {
    /// Construct a centered spherical `Part` from a given radius.
    ///
    /// # Example
    /// ```rust
    /// use anvil::{Sphere, IntoLength, Point, Part};
    /// use uom::si::volume::cubic_meter;
    /// use uom::si::f64::Volume;
    /// use approx::assert_relative_eq;
    ///
    /// let part = Sphere::from_radius(1.m());
    /// assert_eq!(part.center(), Ok(Point::<3>::origin()));
    /// assert_relative_eq!(
    ///     part.volume().value,
    ///     Volume::new::<cubic_meter>(4.188790204786391).value,
    ///     max_relative = 1e-12
    /// );
    /// ```
    pub fn from_radius(radius: Length) -> Part {
        if is_zero(&[radius]) {
            return Part::empty();
        }

        Part::from_solid(Solid::sphere(radius))
    }
    /// Construct a centered spherical `Part` from a given diameter.
    ///
    /// # Example
    /// ```rust
    /// use anvil::{Sphere, IntoLength, Point, Part};
    /// use uom::si::volume::cubic_meter;
    /// use uom::si::f64::Volume;
    /// use approx::assert_relative_eq;
    ///
    /// let part = Sphere::from_diameter(1.m());
    /// assert_eq!(part.center(), Ok(Point::<3>::origin()));
    /// assert_relative_eq!(
    ///     part.volume().value,
    ///     Volume::new::<cubic_meter>(0.5235987755982989).value,
    ///     max_relative = 1e-12
    /// );
    /// ```
    pub fn from_diameter(diameter: Length) -> Part {
        Self::from_radius(diameter / 2.)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::IntoLength;

    #[test]
    fn from_radius_empty() {
        assert_eq!(Sphere::from_radius(0.m()), Part::empty())
    }

    #[test]
    fn from_diameter_empty() {
        assert_eq!(Sphere::from_diameter(0.m()), Part::empty())
    }
}
