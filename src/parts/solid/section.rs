use uom::si::{angle::radian, length::meter};

use crate::{
    Dir, Length, Plane, Point, core::tolerance::COINCIDENCE, faces::Surface, sketches::Side,
};

use super::{
    Curve, Region, Segment, Solid, SolidFace, Span, Unsupported,
    chart::{Chart, Trace},
    measure::perpendicular_directions,
    meet::{across, bend, touches, traces},
};

/// The side of a surface that is outside of the solid it belongs to or the opposite one.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Beside {
    Above,
    Below,
}

/// A ball and a box along the coordinate axes that both contain a face.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Enclosure {
    center: Point<3>,
    radius: Length,
    low: Point<3>,
    high: Point<3>,
}
impl Enclosure {
    /// Return true if the boxes have a gap between them.
    fn is_apart_from(&self, other: &Self) -> bool {
        let is_above = |low: Point<3>, high: Point<3>| {
            let gap = low - high;
            gap.x() > COINCIDENCE || gap.y() > COINCIDENCE || gap.z() > COINCIDENCE
        };
        is_above(self.low, other.high) || is_above(other.low, self.high)
    }
}

/// The face a section is needed for, which allows to ignore what is far away from it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Focus<'a> {
    enclosure: Enclosure,
    region: &'a Region,
}

