use uom::si::length::meter;

use crate::{
    Dir, Length, Plane, Point,
    core::tolerance::COINCIDENCE,
    faces::Surface,
    sketches::{Region, Segment, Side},
};

use super::{
    Curve, Solid, SolidFace, Span, Unsupported,
    chart::{Chart, Trace},
    measure::perpendicular_directions,
    meet::{across, traces},
};

/// The side of a surface that is outside of the solid it belongs to or the opposite one.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Beside {
    Above,
    Below,
}

impl Solid {
    /// Return the area of a flat face in the coordinates of a plane whose normal points out of
    /// this `Solid`, or `None` if the face is not flat.
    pub(crate) fn flat_region(&self, face: &SolidFace) -> Option<(Plane, Region)> {
        match self.face_region(face)? {
            (Chart::Plane(plane), region) => Some((plane, region)),
            _ => None,
        }
    }

    /// Return the area where a surface is inside this `Solid`, on a chart of the surface.
    ///
    /// The surface is treated as if it was moved by a negligible distance to the given side, so
    /// faces that lie on the surface only count if the solid continues on that side.
    pub(crate) fn section(
        &self,
        chart: &Chart,
        beside: Beside,
    ) -> Result<Option<Region>, Unsupported> {
        // seen along the curve where a face crosses the surface, the outside of the surface is
        // on the left
        let side = match beside {
            Beside::Above => Side::Left,
            Beside::Below => Side::Right,
        };
        let surface = chart.surface();

        let mut pieces: Vec<Segment> = vec![];
        for face in &self.faces {
            let traces = match traces(&surface, &face.surface) {
                Ok(traces) => traces,
                Err(Unsupported) if !self.reaches(face, &surface) => continue,
                Err(Unsupported) => return Err(Unsupported),
            };
            if traces.is_empty() {
                continue;
            }
            let Some((face_chart, region)) = self.face_region(face) else {
                continue;
            };
            for trace in traces {
                let Some(trace) = with_inside_on_the_left(trace, chart, &face_chart) else {
                    continue;
                };
                let track = face_chart.track_of(trace).ok_or(Unsupported)?;
                let spans = region.clip(track, side).into_iter().map(|piece| Span {
                    start: face_chart.lift(piece.start()),
                    end: face_chart.lift(piece.end()),
                    curve: trace.curve(),
                });
                pieces.extend(
                    spans
                        .filter(|span| !span.start.is_close_to(span.end))
                        .flat_map(|span| chart.segments_of(span)),
                );
            }
        }
        pieces.extend(chart.closing(&pieces));

        let Chart::Sphere { radius, reach, .. } = *chart else {
            return Ok(Region::from_pieces(pieces));
        };
        // unlike planes and cylinders, a sphere can be inside of a solid as a whole
        let zero = Length::new::<meter>(0.);
        let (right, left) = (
            Point::<2>::new([reach, zero]),
            Point::<2>::new([-reach, zero]),
        );
        let half = |start, end| Segment::Arc {
            start,
            end,
            center: Point::<2>::origin(),
            counter_clockwise: true,
        };
        let whole_chart = vec![half(right, left), half(left, right)];
        if !pieces.is_empty() {
            return Ok(Region::from_pieces_within(pieces, whole_chart));
        }
        let on_chart = chart.lift(Point::<2>::new([reach * 0.31, reach * 0.17]));
        let outward = chart.outward_at(on_chart).ok_or(Unsupported)?;
        let distance = (radius * 1e-6).max(COINCIDENCE * 100.);
        let beside_chart = match beside {
            Beside::Above => on_chart + outward * distance,
            Beside::Below => on_chart - outward * distance,
        };
        Ok(if self.contains(beside_chart)? {
            Region::from_pieces(whole_chart)
        } else {
            None
        })
    }

