//! The lines and circles in which surfaces meet.

use uom::si::{
    angle::radian,
    curvature::radian_per_meter,
    f64::{Angle, Curvature},
};

use crate::{Axis, Dir, Length, Point, core::tolerance::COINCIDENCE, faces::Surface};

use super::{Unsupported, chart::Trace, crossing::Crossing};

/// Directions that differ by a smaller angle in radians are treated as parallel.
const PARALLEL: f64 = 1e-9;

/// Return the lines and circles in which two surfaces cross each other, in arbitrary directions.
///
/// Surfaces that only touch or lie on each other do not cross. Curves that are neither lines
/// nor circles, like the ellipse in which a tilted plane cuts a cylinder, are not supported.
pub(super) fn traces(first: &Surface, second: &Surface) -> Result<Vec<Trace>, Unsupported> {
    match (*first, *second) {
        (
            Surface::Plane { origin, normal },
            Surface::Plane {
                origin: other_origin,
                normal: other_normal,
            },
        ) => Ok(plane_plane(origin, normal, other_origin, other_normal)),
        (Surface::Plane { origin, normal }, Surface::Sphere { center, radius })
        | (Surface::Sphere { center, radius }, Surface::Plane { origin, normal }) => {
            Ok(plane_sphere(origin, normal, center, radius))
        }
        (Surface::Plane { origin, normal }, Surface::Cylinder { axis, radius })
        | (Surface::Cylinder { axis, radius }, Surface::Plane { origin, normal }) => {
            plane_cylinder(origin, normal, axis, radius)
        }
        (
            Surface::Sphere { center, radius },
            Surface::Sphere {
                center: other_center,
                radius: other_radius,
            },
        ) => Ok(sphere_sphere(center, radius, other_center, other_radius)),
        (
            Surface::Cylinder { axis, radius },
            Surface::Sphere {
                center,
                radius: size,
            },
        )
        | (
            Surface::Sphere {
                center,
                radius: size,
            },
            Surface::Cylinder { axis, radius },
        ) => cylinder_sphere(axis, radius, center, size),
        (
            Surface::Cylinder { axis, radius },
            Surface::Cylinder {
                axis: other_axis,
                radius: other_radius,
            },
        ) => cylinder_cylinder(axis, radius, other_axis, other_radius),
    }
}

/// Return the lines and circles along which two surfaces touch without crossing each other,
/// in arbitrary directions.
pub(super) fn touches(first: &Surface, second: &Surface) -> Vec<Trace> {
    let touch = match (*first, *second) {
        (Surface::Plane { origin, normal }, Surface::Cylinder { axis, radius })
        | (Surface::Cylinder { axis, radius }, Surface::Plane { origin, normal }) => {
            let distance = (axis.origin - origin).along(normal);
            let is_touching = axis.direction.dot(normal).abs() <= PARALLEL
                && (distance.abs() - radius).abs() <= COINCIDENCE;
            is_touching.then_some(Trace::Line {
                through: axis.origin - normal * distance,
                direction: axis.direction,
            })
        }
        (
            Surface::Cylinder { axis, radius },
            Surface::Sphere {
                center,
                radius: size,
            },
        )
        | (
            Surface::Sphere {
                center,
                radius: size,
            },
            Surface::Cylinder { axis, radius },
        ) => {
            let offset = center - axis.origin;
            let is_touching = beside(offset, axis.direction).norm() <= COINCIDENCE
                && (size - radius).abs() <= COINCIDENCE;
            is_touching.then_some(Trace::Circle {
                center: axis.origin + axis.direction * offset.along(axis.direction),
                normal: axis.direction,
                radius,
            })
        }
        (
            Surface::Cylinder { axis, radius },
            Surface::Cylinder {
                axis: other_axis,
                radius: other_radius,
            },
        ) => {
            let between = beside(other_axis.origin - axis.origin, axis.direction);
            let distance = between.norm();
            let toward = between.direction_from(Point::<3>::origin()).ok();
            // the other cylinder touches from outside, from inside or from around
            let reach = if (distance - radius - other_radius).abs() <= COINCIDENCE
                || (distance - (radius - other_radius)).abs() <= COINCIDENCE
            {
                Some(radius)
            } else if (distance - (other_radius - radius)).abs() <= COINCIDENCE {
                Some(-radius)
            } else {
                None
            };
            let is_parallel = across(axis.direction, other_axis.direction).is_none();
            match (toward, reach) {
                (Some(toward), Some(reach)) if is_parallel && distance > COINCIDENCE => {
                    Some(Trace::Line {
                        through: axis.origin + toward * reach,
                        direction: axis.direction,
                    })
                }
                _ => None,
            }
        }
        // other surfaces touch in single points at most
        _ => None,
    };
    touch.into_iter().collect()
}