impl Solid {
    /// Return a face and its area on its chart as the focus of a section.
    pub(crate) fn focus<'a>(&self, face: &SolidFace, region: &'a Region) -> Option<Focus<'a>> {
        Some(Focus {
            enclosure: self.enclosure(face)?,
            region,
        })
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
        self.section_near(chart, None, beside)
    }

    /// Return the area where a surface is inside this `Solid` like [`Solid::section`], which is
    /// only reliable close to the focus if there is one.
    ///
    /// Without a focus, a single face that crosses the surface in a curve that is not supported
    /// is an error. With a focus, such a face is left out if it is far away from it.
    pub(crate) fn section_near(
        &self,
        chart: &Chart,
        focus: Option<&Focus>,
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
        let mut is_incomplete = false;
        let mut dips: Vec<Span> = vec![];
        for face in &self.faces {
            let traces = match traces(&surface, &face.surface) {
                Ok(traces) => traces,
                Err(Unsupported) => {
                    let Some(enclosure) = self.enclosure(face) else {
                        return Err(Unsupported);
                    };
                    let distance = surface.distance_to(enclosure.center).abs();
                    if distance > enclosure.radius + COINCIDENCE {
                        // the face does not reach the surface at all
                        continue;
                    }
                    let is_far_away =
                        focus.is_some_and(|focus| focus.enclosure.is_apart_from(&enclosure));
                    if !is_far_away {
                        return Err(Unsupported);
                    }
                    is_incomplete = true;
                    continue;
                }
            };
            let touching = touches(&surface, &face.surface);
            if traces.is_empty() && touching.is_empty() {
                continue;
            }
            let Some((face_chart, region)) = self.face_region(face) else {
                continue;
            };
            let clipped = |trace: Trace| -> Result<Vec<Span>, Unsupported> {
                let tracks = face_chart.tracks_of(trace).ok_or(Unsupported)?;
                let pieces = tracks
                    .into_iter()
                    .flat_map(|track| region.clip(track, side));
                let spans = pieces.map(|piece| Span {
                    start: face_chart.lift(piece.start()),
                    end: face_chart.lift(piece.end()),
                    curve: trace.curve(),
                });
                Ok(spans
                    .filter(|span| !span.start.is_close_to(span.end))
                    .collect())
            };
            for trace in touching {
                if !pokes_through(trace, chart, &face_chart, beside) {
                    continue;
                }
                // the surface dips through the face on both sides of where they touch
                dips.extend(clipped(trace)?);
                dips.extend(clipped(trace.reversed())?);
            }
            for trace in traces {
                let Some(trace) = with_inside_on_the_left(trace, chart, &face_chart) else {
                    continue;
                };
                let spans = clipped(trace)?;
                pieces.extend(spans.into_iter().flat_map(|span| chart.segments_of(span)));
            }
        }
        // dipping through on both sides of a curve leaves nothing but the curve outside, which
        // only shows where the faces end at the curve
        for (index, dip) in dips.iter().enumerate() {
            let others: Vec<Span> = dips
                .iter()
                .enumerate()
                .filter(|(other, _)| *other != index)
                .map(|(_, other)| *other)
                .collect();
            let left = without_overlap(dip, &others);
            pieces.extend(left.into_iter().flat_map(|span| chart.segments_of(span)));
        }
        pieces.extend(chart.closing(&pieces));

        // the area is everything inside of its boundary, unless a part of the boundary is
        // missing or the surface is closed: then there may also be area outside of all pieces
        let surroundings = match (*chart, focus) {
            (Chart::Sphere { reach, .. }, _) => {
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
                vec![half(right, left), half(left, right)]
            }
            (_, Some(focus)) if is_incomplete => {
                frame_around(pieces.iter().chain(focus.region.segments()))
            }
            _ => return Ok(Region::from_pieces(pieces)),
        };
        if is_incomplete && !Region::are_closed(&pieces) {
            return Err(Unsupported);
        }
        if !pieces.is_empty() {
            return Ok(Region::from_pieces_within(pieces, surroundings));
        }

        // without any boundary, the surface is either inside or outside as a whole
        let on_chart = match (*chart, focus) {
            (_, Some(focus)) => focus.region.unremarkable_point().ok_or(Unsupported)?,
            (Chart::Sphere { reach, .. }, None) => Point::<2>::new([reach * 0.31, reach * 0.17]),
            _ => return Ok(None),
        };
        let on_surface = chart.lift(on_chart);
        let outward = chart.outward_at(on_surface).ok_or(Unsupported)?;
        let distance = COINCIDENCE * 100.;
        let beside_surface = match beside {
            Beside::Above => on_surface + outward * distance,
            Beside::Below => on_surface - outward * distance,
        };
        Ok(if self.contains(beside_surface)? {
            Region::from_pieces(surroundings)
        } else {
            None
        })
    }

    /// Return true if a point that does not lie on a face is inside this `Solid`.
    pub(super) fn contains(&self, point: Point<3>) -> Result<bool, Unsupported> {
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

    /// Return a ball and a box that contain a face.
    fn enclosure(&self, face: &SolidFace) -> Option<Enclosure> {
        // points along the boundary, none of which is further away from the boundary between
        // them than the slack
        let mut slack = Length::new::<meter>(0.);
        let mut points = vec![];
        for span in face
            .boundaries
            .iter()
            .flatten()
            .flat_map(|u| self.spans(*u))
        {
            match span.curve {
                Curve::Line => points.push(span.start),
                Curve::Circle { center, .. } => {
                    points.extend((0..16).map(|step| span.point_at(step as f64 / 16.)));
                    let step = span.sweep().get::<radian>() / 16.;
                    slack = slack.max(center.distance_to(span.start) * (2. * (step / 4.).sin()));
                }
                Curve::Ellipse { major, .. } => {
                    points.extend((0..16).map(|step| span.point_at(step as f64 / 16.)));
                    let step = span.sweep().get::<radian>() / 16.;
                    slack = slack.max(major.norm() * (2. * (step / 4.).sin()));
                }
                Curve::Crossing(_) => {
                    let at = |step: usize| span.point_at(step as f64 / 16.);
                    for step in 0..16 {
                        points.push(at(step));
                        slack = slack.max(at(step).distance_to(at(step + 1)) / 2.);
                    }
                }
            }
        }
        if let Surface::Sphere { center, radius } = face.surface {
            // a face on a sphere bulges out between the points on its boundary
            let corner = Point::<3>::new([radius; 3]);
            return Some(Enclosure {
                center,
                radius,
                low: center - corner,
                high: center + corner,
            });
        }

        let first = *points.first()?;
        let pick = |choose: fn(Length, Length) -> Length| {
            points.iter().fold(first, |chosen, point| {
                Point::<3>::new([
                    choose(chosen.x(), point.x()),
                    choose(chosen.y(), point.y()),
                    choose(chosen.z(), point.z()),
                ])
            })
        };
        let center = points.iter().fold(Point::<3>::origin(), |sum, point| {
            sum + (*point - Point::<3>::origin()) * (1. / points.len() as f64)
        });
        let radius = points
            .iter()
            .map(|point| center.distance_to(*point))
            .fold(Length::new::<meter>(0.), Length::max);
        let margin = Point::<3>::new([slack; 3]);
        Some(Enclosure {
            center,
            radius: radius + slack,
            low: pick(Length::min) - margin,
            high: pick(Length::max) + margin,
        })
    }
}

