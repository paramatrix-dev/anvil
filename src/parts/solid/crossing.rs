//! The curves in which a cylinder passes through another cylinder or a sphere.

use core::f64::consts::{PI, TAU};

use uom::si::length::meter;

use crate::{Axis, Dir, Length, Point, core::tolerance::COINCIDENCE, faces::Surface};

use super::{Unsupported, measure::perpendicular_directions, meet::across};

/// A closed curve in which a cylinder meets another cylinder or a sphere, which is neither a
/// circle nor an ellipse.
///
/// Positions along the curve are angles in radians. Where the cylinder passes through the other
/// surface as a whole, it enters and leaves it in a curve each and the position is the angle
/// around its axis. Where it only dips into the other surface, there is a single curve and the
/// position is an angle around the middle of the dent.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Crossing {
    /// The axis of the cylinder the curve is followed around.
    pub(crate) axis: Axis<3>,
    pub(crate) radius: Length,
    /// The cylinder or sphere that cuts the cylinder.
    pub(crate) cutter: Surface,
    /// Which of two curves this is: the one further along the axis or the other one.
    pub(crate) upper: bool,
    /// True if the curve is followed in the direction of rising positions.
    pub(crate) forward: bool,
}

/// How the cutter limits the cylinder of a crossing along its axis.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Cut {
    Sphere {
        /// How far the origin of the axis is beyond the center of the sphere along the axis.
        along: Length,
        /// The distance of the center of the sphere from the axis.
        aside: Length,
    },
    Cylinder {
        direction: Dir<3>,
        /// The origin of the axis relative to the one of the cutter.
        offset: Point<3>,
        /// The distance between the axes plus the radius of the cutter.
        reach: Length,
    },
}

/// A crossing in the terms in which its points follow from their positions.
///
/// At every angle around the axis, the curve is at the heights `(±√D - b) / q` above the origin
/// of the axis, where `D` is positive within a window of angles around a middle. `D` is the
/// product of a gain that is positive everywhere and of how far the cosine of the angle from
/// the middle is above a threshold.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Law {
    origin: Point<3>,
    along: Dir<3>,
    first: Dir<3>,
    second: Dir<3>,
    radius: Length,
    cut: Cut,
    /// The angle around the axis in the middle of the window.
    middle: f64,
    threshold: f64,
    /// Half of the width of the window, unless it covers all angles.
    width: Option<f64>,
    upper: bool,
}
impl Law {
    /// Return the displacement from the axis to the cylinder at an angle.
    fn outward(&self, angle: f64) -> Point<3> {
        self.first * (self.radius * angle.cos()) + self.second * (self.radius * angle.sin())
    }

    /// Return the divisor `q` of the heights.
    fn scale(&self) -> f64 {
        match self.cut {
            Cut::Sphere { .. } => 1.,
            Cut::Cylinder { direction, .. } => {
                let alignment = self.along.dot(direction);
                1. - alignment * alignment
            }
        }
    }

    /// Return the gain of `D` at an angle in square meters.
    fn gain(&self, angle: f64) -> f64 {
        let radius = self.radius.get::<meter>();
        match self.cut {
            Cut::Sphere { aside, .. } => 2. * radius * aside.get::<meter>(),
            Cut::Cylinder { reach, .. } => {
                let depth = reach.get::<meter>() - radius * (angle - self.middle).cos();
                self.scale() * radius * depth
            }
        }
    }

    /// Return the part `b` of the heights at an angle.
    fn shift(&self, angle: f64) -> Length {
        match self.cut {
            Cut::Sphere { along, .. } => along,
            Cut::Cylinder {
                direction, offset, ..
            } => {
                let from_cutter = offset + self.outward(angle);
                from_cutter.along(self.along)
                    - from_cutter.along(direction) * self.along.dot(direction)
            }
        }
    }

    /// Return the angle around the axis and `±√D` in meters at a position.
    fn root_at(&self, position: f64) -> (f64, f64) {
        match self.width {
            None => {
                let sign = if self.upper { 1. } else { -1. };
                let above = (position - self.middle).cos() - self.threshold;
                (
                    position,
                    sign * (self.gain(position) * above).max(0.).sqrt(),
                )
            }
            Some(width) => {
                // the root is the product of two factors that are zero at one end of the
                // window each, which keeps it precise there
                let angle = self.middle - width * position.cos();
                let (sine, cosine) = (position / 2.).sin_cos();
                let steepness = |share: f64| {
                    if share < 1e-9 {
                        width
                    } else {
                        (width * share).sin() / share
                    }
                };
                let product =
                    2. * self.gain(angle) * steepness(sine * sine) * steepness(cosine * cosine);
                (angle, product.max(0.).sqrt() * sine * cosine)
            }
        }
    }