/// Return how strongly a surface bends away from its normal when following it in a direction
/// that lies in the surface.
pub(super) fn bend(surface: &Surface, direction: Dir<3>) -> Curvature {
    let turn = Angle::new::<radian>(1.);
    match *surface {
        Surface::Plane { .. } => Curvature::new::<radian_per_meter>(0.),
        Surface::Cylinder { axis, radius } => {
            let along = direction.dot(axis.direction);
            (turn * (1. - along * along) / radius).into()
        }
        Surface::Sphere { radius, .. } => (turn / radius).into(),
    }
}

/// Return the direction perpendicular to two directions or `None` if they are parallel.
pub(super) fn across(first: Dir<3>, second: Dir<3>) -> Option<Dir<3>> {
    let ([ax, ay, az], [bx, by, bz]) = (first.components(), second.components());
    let cross = [ay * bz - az * by, az * bx - ax * bz, ax * by - ay * bx];
    let size = cross.iter().map(|c| c * c).sum::<f64>().sqrt();
    if size < PARALLEL {
        None
    } else {
        Dir::<3>::try_from(cross).ok()
    }
}

/// Return half the length of a chord of a circle that passes its center at a distance.
fn half_chord(radius: Length, distance: Length) -> Length {
    (radius * radius - distance * distance).sqrt()
}

/// Return the part of an offset that is perpendicular to a direction.
fn beside(offset: Point<3>, direction: Dir<3>) -> Point<3> {
    offset - direction * offset.along(direction)
}

fn plane_plane(
    origin: Point<3>,
    normal: Dir<3>,
    other_origin: Point<3>,
    other_normal: Dir<3>,
) -> Vec<Trace> {
    let Some(direction) = across(normal, other_normal) else {
        return vec![];
    };
    // the direction in the first plane that leads straight to the other plane
    let Some(toward) = across(direction, normal) else {
        return vec![];
    };
    let distance = (other_origin - origin).along(other_normal) / toward.dot(other_normal);
    vec![Trace::Line {
        through: origin + toward * distance,
        direction,
    }]
}

fn plane_sphere(origin: Point<3>, normal: Dir<3>, center: Point<3>, radius: Length) -> Vec<Trace> {
    let distance = (center - origin).along(normal);
    if distance.abs() > radius - COINCIDENCE {
        return vec![];
    }
    vec![Trace::Circle {
        center: center - normal * distance,
        normal,
        radius: half_chord(radius, distance),
    }]
}

fn plane_cylinder(
    origin: Point<3>,
    normal: Dir<3>,
    axis: Axis<3>,
    radius: Length,
) -> Result<Vec<Trace>, Unsupported> {
    let Some(sideways) = across(axis.direction, normal) else {
        // the plane is perpendicular to the axis
        let height = (origin - axis.origin).along(normal) / axis.direction.dot(normal);
        return Ok(vec![Trace::Circle {
            center: axis.origin + axis.direction * height,
            normal: axis.direction,
            radius,
        }]);
    };
    let steepness = axis.direction.dot(normal);
    if steepness.abs() > PARALLEL {
        // a tilted plane cuts the cylinder in an ellipse around the point where it cuts the axis
        let height = (origin - axis.origin).along(normal) / steepness;
        let Some(uphill) = across(normal, sideways) else {
            return Err(Unsupported);
        };
        return Ok(vec![Trace::Ellipse {
            center: axis.origin + axis.direction * height,
            major: uphill * (radius / steepness.abs()),
            minor: sideways * radius,
            from: Angle::new::<radian>(0.),
            to: Angle::FULL_TURN,
        }]);
    }
    let distance = (axis.origin - origin).along(normal);
    if distance.abs() > radius - COINCIDENCE {
        return Ok(vec![]);
    }
    let foot = axis.origin - normal * distance;
    let offset = sideways * half_chord(radius, distance);
    Ok([foot + offset, foot - offset]
        .into_iter()
        .map(|through| Trace::Line {
            through,
            direction: axis.direction,
        })
        .collect())
}