/// Return true if a surface that touches a face along a curve crosses it right next to the
/// curve, once it is moved by a negligible distance to a side, in a way that leaves the surface
/// inside of the solid of the face further away from the curve.
fn pokes_through(trace: Trace, surface: &Chart, face: &Chart, beside: Beside) -> bool {
    let relative_bend = || {
        let point = trace.sample()?;
        let (outward, face_outward) = (surface.outward_at(point)?, face.outward_at(point)?);
        let sideways = across(outward, trace.direction_at(point)?)?;
        let bend_of = |chart: &Chart| {
            let normal = chart.surface().normal_at(point)?;
            Some(bend(&chart.surface(), sideways) * normal.dot(outward))
        };
        Some((
            (bend_of(surface)? - bend_of(face)?).value,
            outward.dot(face_outward),
        ))
    };
    let Some((bend, alignment)) = relative_bend() else {
        return false;
    };
    match beside {
        Beside::Above => bend > 0. && alignment > 0.,
        Beside::Below => bend < 0. && alignment < 0.,
    }
}

/// Return the parts of a span that are not covered by other spans.
fn without_overlap(span: &Span, others: &[Span]) -> Vec<Span> {
    let mut left = vec![];
    {
        let mut cuts = vec![0., 1.];
        cuts.extend(
            others
                .iter()
                .flat_map(|other| [other.start, other.end])
                .filter_map(|point| span.position_of(point)),
        );
        cuts.sort_by(f64::total_cmp);
        for pair in cuts.windows(2) {
            let middle = span.point_at((pair[0] + pair[1]) / 2.);
            let is_covered = others
                .iter()
                .any(|other| other.position_of(middle).is_some());
            let part = Span {
                start: span.point_at(pair[0]),
                end: span.point_at(pair[1]),
                curve: span.curve,
            };
            if !is_covered && !part.start.is_close_to(part.end) {
                left.push(part);
            }
        }
    }
    left
}

/// Return a rectangle with some distance around segments.
fn frame_around<'a>(segments: impl Iterator<Item = &'a Segment>) -> Vec<Segment> {
    let mut low = [f64::INFINITY; 2];
    let mut high = [f64::NEG_INFINITY; 2];
    for segment in segments {
        let reach = match *segment {
            Segment::Arc { start, center, .. } => start.distance_to(center).value,
            _ => 0.,
        };
        let mut points = vec![segment.start(), segment.end()];
        match *segment {
            Segment::Line { .. } => {}
            Segment::Arc { center, .. } => points.push(center),
            Segment::Bent { .. } => {
                points.extend((1..32).map(|step| segment.point_at(step as f64 / 32.)));
            }
        }
        for point in points {
            for (axis, coordinate) in [point.x().value, point.y().value].into_iter().enumerate() {
                low[axis] = low[axis].min(coordinate - reach);
                high[axis] = high[axis].max(coordinate + reach);
            }
        }
    }
    let margin = 1. + (high[0] - low[0]).max(high[1] - low[1]);
    let corner =
        |x: f64, y: f64| Point::<2>::new([Length::new::<meter>(x), Length::new::<meter>(y)]);
    let corners = [
        corner(low[0] - margin, low[1] - margin),
        corner(high[0] + margin, low[1] - margin),
        corner(high[0] + margin, high[1] + margin),
        corner(low[0] - margin, high[1] + margin),
    ];
    (0..4)
        .map(|index| Segment::Line {
            start: corners[index],
            end: corners[(index + 1) % 4],
        })
        .collect()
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
    use crate::{Edge, IntoLength, Point, dir, faces::Surface, point, sketches::Area};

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
    fn tilted_plane_through_a_cylinder_is_an_ellipse() {
        let plane = Plane::new(point!(0, 0, 0), dir!(1, 0, 1), dir!(0, 1, 0)).unwrap();
        let long = Solid::cylinder(1.m(), 4.m()).unwrap();
        for beside in [Beside::Above, Beside::Below] {
            assert_relative_eq!(
                area(&long, plane, beside),
                PI * 2f64.sqrt(),
                max_relative = 1e-11
            );
        }
        // the ends of a shorter cylinder cut off both ends of the ellipse
        let short = Solid::cylinder(1.m(), 1.m()).unwrap();
        let expected = 2f64.sqrt() * (0.75f64.sqrt() + 2. * 0.5f64.asin());
        assert_relative_eq!(
            area(&short, plane, Beside::Above),
            expected,
            max_relative = 1e-11
        );

        let far = long.translated(point!(9.m(), 0.m(), 0.m()));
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
