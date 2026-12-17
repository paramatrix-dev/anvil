use crate::Part;

impl PartialEq for Part {
    fn eq(&self, other: &Self) -> bool {
        match (&self.inner, &other.inner) {
            (Some(own), Some(others)) => {
                // most parts that differ are told apart without combining them
                let (volume, other_volume) = (own.volume(), others.volume());
                if (volume - other_volume).abs() > volume.abs().max(other_volume.abs()) * 1e-7 {
                    return false;
                }
                let Ok(intersection) = self.intersect(other) else {
                    return false;
                };

                (intersection.volume() - self.volume()).abs() < intersection.volume() * 1e-7
                    && (intersection.volume() - other.volume()).abs() < intersection.volume() * 1e-7
            }
            (Some(_), None) => false,
            (None, Some(_)) => false,
            (None, None) => true,
        }
    }
}

#[cfg(test)]
mod tests {
    use core::f64::consts::PI;

    use super::*;
    use crate::{
        Axis, Circle, Cube, Cuboid, Cylinder, IntoAngle, IntoLength, Plane, Sphere, point,
    };

    #[test]
    fn eq_both_none() {
        assert_eq!(Part::empty(), Part::empty())
    }

    #[test]
    fn eq_both_cuboid() {
        let cuboid1 = Cuboid::from_dim(1.m(), 1.m(), 1.m());
        let cuboid2 = Cuboid::from_dim(1.m(), 1.m(), 1.m());
        assert_eq!(cuboid1, cuboid2)
    }

    #[test]
    fn neq_both_cuboid() {
        let cuboid1 = Cuboid::from_dim(1.m(), 1.m(), 1.m());
        let cuboid2 = Cuboid::from_dim(2.m(), 2.m(), 2.m());
        assert_ne!(cuboid1, cuboid2)
    }

    #[test]
    fn eq_both_sphere() {
        let sphere1 = Sphere::from_radius(2.m());
        let sphere2 = Sphere::from_radius(2.m());
        assert_eq!(sphere1, sphere2)
    }

    #[test]
    fn neq_both_sphere() {
        let sphere1 = Sphere::from_radius(1.m());
        let sphere2 = Sphere::from_radius(2.m());
        assert_ne!(sphere1, sphere2)
    }
    #[test]
    fn neq_same_volume_different_position() {
        let cuboid1 = Cuboid::from_corners(point!(0, 0, 0), point!(1.m(), 1.m(), 1.m()));
        let cuboid2 =
            Cuboid::from_corners(point!(0.1.m(), 0.m(), 0.m()), point!(1.1.m(), 1.m(), 1.m()));
        assert_ne!(cuboid1, cuboid2)
    }

    #[test]
    fn neq_same_volume_different_shape() {
        let cube = Cube::from_size(1.m());
        let sphere = Sphere::from_radius(f64::cbrt(3. / (4. * PI)).m());
        assert!((cube.volume() - sphere.volume()).abs().value < 1e-9);
        assert_ne!(cube, sphere)
    }

    #[test]
    fn neq_disjoint() {
        let cuboid1 = Cuboid::from_corners(point!(0, 0, 0), point!(1.m(), 1.m(), 1.m()));
        let cuboid2 =
            Cuboid::from_corners(point!(5.m(), 0.m(), 0.m()), point!(6.m(), 1.m(), 1.m()));
        assert_ne!(cuboid1, cuboid2)
    }

    #[test]
    fn eq_same_shape_built_differently() {
        let extruded = Circle::from_radius(1.m())
            .extrude(Plane::xy(), 2.m())
            .unwrap();
        let primitive = Cylinder::from_radius(1.m(), 2.m())
            .move_to(point!(0.m(), 0.m(), 1.m()))
            .rotate_around(Axis::<3>::z(), 30.deg());
        assert_eq!(extruded, primitive)
    }

    #[test]
    fn eq_sphere_rotated_around_its_center() {
        let sphere = Sphere::from_radius(1.m());
        assert_eq!(sphere.rotate_around(Axis::<3>::x(), 37.deg()), sphere)
    }
}