fn sphere_sphere(
    center: Point<3>,
    radius: Length,
    other_center: Point<3>,
    other_radius: Length,
) -> Vec<Trace> {
    let distance = center.distance_to(other_center);
    let Ok(toward) = other_center.direction_from(center) else {
        return vec![];
    };
    if distance < COINCIDENCE
        || distance > radius + other_radius - COINCIDENCE
        || distance < (radius - other_radius).abs() + COINCIDENCE
    {
        return vec![];
    }
    let along =
        (distance * distance + radius * radius - other_radius * other_radius) / (distance * 2.);
    vec![Trace::Circle {
        center: center + toward * along,
        normal: toward,
        radius: half_chord(radius, along),
    }]
}

fn cylinder_sphere(
    axis: Axis<3>,
    radius: Length,
    center: Point<3>,
    size: Length,
) -> Result<Vec<Trace>, Unsupported> {
    let height = (center - axis.origin).along(axis.direction);
    let distance = beside(center - axis.origin, axis.direction).norm();
    if distance > radius + size - COINCIDENCE || distance + size < radius + COINCIDENCE {
        // the sphere is outside or inside of the cylinder
        return Ok(vec![]);
    }
    if distance > COINCIDENCE {
        let sphere = Surface::Sphere {
            center,
            radius: size,
        };
        return Ok(Crossing::between(axis, radius, sphere)?
            .into_iter()
            .map(Trace::Crossing)
            .collect());
    }
    if size < radius + COINCIDENCE {
        return Ok(vec![]);
    }
    let offset = half_chord(size, radius);
    Ok([height + offset, height - offset]
        .into_iter()
        .map(|height| Trace::Circle {
            center: axis.origin + axis.direction * height,
            normal: axis.direction,
            radius,
        })
        .collect())
}

fn cylinder_cylinder(
    axis: Axis<3>,
    radius: Length,
    other_axis: Axis<3>,
    other_radius: Length,
) -> Result<Vec<Trace>, Unsupported> {
    let between = other_axis.origin - axis.origin;
    if let Some(apart) = across(axis.direction, other_axis.direction) {
        let gap = between.along(apart).abs();
        if gap > radius + other_radius - COINCIDENCE {
            // the cylinders are too far apart to meet
            return Ok(vec![]);
        }
        if gap > COINCIDENCE || (radius - other_radius).abs() > COINCIDENCE {
            // the thinner cylinder passes through the other one or both dip into each other
            let (thin, size, wide, other_size) = if radius <= other_radius {
                (axis, radius, other_axis, other_radius)
            } else {
                (other_axis, other_radius, axis, radius)
            };
            let cutter = Surface::Cylinder {
                axis: wide,
                radius: other_size,
            };
            return Ok(Crossing::between(thin, size, cutter)?
                .into_iter()
                .map(Trace::Crossing)
                .collect());
        }
        return crossing_cylinders(axis, radius, other_axis);
    }
    let between = beside(between, axis.direction);
    let distance = between.norm();
    let Ok(toward) = between.direction_from(Point::<3>::origin()) else {
        return Ok(vec![]);
    };
    if distance < COINCIDENCE
        || distance > radius + other_radius - COINCIDENCE
        || distance < (radius - other_radius).abs() + COINCIDENCE
    {
        return Ok(vec![]);
    }
    let along =
        (distance * distance + radius * radius - other_radius * other_radius) / (distance * 2.);
    let Some(sideways) = across(axis.direction, toward) else {
        return Ok(vec![]);
    };
    let foot = axis.origin + toward * along;
    let offset = sideways * half_chord(radius, along);
    Ok([foot + offset, foot - offset]
        .into_iter()
        .map(|through| Trace::Line {
            through,
            direction: axis.direction,
        })
        .collect())
}