    fn point_at(&self, position: f64) -> Point<3> {
        let (angle, root) = self.root_at(position);
        let height = (Length::new::<meter>(root) - self.shift(angle)) / self.scale();
        self.origin + self.outward(angle) + self.along * height
    }

    /// Return the position of a point on the curve.
    fn position_of(&self, point: Point<3>) -> Option<f64> {
        let offset = point - self.origin;
        let angle = offset
            .along(self.second)
            .get::<meter>()
            .atan2(offset.along(self.first).get::<meter>());
        let root = (offset.along(self.along) * self.scale() + self.shift(angle)).get::<meter>();
        let position = match self.width {
            None => angle,
            Some(width) => {
                let from_middle = (self.middle - angle + PI).rem_euclid(TAU) - PI;
                let cosine = (from_middle / width).clamp(-1., 1.);
                let steepness = |share: f64| {
                    if share < 1e-9 {
                        width
                    } else {
                        (width * share).sin() / share
                    }
                };
                let product = 2.
                    * self.gain(angle)
                    * steepness((1. - cosine) / 2.)
                    * steepness((1. + cosine) / 2.);
                (2. * root / product.max(f64::MIN_POSITIVE).sqrt()).atan2(cosine)
            }
        };
        (self.point_at(position).distance_to(point) < COINCIDENCE).then_some(position)
    }
}

impl Crossing {
    /// Return the curves in which a cylinder meets another cylinder or a sphere, in the
    /// direction of rising positions.
    ///
    /// The cylinder has to pass through the cutter as a whole or dip into it without going
    /// around it. Surfaces that do not meet result in no curve. Surfaces that touch, that are
    /// both planes or that meet in other kinds of curves are not supported.
    pub(crate) fn between(
        axis: Axis<3>,
        radius: Length,
        cutter: Surface,
    ) -> Result<Vec<Self>, Unsupported> {
        let curve = |upper: bool| Self {
            axis,
            radius,
            cutter,
            upper,
            forward: true,
        };
        let law = curve(true).law().ok_or(Unsupported)?;
        let tolerance: f64 = (COINCIDENCE / radius).into();
        if law.threshold > 1. + tolerance {
            Ok(vec![])
        } else if law.threshold < -1. - tolerance {
            Ok(vec![curve(true), curve(false)])
        } else if law.threshold.abs() < 1. - tolerance {
            Ok(vec![curve(true)])
        } else {
            Err(Unsupported)
        }
    }

    fn law(&self) -> Option<Law> {
        let (first, second) = perpendicular_directions(self.axis.direction)?;
        let angle_of = |sideways: Point<3>| {
            sideways
                .along(second)
                .get::<meter>()
                .atan2(sideways.along(first).get::<meter>())
        };
        let (cut, middle, threshold) = match self.cutter {
            Surface::Plane { .. } => return None,
            Surface::Sphere { center, radius } => {
                let offset = self.axis.origin - center;
                let along = offset.along(self.axis.direction);
                let sideways = offset - self.axis.direction * along;
                let aside = sideways.norm();
                if aside <= COINCIDENCE {
                    return None;
                }
                let threshold = (aside * aside + self.radius * self.radius - radius * radius)
                    / (self.radius * aside * 2.);
                (
                    Cut::Sphere { along, aside },
                    angle_of(sideways) + PI,
                    threshold.into(),
                )
            }
            Surface::Cylinder { axis, radius } => {
                let apart = across(self.axis.direction, axis.direction)?;
                let offset = self.axis.origin - axis.origin;
                let gap = offset.along(apart);
                // the direction from the axis of the cutter to this axis
                let apart = if gap.is_sign_negative() {
                    apart.reversed()
                } else {
                    apart
                };
                let reach = gap.abs() + radius;
                if self.radius >= reach - COINCIDENCE {
                    // the cutter passes through this cylinder instead
                    return None;
                }
                let threshold = (gap.abs() - radius) / self.radius;
                (
                    Cut::Cylinder {
                        direction: axis.direction,
                        offset,
                        reach,
                    },
                    angle_of(apart * Length::new::<meter>(1.)) + PI,
                    threshold.into(),
                )
            }
        };
        Some(Law {
            origin: self.axis.origin,
            along: self.axis.direction,
            first,
            second,
            radius: self.radius,
            cut,
            middle,
            threshold,
            width: (threshold > -1.).then(|| threshold.clamp(-1., 1.).acos()),
            upper: self.upper,
        })
    }