    /// Return true if a point that does not lie on a face is inside this `Solid`.
    fn contains(&self, point: Point<3>) -> Result<bool, Unsupported> {
        // any plane through the point shows if it is inside, but only planes along or across
        // the axes of cylinders cut them in lines and circles
        let mut normals = vec![Dir::<3>::try_from([0.36, 0.48, 0.8]).map_err(|_| Unsupported)?];
        for face in &self.faces {
            if let Surface::Cylinder { axis, .. } = face.surface {
                normals.push(axis.direction);
                normals.extend(perpendicular_directions(axis.direction).map(|(first, _)| first));
            }
        }
        for normal in normals {
            let Some((x, y)) = perpendicular_directions(normal) else {
                continue;
            };
            let Ok(plane) = Plane::new(point, x, y) else {
                continue;
            };
            if let Ok(section) = self.section(&Chart::Plane(plane), Beside::Above) {
                return Ok(section.is_some_and(|region| region.contains(Point::<2>::origin())));
            }
        }
        Err(Unsupported)
    }

    /// Return false if a face is too far away from a surface to meet it.
    fn reaches(&self, face: &SolidFace, surface: &Surface) -> bool {
        let spans: Vec<Span> = face
            .boundaries
            .iter()
            .flatten()
            .flat_map(|edge_use| self.spans(*edge_use))
            .collect();
        if spans.is_empty() {
            return true;
        }
        let middle = spans.iter().fold(Point::<3>::origin(), |sum, span| {
            sum + (span.start - Point::<3>::origin()) * (1. / spans.len() as f64)
        });
        // the radius of a ball around the middle that contains the face
        let mut extent = spans
            .iter()
            .map(|span| match span.curve {
                Curve::Line => middle.distance_to(span.start),
                Curve::Circle { center, .. } => {
                    middle.distance_to(center) + center.distance_to(span.start)
                }
            })
            .fold(Length::new::<meter>(0.), Length::max);
        if let Surface::Sphere { center, radius } = face.surface {
            extent = extent.max(middle.distance_to(center) + radius);
        }
        surface.distance_to(middle).abs() <= extent + COINCIDENCE
    }
}

/// Return the curve in which a face crosses a surface in the direction that has the inside of
/// the solid of the face on its left, seen from outside of the surface.
///
/// `None` is returned if the face only touches the surface along the curve.
fn with_inside_on_the_left(trace: Trace, surface: &Chart, face: &Chart) -> Option<Trace> {
    let point = trace.sample()?;
    let direction = across(surface.outward_at(point)?, face.outward_at(point)?)?;
    if trace.direction_at(point)?.dot(direction) < 0. {
        Some(trace.reversed())
    } else {
        Some(trace)
    }
}

#[cfg(test)]
mod tests {
    use approx::assert_relative_eq;
    use uom::si::area::square_meter;

    use core::f64::consts::PI;

    use super::*;
    use crate::{Edge, IntoLength, Point, backend::Area, dir, faces::Surface, point};

    fn cube() -> Solid {
        Solid::cuboid(point!(0, 0, 0), 2.m(), 2.m(), 2.m()).unwrap()
    }

    fn horizontal(height: f64) -> Plane {
        Plane::new(
            point!(0.m(), 0.m(), height.m()),
            dir!(1, 0, 0),
            dir!(0, 1, 0),
        )
        .unwrap()
    }

    fn area_on(solid: &Solid, chart: &Chart, beside: Beside) -> f64 {
        match solid.section(chart, beside).unwrap() {
            Some(region) => region.area().get::<square_meter>(),
            None => 0.,
        }
    }

    fn area(solid: &Solid, plane: Plane, beside: Beside) -> f64 {
        area_on(solid, &Chart::Plane(plane), beside)
    }

    fn cut(solid: &Solid, plane: Plane) -> Region {
        solid
            .section(&Chart::Plane(plane), Beside::Above)
            .unwrap()
            .unwrap()
    }

    fn vertical(x: f64) -> Plane {
        Plane::new(point!(x.m(), 0.m(), 0.m()), dir!(0, 1, 0), dir!(0, 0, 1)).unwrap()
    }

    fn cuboid(min: [f64; 3], max: [f64; 3]) -> Solid {
        Solid::cuboid(
            point!(min[0].m(), min[1].m(), min[2].m()),
            (max[0] - min[0]).m(),
            (max[1] - min[1]).m(),
            (max[2] - min[2]).m(),
        )
        .unwrap()
    }