/// Return the halves of the two ellipses in which cylinders of the same size meet whose axes
/// cross each other.
///
/// The ellipses cross where the cylinders only touch, which is where the halves end.
fn crossing_cylinders(
    axis: Axis<3>,
    radius: Length,
    other_axis: Axis<3>,
) -> Result<Vec<Trace>, Unsupported> {
    // the point where the axes cross
    let between = other_axis.origin - axis.origin;
    let alignment = axis.direction.dot(other_axis.direction);
    let along = (between.along(axis.direction) - between.along(other_axis.direction) * alignment)
        / (1. - alignment * alignment);
    let crossing = axis.origin + axis.direction * along;

    // all points at the same distance from both axes lie in two planes through the crossing
    let [a, b] = [
        axis.direction.components(),
        other_axis.direction.components(),
    ];
    let mut halves = vec![];
    for sign in [1., -1.] {
        let normal =
            Dir::<3>::try_from([0, 1, 2].map(|i| a[i] + b[i] * sign)).map_err(|_| Unsupported)?;
        for trace in plane_cylinder(crossing, normal, axis, radius)? {
            let Trace::Ellipse {
                center,
                major,
                minor,
                ..
            } = trace
            else {
                return Err(Unsupported);
            };
            // the cylinders touch at the ends of the shortest diameter
            halves.extend([-0.25, 0.25].map(|start| Trace::Ellipse {
                center,
                major,
                minor,
                from: Angle::FULL_TURN * start,
                to: Angle::FULL_TURN * (start + 0.5),
            }));
        }
    }
    Ok(halves)
}

#[cfg(test)]
mod tests {
    use core::f64::consts::PI;

    use approx::{assert_abs_diff_eq, assert_relative_eq};

    use super::super::point_on_ellipse;
    use super::*;
    use crate::{IntoLength, dir, point};

    fn plane(origin: Point<3>, normal: Dir<3>) -> Surface {
        Surface::Plane { origin, normal }
    }

    fn sphere(center: Point<3>, radius: f64) -> Surface {
        Surface::Sphere {
            center,
            radius: radius.m(),
        }
    }

    fn cylinder(origin: Point<3>, direction: Dir<3>, radius: f64) -> Surface {
        Surface::Cylinder {
            axis: Axis::<3>::new(origin, direction),
            radius: radius.m(),
        }
    }

    fn origin() -> Point<3> {
        point!(0, 0, 0)
    }

    /// Assert that all traces lie on both surfaces.
    fn assert_on_both(first: &Surface, second: &Surface, count: usize) -> Vec<Trace> {
        let found = traces(first, second).unwrap();
        assert_eq!(found.len(), count);
        assert_eq!(traces(second, first).unwrap().len(), count);
        for trace in &found {
            let start = trace.sample().unwrap();
            let points = match *trace {
                Trace::Line { direction, .. } => vec![start, start + direction * 3.m()],
                Trace::Circle { center, .. } => vec![start, center + (center - start)],
                Trace::Ellipse {
                    center,
                    major,
                    minor,
                    from,
                    to,
                } => [0., 0.25, 0.5, 0.75, 1.]
                    .map(|share| point_on_ellipse(center, major, minor, from + (to - from) * share))
                    .to_vec(),
                Trace::Crossing(crossing) => [-3., -1., 0., 1., 2.5]
                    .map(|position| crossing.point_at(position).unwrap())
                    .to_vec(),
            };
            for point in points {
                assert!(first.distance_to(point).abs() < 1e-12.m());
                assert!(second.distance_to(point).abs() < 1e-12.m());
            }
        }
        found
    }

    #[test]
    fn planes_meet_in_a_line() {
        let first = plane(point!(0.m(), 0.m(), 1.m()), dir!(0, 0, 1));
        let second = plane(point!(2.m(), 0.m(), 0.m()), dir!(1, 0, 1));
        let found = assert_on_both(&first, &second, 1);
        let Trace::Line { direction, .. } = found[0] else {
            panic!("not a line");
        };
        assert_relative_eq!(direction.dot(dir!(0, 1, 0)).abs(), 1.);
    }