    /// Return the point at a position along the curve.
    pub(crate) fn point_at(&self, position: f64) -> Option<Point<3>> {
        Some(self.law()?.point_at(position))
    }

    /// Return the position of a point between `-π` and `π` or `None` if the point is not on the
    /// curve.
    pub(crate) fn position_of(&self, point: Point<3>) -> Option<f64> {
        self.law()?.position_of(point)
    }

    /// Return how fast a point moves in the direction of the curve when its position changes.
    pub(crate) fn velocity_at(&self, position: f64) -> Option<Point<3>> {
        const STEP: f64 = 1e-3;
        let law = self.law()?;
        let near = law.point_at(position + STEP) - law.point_at(position - STEP);
        let far = law.point_at(position + 2. * STEP) - law.point_at(position - 2. * STEP);
        let rising = (near * 8. - far) * (1. / (12. * STEP));
        Some(if self.forward { rising } else { rising * -1. })
    }

    /// Return the same curve in the opposite direction.
    pub(crate) fn reversed(&self) -> Self {
        Self {
            forward: !self.forward,
            ..*self
        }
    }

    /// Return the surface of the cylinder the curve is followed around.
    pub(crate) fn cylinder(&self) -> Surface {
        Surface::Cylinder {
            axis: self.axis,
            radius: self.radius,
        }
    }