    /// The chart of the first face of a solid that is not flat.
    fn curved_chart(solid: &Solid) -> Chart {
        let face = solid
            .faces()
            .iter()
            .find(|face| !matches!(face.surface, Surface::Plane { .. }))
            .unwrap();
        solid.face_region(face).unwrap().0
    }

    #[test]
    fn through_the_middle() {
        assert_relative_eq!(area(&cube(), horizontal(1.), Beside::Above), 4.);
        assert_relative_eq!(area(&cube(), horizontal(1.), Beside::Below), 4.);
    }

    #[test]
    fn is_in_the_coordinates_of_the_plane() {
        let plane = Plane::new(point!(5.m(), 5.m(), 1.m()), dir!(0, 1, 0), dir!(-1, 0, 0)).unwrap();
        let center = cut(&cube(), plane).center();
        assert_relative_eq!(center.x().value, -4., max_relative = 1e-12);
        assert_relative_eq!(center.y().value, 4., max_relative = 1e-12);
    }

    #[test]
    fn on_a_face_only_counts_towards_the_inside() {
        assert_relative_eq!(area(&cube(), horizontal(0.), Beside::Above), 4.);
        assert_relative_eq!(area(&cube(), horizontal(0.), Beside::Below), 0.);
        assert_relative_eq!(area(&cube(), horizontal(2.), Beside::Above), 0.);
        assert_relative_eq!(area(&cube(), horizontal(2.), Beside::Below), 4.);
    }

    #[test]
    fn on_a_face_with_the_plane_upside_down() {
        let plane = Plane::new(point!(0, 0, 0), dir!(0, 1, 0), dir!(1, 0, 0)).unwrap();
        assert_relative_eq!(area(&cube(), plane, Beside::Above), 0.);
        assert_relative_eq!(area(&cube(), plane, Beside::Below), 4.);
    }

    #[test]
    fn outside() {
        assert_relative_eq!(area(&cube(), horizontal(3.), Beside::Above), 0.);
        assert_relative_eq!(area(&cube(), horizontal(-1.), Beside::Below), 0.);
    }

    #[test]
    fn diagonal() {
        let plane = Plane::new(point!(0, 0, 0), dir!(1, 1, 0), dir!(0, 0, 1)).unwrap();
        let expected = 2. * f64::sqrt(8.);
        assert_relative_eq!(
            area(&cube(), plane, Beside::Above),
            expected,
            max_relative = 1e-12
        );
        assert_relative_eq!(
            area(&cube(), plane, Beside::Below),
            expected,
            max_relative = 1e-12
        );
    }

    #[test]
    fn through_an_edge_only() {
        let plane = Plane::new(point!(0, 0, 0), dir!(1, -1, 0), dir!(0, 0, 1)).unwrap();
        assert_relative_eq!(area(&cube(), plane, Beside::Above), 0.);
        assert_relative_eq!(area(&cube(), plane, Beside::Below), 0.);
    }

    #[test]
    fn keeps_holes() {
        let square = |min: f64, max: f64| -> Vec<Point<2>> {
            vec![
                point!(min.m(), min.m()),
                point!(max.m(), min.m()),
                point!(max.m(), max.m()),
                point!(min.m(), max.m()),
            ]
        };
        let edges = |corners: Vec<Point<2>>| -> Vec<Edge> {
            (0..4)
                .map(|i| Edge::Line(corners[i], corners[(i + 1) % 4]))
                .collect()
        };
        let mut hole = square(1., 2.);
        hole.reverse();
        let frame = Area {
            boundary: edges(square(0., 3.)),
            holes: vec![edges(hole)],
        };
        let solid = Solid::extrusion(&[frame], Plane::xy(), 1.m()).unwrap();
        let section = cut(&solid, horizontal(0.5));
        assert_relative_eq!(section.area().get::<square_meter>(), 8.);
        assert_eq!(section.areas()[0].1.len(), 1);
        // a vertical cut through the hole results in two separate areas
        let plane =
            Plane::new(point!(0.m(), 1.5.m(), 0.m()), dir!(1, 0, 0), dir!(0, 0, 1)).unwrap();
        let section = cut(&solid, plane);
        assert_relative_eq!(section.area().get::<square_meter>(), 2.);
        assert_eq!(section.areas().len(), 2);
    }