    #[test]
    fn parallel_planes_do_not_meet() {
        let first = plane(origin(), dir!(0, 0, 1));
        assert_on_both(
            &first,
            &plane(point!(0.m(), 0.m(), 1.m()), dir!(0, 0, -1)),
            0,
        );
        assert_on_both(&first, &first, 0);
    }

    #[test]
    fn plane_meets_sphere_in_a_circle() {
        let ball = sphere(point!(1.m(), 2.m(), 3.m()), 5.);
        let found = assert_on_both(&plane(point!(0.m(), 0.m(), 6.m()), dir!(0, 0, 1)), &ball, 1);
        let Trace::Circle { center, radius, .. } = found[0] else {
            panic!("not a circle");
        };
        assert_abs_diff_eq!(center, point!(1.m(), 2.m(), 6.m()));
        assert_relative_eq!(radius.value, 4.);
        // touching or missing
        assert_on_both(&plane(point!(0.m(), 0.m(), 8.m()), dir!(0, 0, 1)), &ball, 0);
        assert_on_both(&plane(point!(0.m(), 0.m(), 9.m()), dir!(0, 0, 1)), &ball, 0);
    }

    #[test]
    fn plane_across_a_cylinder_meets_it_in_a_circle() {
        let tube = cylinder(point!(1.m(), 2.m(), 0.m()), dir!(0, 0, 1), 2.);
        let found = assert_on_both(
            &plane(point!(0.m(), 0.m(), 5.m()), dir!(0, 0, -1)),
            &tube,
            1,
        );
        let Trace::Circle { center, radius, .. } = found[0] else {
            panic!("not a circle");
        };
        assert_abs_diff_eq!(center, point!(1.m(), 2.m(), 5.m()));
        assert_relative_eq!(radius.value, 2.);
    }

    #[test]
    fn plane_along_a_cylinder_meets_it_in_two_lines() {
        let tube = cylinder(origin(), dir!(0, 0, 1), 2.);
        assert_on_both(&plane(point!(1.m(), 0.m(), 0.m()), dir!(1, 0, 0)), &tube, 2);
        // touching or missing
        assert_on_both(&plane(point!(2.m(), 0.m(), 0.m()), dir!(1, 0, 0)), &tube, 0);
        assert_on_both(&plane(point!(3.m(), 0.m(), 0.m()), dir!(1, 0, 0)), &tube, 0);
    }

    #[test]
    fn tilted_plane_cuts_a_cylinder_in_an_ellipse() {
        let tube = cylinder(point!(1.m(), 0.m(), 5.m()), dir!(0, 0, 1), 2.);
        let found = assert_on_both(&plane(point!(1.m(), 0.m(), 1.m()), dir!(1, 0, 1)), &tube, 1);
        let Trace::Ellipse {
            center,
            major,
            minor,
            from,
            to,
        } = found[0]
        else {
            panic!("not an ellipse");
        };
        assert_abs_diff_eq!(center, point!(1.m(), 0.m(), 1.m()), epsilon = 1e-12);
        assert_relative_eq!(major.norm().value, 2. * 2f64.sqrt());
        assert_relative_eq!(minor.norm().value, 2.);
        assert_abs_diff_eq!(major.dot(minor).value, 0., epsilon = 1e-12);
        assert_relative_eq!((to - from).value, 2. * PI);
    }

    #[test]
    fn cylinders_of_the_same_size_cross_in_halves_of_two_ellipses() {
        let tube = cylinder(point!(1.m(), 2.m(), 3.m()), dir!(0, 0, 1), 1.);
        let other = cylinder(point!(-4.m(), 2.m(), 5.m()), dir!(1, 0, 1), 1.);
        let found = assert_on_both(&tube, &other, 4);
        for trace in found {
            let Trace::Ellipse {
                center,
                major,
                minor,
                from,
                to,
            } = trace
            else {
                panic!("not an ellipse");
            };
            // the axes cross where the other one is 7 above its origin
            assert_abs_diff_eq!(center, point!(1.m(), 2.m(), 10.m()), epsilon = 1e-12);
            assert_relative_eq!((to - from).value, PI);
            // the halves end where both cylinders touch
            for end in [from, to] {
                let offset = point_on_ellipse(center, major, minor, end) - center;
                assert_relative_eq!(offset.y().abs().value, 1., max_relative = 1e-12);
            }
        }
    }