    /// Return the largest radius of the surfaces that meet in the curve.
    pub(crate) fn size(&self) -> Length {
        match self.cutter {
            Surface::Plane { .. } => self.radius,
            Surface::Cylinder { radius, .. } | Surface::Sphere { radius, .. } => {
                radius.max(self.radius)
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use approx::{assert_abs_diff_eq, assert_relative_eq};

    use super::*;
    use crate::{IntoLength, dir, point};

    fn upright(radius: f64) -> (Axis<3>, Length) {
        (
            Axis::<3>::new(point!(1.m(), 2.m(), 3.m()), dir!(0, 0, 1)),
            radius.m(),
        )
    }

    fn lying(radius: f64, y: f64) -> Surface {
        Surface::Cylinder {
            axis: Axis::<3>::new(point!(-5.m(), (2. + y).m(), 4.m()), dir!(1, 0, 0)),
            radius: radius.m(),
        }
    }

    fn ball(radius: f64, x: f64) -> Surface {
        Surface::Sphere {
            center: point!((1. + x).m(), 2.m(), 4.m()),
            radius: radius.m(),
        }
    }

    fn assert_runs_along_both(crossing: &Crossing) {
        for step in 0..64 {
            let position = step as f64 / 64. * TAU - PI;
            let point = crossing.point_at(position).unwrap();
            assert_abs_diff_eq!(
                crossing.cylinder().distance_to(point).value,
                0.,
                epsilon = 1e-12
            );
            assert_abs_diff_eq!(
                crossing.cutter.distance_to(point).value,
                0.,
                epsilon = 1e-12
            );
            let found = crossing.position_of(point).unwrap();
            let difference = (found - position + PI).rem_euclid(TAU) - PI;
            assert_abs_diff_eq!(difference, 0., epsilon = 1e-9);

            // positions that are a small step apart are points that are a small step apart
            let next = crossing.point_at(position + 1e-6).unwrap();
            let velocity = crossing.velocity_at(position).unwrap();
            assert_abs_diff_eq!(next, point + velocity * 1e-6, epsilon = 1e-10);
            assert!(velocity.norm() > 0.01.m());
        }
    }

    #[test]
    fn thin_cylinder_through_a_wide_one() {
        let (axis, radius) = upright(1.);
        for cutter in [lying(2., 0.), lying(2., 0.5), lying(2., -0.9)] {
            let found = Crossing::between(axis, radius, cutter).unwrap();
            assert_eq!(found.len(), 2);
            for crossing in &found {
                assert_runs_along_both(crossing);
            }
            let (above, below) = (
                found[0].point_at(1.).unwrap(),
                found[1].point_at(1.).unwrap(),
            );
            assert!(above.z() > 4.m() && below.z() < 4.m());
            assert_relative_eq!(above.x().value, below.x().value);
        }
    }

    #[test]
    fn cylinders_that_dip_into_each_other() {
        let (axis, radius) = upright(1.);
        for cutter in [
            lying(2., 1.5),
            lying(2., -2.5),
            lying(1., 1.),
            lying(0.5, 1.2),
        ] {
            let found = Crossing::between(axis, radius, cutter).unwrap();
            assert_eq!(found.len(), 1);
            assert_runs_along_both(&found[0]);
        }
    }

    #[test]
    fn tilted_cylinders() {
        let (axis, radius) = upright(1.);
        let tilted = |radius: f64, y: f64| Surface::Cylinder {
            axis: Axis::<3>::new(point!(0.m(), (2. + y).m(), 1.m()), dir!(1, 0.2, 2)),
            radius: radius.m(),
        };
        let through = Crossing::between(axis, radius, tilted(3., 0.5)).unwrap();
        assert_eq!(through.len(), 2);
        through.iter().for_each(assert_runs_along_both);
        let dent = Crossing::between(axis, radius, tilted(1.5, 2.)).unwrap();
        assert_eq!(dent.len(), 1);
        assert_runs_along_both(&dent[0]);
    }

    #[test]
    fn cylinder_through_a_sphere() {
        let (axis, radius) = upright(1.);
        let found = Crossing::between(axis, radius, ball(3., 1.5)).unwrap();
        assert_eq!(found.len(), 2);
        found.iter().for_each(assert_runs_along_both);
        assert!(found[0].point_at(0.).unwrap().z() > 4.m());
        assert!(found[1].point_at(0.).unwrap().z() < 4.m());
    }

    #[test]
    fn cylinder_that_dips_into_a_sphere() {
        let (axis, radius) = upright(1.);
        for cutter in [ball(3., 3.), ball(0.5, 1.2), ball(1., -0.5), ball(1.9, 1.)] {
            let found = Crossing::between(axis, radius, cutter).unwrap();
            assert_eq!(found.len(), 1);
            assert_runs_along_both(&found[0]);
        }
    }

    #[test]
    fn surfaces_that_do_not_meet() {
        let (axis, radius) = upright(1.);
        assert_eq!(Crossing::between(axis, radius, lying(2., 3.5)), Ok(vec![]));
        assert_eq!(Crossing::between(axis, radius, ball(1., 2.5)), Ok(vec![]));
        assert_eq!(Crossing::between(axis, radius, ball(0.25, 0.5)), Ok(vec![]));
    }

    #[test]
    fn surfaces_that_touch_or_meet_otherwise_are_not_supported() {
        let (axis, radius) = upright(1.);
        // touching from outside and from inside
        assert_eq!(
            Crossing::between(axis, radius, lying(2., 3.)),
            Err(Unsupported)
        );
        assert_eq!(
            Crossing::between(axis, radius, lying(2., 1.)),
            Err(Unsupported)
        );
        assert_eq!(
            Crossing::between(axis, radius, ball(1., 2.)),
            Err(Unsupported)
        );
        // the cutter passes through the cylinder
        assert_eq!(
            Crossing::between(axis, radius, lying(0.5, 0.)),
            Err(Unsupported)
        );
        // circles, ellipses and lines
        assert_eq!(
            Crossing::between(axis, radius, ball(3., 0.)),
            Err(Unsupported)
        );
        let plane = Surface::Plane {
            origin: point!(0, 0, 0),
            normal: dir!(1, 0, 1),
        };
        assert_eq!(Crossing::between(axis, radius, plane), Err(Unsupported));
        let parallel = Surface::Cylinder {
            axis: Axis::<3>::new(point!(2.m(), 2.m(), 3.m()), dir!(0, 0, 1)),
            radius: 1.m(),
        };
        assert_eq!(Crossing::between(axis, radius, parallel), Err(Unsupported));
    }

    #[test]
    fn reversed_runs_the_other_way() {
        let (axis, radius) = upright(1.);
        let crossing = Crossing::between(axis, radius, lying(2., 0.5)).unwrap()[0];
        assert_eq!(crossing.reversed().point_at(1.), crossing.point_at(1.));
        assert_abs_diff_eq!(
            crossing.reversed().velocity_at(1.).unwrap(),
            crossing.velocity_at(1.).unwrap() * -1.,
            epsilon = 1e-12
        );
    }
}