    #[test]
    fn plane_through_a_cylinder() {
        let cylinder = Solid::cylinder(1.m(), 2.m()).unwrap();
        assert_relative_eq!(area(&cylinder, horizontal(0.5), Beside::Above), PI);
        assert_relative_eq!(area(&cylinder, vertical(0.), Beside::Above), 4.);
        assert_relative_eq!(
            area(&cylinder, vertical(0.6), Beside::Below),
            3.2,
            max_relative = 1e-12
        );
        // on the top and beside the cylinder
        assert_relative_eq!(area(&cylinder, horizontal(1.), Beside::Below), PI);
        assert_relative_eq!(area(&cylinder, horizontal(1.), Beside::Above), 0.);
        assert_relative_eq!(area(&cylinder, vertical(1.), Beside::Below), 0.);
        assert_relative_eq!(area(&cylinder, vertical(2.), Beside::Below), 0.);
    }

    #[test]
    fn plane_through_a_sphere() {
        let sphere = Solid::sphere(1.m()).unwrap();
        for plane in [horizontal(0.6), vertical(0.6), vertical(-0.6)] {
            assert_relative_eq!(
                area(&sphere, plane, Beside::Above),
                0.64 * PI,
                max_relative = 1e-12
            );
        }
        // through the edge between the halves of the sphere
        assert_relative_eq!(area(&sphere, horizontal(0.), Beside::Above), PI);
        assert_relative_eq!(area(&sphere, horizontal(0.), Beside::Below), PI);
        assert_relative_eq!(area(&sphere, horizontal(1.), Beside::Below), 0.);
    }

    #[test]
    fn tilted_plane_through_a_cylinder_is_not_supported() {
        let cylinder = Solid::cylinder(1.m(), 2.m()).unwrap();
        let plane = Plane::new(point!(0, 0, 0), dir!(1, 0, 1), dir!(0, 1, 0)).unwrap();
        assert_eq!(
            cylinder.section(&Chart::Plane(plane), Beside::Above),
            Err(Unsupported)
        );
        // unless the cylinder is out of reach
        let far = cylinder.translated(point!(9.m(), 0.m(), 0.m()));
        assert_eq!(far.section(&Chart::Plane(plane), Beside::Above), Ok(None));
    }

    #[test]
    fn cylinder_through_a_cuboid() {
        let chart = curved_chart(&Solid::cylinder(1.m(), 10.m()).unwrap());
        // the cuboid covers half of the way around the cylinder
        let half = cuboid([0., -5., -1.], [5., 5., 1.]);
        assert_relative_eq!(
            area_on(&half, &chart, Beside::Above),
            2. * PI,
            max_relative = 1e-12
        );
        assert_relative_eq!(
            area_on(&half, &chart, Beside::Below),
            2. * PI,
            max_relative = 1e-12
        );
        // all of the way around
        let around = cuboid([-5., -5., -1.], [5., 5., 1.]);
        assert_relative_eq!(
            area_on(&around, &chart, Beside::Above),
            4. * PI,
            max_relative = 1e-12
        );
        // only touching it from outside
        let outside = cuboid([1., -5., -1.], [5., 5., 1.]);
        assert_relative_eq!(area_on(&outside, &chart, Beside::Above), 0.);
        // touching it from outside all the way around
        let tight = cuboid([-1., -1., -1.], [1., 1., 1.]);
        assert_relative_eq!(
            area_on(&tight, &chart, Beside::Above),
            4. * PI,
            max_relative = 1e-12
        );
        // touching it from inside with its edges
        let half_width = f64::sqrt(0.5);
        let inside = cuboid(
            [-half_width, -half_width, -1.],
            [half_width, half_width, 1.],
        );
        assert_relative_eq!(area_on(&inside, &chart, Beside::Above), 0.);
        assert_relative_eq!(area_on(&inside, &chart, Beside::Below), 0.);
    }