    #[test]
    fn spheres_meet_in_a_circle() {
        let found = assert_on_both(
            &sphere(origin(), 5.),
            &sphere(point!(0.m(), 8.m(), 0.m()), 5.),
            1,
        );
        let Trace::Circle { center, radius, .. } = found[0] else {
            panic!("not a circle");
        };
        assert_abs_diff_eq!(center, point!(0.m(), 4.m(), 0.m()));
        assert_relative_eq!(radius.value, 3.);
    }

    #[test]
    fn spheres_that_touch_or_contain_each_other_do_not_meet() {
        let ball = sphere(origin(), 2.);
        assert_on_both(&ball, &sphere(point!(3.m(), 0.m(), 0.m()), 1.), 0);
        assert_on_both(&ball, &sphere(point!(1.m(), 0.m(), 0.m()), 1.), 0);
        assert_on_both(&ball, &sphere(point!(0.5.m(), 0.m(), 0.m()), 1.), 0);
        assert_on_both(&ball, &sphere(point!(9.m(), 0.m(), 0.m()), 1.), 0);
        assert_on_both(&ball, &ball, 0);
    }

    #[test]
    fn sphere_on_the_axis_of_a_cylinder_meets_it_in_two_circles() {
        let tube = cylinder(origin(), dir!(0, 0, 1), 3.);
        assert_on_both(&tube, &sphere(point!(0.m(), 0.m(), 1.m()), 5.), 2);
        assert_on_both(&tube, &sphere(point!(0.m(), 0.m(), 1.m()), 3.), 0);
        assert_on_both(&tube, &sphere(point!(0.m(), 0.m(), 1.m()), 2.), 0);
    }

    #[test]
    fn sphere_beside_the_axis_of_a_cylinder() {
        let tube = cylinder(origin(), dir!(0, 0, 1), 3.);
        // far outside and well inside
        assert_on_both(&tube, &sphere(point!(9.m(), 0.m(), 1.m()), 5.), 0);
        assert_on_both(&tube, &sphere(point!(1.m(), 0.m(), 1.m()), 1.), 0);
        // the cylinder dips into the sphere, passes through it and touches it from inside
        assert_on_both(&tube, &sphere(point!(3.m(), 0.m(), 1.m()), 1.), 1);
        assert_on_both(&tube, &sphere(point!(1.m(), 0.m(), 1.m()), 5.), 2);
        assert_eq!(
            traces(&tube, &sphere(point!(1.m(), 0.m(), 1.m()), 4.)),
            Err(Unsupported)
        );
    }

    #[test]
    fn parallel_cylinders_meet_in_two_lines() {
        let tube = cylinder(origin(), dir!(0, 0, 1), 5.);
        assert_on_both(
            &tube,
            &cylinder(point!(0.m(), 8.m(), 3.m()), dir!(0, 0, -1), 5.),
            2,
        );
        // touching, inside, apart and identical
        assert_on_both(
            &tube,
            &cylinder(point!(0.m(), 7.m(), 0.m()), dir!(0, 0, 1), 2.),
            0,
        );
        assert_on_both(
            &tube,
            &cylinder(point!(0.m(), 1.m(), 0.m()), dir!(0, 0, 1), 2.),
            0,
        );
        assert_on_both(
            &tube,
            &cylinder(point!(0.m(), 9.m(), 0.m()), dir!(0, 0, 1), 2.),
            0,
        );
        assert_on_both(&tube, &cylinder(origin(), dir!(0, 0, 1), 2.), 0);
        assert_on_both(&tube, &tube, 0);
    }

