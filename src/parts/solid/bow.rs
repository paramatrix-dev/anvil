//! The curves next to lines and circles that appear on the maps of surfaces.

use core::f64::consts::TAU;

use crate::{Length, Point, core::tolerance::COINCIDENCE, sketches::Bend};

/// An ellipse as it appears on the map of a surface.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Bow {
    /// An ellipse on the map of a plane.
    ///
    /// The position along it is the angle from `major` towards `minor` at which a point lies
    /// when the ellipse is stretched into a circle.
    Ellipse {
        center: Point<2>,
        major: Point<2>,
        minor: Point<2>,
    },
    /// An ellipse around a cylinder on the map of the cylinder, where it is a wave.
    ///
    /// The position along it is the angle around the axis from the middle of the map, which
    /// rises with the first coordinate unless the wave is mirrored.
    Wave {
        radius: Length,
        /// The second coordinate around which the wave swings.
        middle: Length,
        /// How far the wave is above its middle in the middle of the map.
        cosine: Length,
        /// How far the wave is above its middle a quarter turn after the middle of the map.
        sine: Length,
        mirrored: bool,
    },
}
impl Bow {
    /// Return the first coordinate of a wave at a position if it is one at the position 1.
    fn side(mirrored: bool) -> f64 {
        if mirrored { -1. } else { 1. }
    }
}
impl Bend for Bow {
    fn point_at(&self, position: f64) -> Point<2> {
        match *self {
            Self::Ellipse {
                center,
                major,
                minor,
            } => center + major * position.cos() + minor * position.sin(),
            Self::Wave {
                radius,
                middle,
                cosine,
                sine,
                mirrored,
            } => Point::<2>::new([
                radius * (position * Self::side(mirrored)),
                middle + cosine * position.cos() + sine * position.sin(),
            ]),
        }
    }

    fn position_of(&self, point: Point<2>, near: f64) -> Option<f64> {
        if self.distance_to(point).abs() > COINCIDENCE {
            return None;
        }
        match *self {
            Self::Ellipse {
                center,
                major,
                minor,
            } => {
                let offset = point - center;
                let along_major: f64 = (offset.dot(major) / major.dot(major)).into();
                let along_minor: f64 = (offset.dot(minor) / minor.dot(minor)).into();
                let position = along_minor.atan2(along_major);
                // of all turns that lead to the point, the one that ends closest
                Some(position + ((near - position) / TAU).round() * TAU)
            }
            Self::Wave {
                radius, mirrored, ..
            } => Some((point.x() / radius).value * Self::side(mirrored)),
        }
    }

    fn distance_to(&self, point: Point<2>) -> Length {
        match *self {
            Self::Ellipse {
                center,
                major,
                minor,
            } => {
                let offset = point - center;
                let along_major: f64 = (offset.dot(major) / major.dot(major)).into();
                let along_minor: f64 = (offset.dot(minor) / minor.dot(minor)).into();
                // the factor by which the ellipse has to grow to pass through the point
                let growth = along_major.hypot(along_minor);
                if growth < 1e-9 {
                    return -minor.norm();
                }
                let travel = minor * (along_major / growth) - major * (along_minor / growth);
                major.cross(minor).abs() / travel.norm() * (growth - 1.)
            }
            Self::Wave {
                radius,
                middle,
                cosine,
                sine,
                mirrored,
            } => {
                let position = (point.x() / radius).value * Self::side(mirrored);
                let height = middle + cosine * position.cos() + sine * position.sin();
                let slope: f64 =
                    ((sine * position.cos() - cosine * position.sin()) / radius).into();
                (point.y() - height) / slope.hypot(1.)
            }
        }
    }

    fn seen_from_behind(&self) -> Self {
        let swap = |point: Point<2>| Point::<2>::new([-point.x(), point.y()]);
        match *self {
            Self::Ellipse {
                center,
                major,
                minor,
            } => Self::Ellipse {
                center: swap(center),
                major: swap(major),
                minor: swap(minor),
            },
            Self::Wave {
                radius,
                middle,
                cosine,
                sine,
                mirrored,
            } => Self::Wave {
                radius,
                middle,
                cosine,
                sine,
                mirrored: !mirrored,
            },
        }
    }
}

#[cfg(test)]
mod tests {
    use core::f64::consts::PI;

    use approx::{assert_abs_diff_eq, assert_relative_eq};

    use super::*;
    use crate::{IntoLength, point};

    fn ellipse() -> Bow {
        Bow::Ellipse {
            center: point!(1.m(), 1.m()),
            major: point!(2.m(), 0.m()),
            minor: point!(0.m(), 1.m()),
        }
    }

    fn wave() -> Bow {
        Bow::Wave {
            radius: 2.m(),
            middle: 1.m(),
            cosine: 0.5.m(),
            sine: 0.25.m(),
            mirrored: false,
        }
    }

    #[test]
    fn points_keep_their_position() {
        for bow in [
            ellipse(),
            wave(),
            ellipse().seen_from_behind(),
            wave().seen_from_behind(),
        ] {
            for position in [-3., -1., 0., 0.5, 2., 3.] {
                let point = bow.point_at(position);
                assert_abs_diff_eq!(bow.distance_to(point).value, 0., epsilon = 1e-12);
                assert_relative_eq!(
                    bow.position_of(point, position).unwrap(),
                    position,
                    max_relative = 1e-9
                );
            }
        }
    }

    #[test]
    fn position_on_an_ellipse_is_the_closest_turn() {
        let point = ellipse().point_at(1.);
        assert_relative_eq!(ellipse().position_of(point, 6.).unwrap(), 1. + 2. * PI);
        assert_relative_eq!(ellipse().position_of(point, -6.).unwrap(), 1. - 2. * PI);
    }

    #[test]
    fn distance_next_to_the_curve() {
        assert_relative_eq!(
            ellipse().distance_to(point!(3.001.m(), 1.m())).value,
            1e-3,
            max_relative = 1e-9
        );
        assert_relative_eq!(
            ellipse().distance_to(point!(1.m(), 1.999.m())).value,
            -1e-3,
            max_relative = 1e-9
        );
        assert_eq!(ellipse().position_of(point!(3.001.m(), 1.m()), 0.), None);
        assert_relative_eq!(
            wave().distance_to(point!(0.m(), 1.501.m())).value,
            1e-3 / 0.125f64.hypot(1.),
            max_relative = 1e-9
        );
        assert_eq!(wave().position_of(point!(0.m(), 1.501.m()), 0.), None);
    }

    #[test]
    fn seen_from_behind_mirrors_the_first_coordinate() {
        for bow in [ellipse(), wave()] {
            let (point, mirrored) = (bow.point_at(0.7), bow.seen_from_behind().point_at(0.7));
            assert_relative_eq!(mirrored.x().value, -point.x().value);
            assert_relative_eq!(mirrored.y().value, point.y().value);
        }
    }
}