    #[test]
    fn cylinder_through_other_round_solids() {
        let chart = curved_chart(&Solid::cylinder(1.m(), 10.m()).unwrap());
        let sphere = Solid::sphere(2.m()).unwrap();
        let expected = 2. * PI * 2. * f64::sqrt(3.);
        assert_relative_eq!(
            area_on(&sphere, &chart, Beside::Above),
            expected,
            max_relative = 1e-12
        );

        // a cylinder with the same axis that is shorter
        let same = Solid::cylinder(1.m(), 2.m()).unwrap();
        assert_relative_eq!(area_on(&same, &chart, Beside::Above), 0.);
        assert_relative_eq!(
            area_on(&same, &chart, Beside::Below),
            4. * PI,
            max_relative = 1e-12
        );
        let wider = Solid::cylinder(3.m(), 2.m()).unwrap();
        assert_relative_eq!(
            area_on(&wider, &chart, Beside::Above),
            4. * PI,
            max_relative = 1e-12
        );

        // a cylinder beside it that overlaps with a third of the way around
        let beside = same.translated(point!(1.m(), 0.m(), 0.m()));
        let expected = 2. * PI / 3. * 2.;
        assert_relative_eq!(
            area_on(&beside, &chart, Beside::Above),
            expected,
            max_relative = 1e-12
        );
    }

    #[test]
    fn sphere_through_a_cuboid() {
        let sphere = Solid::sphere(1.m()).unwrap();
        let (chart, own) = sphere.face_region(&sphere.faces()[0]).unwrap();
        let Chart::Sphere { reach, .. } = chart else {
            panic!("not a sphere");
        };
        let on_face = |solid: &Solid| {
            let region = solid.section(&chart, Beside::Above).unwrap();
            let area = region.and_then(|region| region.intersect(&own));
            area.map(|region| region.area().get::<square_meter>())
                .unwrap_or(0.)
        };
        // the upper half of the sphere is a disc with a radius of 2 on its chart
        assert_relative_eq!(on_face(&cuboid([0.; 3], [2.; 3])), PI, max_relative = 1e-12);
        assert_relative_eq!(
            on_face(&cuboid([-3.; 3], [3.; 3])),
            4. * PI,
            max_relative = 1e-12
        );
        assert_relative_eq!(on_face(&cuboid([2.; 3], [3.; 3])), 0.);
        // a circle at half the height has a radius of 2 / sqrt(3) on the chart
        let below = cuboid([-3., -3., -3.], [3., 3., 0.5]);
        assert_relative_eq!(
            on_face(&below),
            4. * PI - 4. / 3. * PI,
            max_relative = 1e-12
        );
        let above = cuboid([-3., -3., 0.5], [3., 3., 3.]);
        assert_relative_eq!(on_face(&above), 4. / 3. * PI, max_relative = 1e-12);

        // everything on the chart is inside a solid that contains the sphere
        let all = area_on(&cuboid([-3.; 3], [3.; 3]), &chart, Beside::Above);
        assert_relative_eq!(all, PI * reach.value * reach.value, max_relative = 1e-12);
    }

    #[test]
    fn sphere_through_other_spheres() {
        let sphere = Solid::sphere(1.m()).unwrap();
        let (chart, own) = sphere.face_region(&sphere.faces()[0]).unwrap();
        let on_face = |solid: &Solid, beside| {
            let region = solid.section(&chart, beside).unwrap();
            let area = region.and_then(|region| region.intersect(&own));
            area.map(|region| region.area().get::<square_meter>())
                .unwrap_or(0.)
        };
        // the same sphere is only inside of itself
        assert_relative_eq!(on_face(&sphere, Beside::Above), 0.);
        assert_relative_eq!(
            on_face(&sphere, Beside::Below),
            4. * PI,
            max_relative = 1e-12
        );
        // a sphere of the same size that is one radius higher covers a third of a turn from
        // the top, which is a circle with a radius of 2 / sqrt(3) on the chart
        let higher = sphere.translated(point!(0.m(), 0.m(), 1.m()));
        assert_relative_eq!(
            on_face(&higher, Beside::Above),
            4. / 3. * PI,
            max_relative = 1e-12
        );
    }
}