    #[test]
    fn other_crossing_cylinders() {
        let tube = cylinder(origin(), dir!(0, 0, 1), 1.);
        // a thin cylinder passes through and equal ones dip into each other
        assert_on_both(&tube, &cylinder(origin(), dir!(1, 0, 0), 0.5), 2);
        assert_on_both(
            &tube,
            &cylinder(point!(0.m(), 0.5.m(), 0.m()), dir!(1, 0, 0), 1.),
            1,
        );
        let far = cylinder(point!(0.m(), 5.m(), 0.m()), dir!(1, 0, 0), 1.);
        assert_eq!(traces(&tube, &far), Ok(vec![]));
        // the thin cylinder touches the wall of the other one from inside
        let touching = cylinder(point!(0.m(), 0.5.m(), 0.m()), dir!(1, 0, 0), 0.5);
        assert_eq!(traces(&tube, &touching), Err(Unsupported));
    }

    #[test]
    fn plane_touches_a_cylinder_in_a_line() {
        let wall = cylinder(point!(0, 0, 0), dir!(0, 0, 1), 1.);
        let beside = plane(point!(1.m(), 0.m(), 0.m()), dir!(1, 0, 0));
        assert_eq!(traces(&wall, &beside), Ok(vec![]));
        assert_eq!(
            touches(&wall, &beside),
            vec![Trace::Line {
                through: point!(1.m(), 0.m(), 0.m()),
                direction: dir!(0, 0, 1),
            }]
        );
        assert_eq!(touches(&beside, &wall), touches(&wall, &beside));
    }

    #[test]
    fn cylinders_touch_from_outside_inside_and_around() {
        let wall = cylinder(point!(0, 0, 0), dir!(0, 0, 1), 1.);
        let line_at = |x: f64| {
            vec![Trace::Line {
                through: point!(x.m(), 0.m(), 0.m()),
                direction: dir!(0, 0, 1),
            }]
        };
        assert_eq!(
            touches(
                &wall,
                &cylinder(point!(3.m(), 0.m(), 0.m()), dir!(0, 0, 1), 2.)
            ),
            line_at(1.)
        );
        assert_eq!(
            touches(
                &wall,
                &cylinder(point!(0.5.m(), 0.m(), 0.m()), dir!(0, 0, 1), 0.5)
            ),
            line_at(1.)
        );
        assert_eq!(
            touches(
                &wall,
                &cylinder(point!(1.m(), 0.m(), 0.m()), dir!(0, 0, 1), 2.)
            ),
            line_at(-1.)
        );
        assert_eq!(
            touches(
                &wall,
                &cylinder(point!(1.m(), 0.m(), 0.m()), dir!(0, 0, 1), 1.)
            ),
            vec![]
        );
        assert_eq!(touches(&wall, &wall), vec![]);
    }

    #[test]
    fn sphere_touches_the_cylinder_around_it_in_a_circle() {
        let wall = cylinder(point!(0, 0, 0), dir!(0, 0, 1), 1.);
        let ball = sphere(point!(0.m(), 0.m(), 2.m()), 1.);
        assert_eq!(
            touches(&wall, &ball),
            vec![Trace::Circle {
                center: point!(0.m(), 0.m(), 2.m()),
                normal: dir!(0, 0, 1),
                radius: 1.m(),
            }]
        );
        assert_eq!(
            touches(&wall, &sphere(point!(0.m(), 0.m(), 2.m()), 2.)),
            vec![]
        );
    }

    #[test]
    fn surfaces_bend_across_their_axis_only() {
        let wall = cylinder(point!(0, 0, 0), dir!(0, 0, 1), 2.);
        let flat = plane(point!(0, 0, 0), dir!(0, 0, 1));
        assert_relative_eq!(bend(&wall, dir!(0, 1, 0)).value, 0.5);
        assert_abs_diff_eq!(bend(&wall, dir!(0, 0, 1)).value, 0.);
        assert_relative_eq!(
            bend(&sphere(point!(0, 0, 0), 4.), dir!(1, 0, 0)).value,
            0.25
        );
        assert_abs_diff_eq!(bend(&flat, dir!(1, 0, 0)).value, 0.);
    }
}
