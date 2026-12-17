//! Closed shapes in 2D space bounded by lines and arcs.
//!
//! All operations on a `Sketch` that do not leave the sketch plane are computed here. Solids use
//! the same operations for the areas their faces cover on their surfaces.

mod bent;
mod boolean;
mod clip;
mod segment;

use core::f64::consts::TAU;

pub(crate) use bent::roots;
pub(crate) use clip::{Side, Track};
pub(crate) use segment::{Bend, Segment, Straight};
use uom::si::{angle::radian, area::square_meter, f64::Area, length::meter};

use crate::{Angle, Edge, Length, Point, core::tolerance::NEGLIGIBLE_AREA};

/// A closed chain of segments that does not intersect itself.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Loop<B: Bend = Straight>(Vec<Segment<B>>);
impl<B: Bend> Loop<B> {
    pub(crate) fn segments(&self) -> &[Segment<B>] {
        &self.0
    }

    /// Return the signed areas this loop consists of, each with its center of mass.
    fn area_contributions(&self) -> impl Iterator<Item = (Area, Point<2>)> {
        self.0.iter().flat_map(Segment::area_contributions)
    }

    /// Return the enclosed area, which is negative for clockwise loops.
    fn signed_area(&self) -> Area {
        self.area_contributions()
            .fold(Area::new::<square_meter>(0.), |sum, (area, _)| sum + area)
    }

    fn reversed(&self) -> Self {
        Self(self.0.iter().rev().map(Segment::reversed).collect())
    }

    /// Return how often this loop winds counter-clockwise around a point that does not lie on it.
    fn winding_number(&self, point: Point<2>) -> i32 {
        let angle: f64 = self
            .0
            .iter()
            .map(|s| s.winding_angle(point).get::<radian>())
            .sum();
        (angle / TAU).round() as i32
    }

    fn mapped(&self, map: impl Fn(&Segment<B>) -> Segment<B>) -> Self {
        Self(self.0.iter().map(map).collect())
    }

    /// Return this loop with consecutive segments on the same line or circle merged.
    fn simplified(&self) -> Self {
        let mut segments = self.0.clone();
        let mut index = 0;
        while segments.len() > 2 && index < segments.len() {
            let next_index = (index + 1) % segments.len();
            match segments[index].merged_with(&segments[next_index]) {
                Some(merged) => {
                    segments[index] = merged;
                    segments.remove(next_index);
                    index = 0;
                }
                None => index += 1,
            }
        }
        Self(segments)
    }
}

/// One or more areas in 2D space, which may contain holes.
///
/// The boundaries of the areas are counter-clockwise loops and the boundaries of holes are
/// clockwise loops, so the area is always to the left when travelling along a segment.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Region<B: Bend = Straight>(Vec<Loop<B>>);
impl Region {
    /// Return this `Region` moved by a vector.
    pub(crate) fn translated(&self, displacement: Point<2>) -> Self {
        Self(
            self.0
                .iter()
                .map(|l| l.mapped(|s| s.translated(displacement)))
                .collect(),
        )
    }

    /// Return this `Region` rotated counter-clockwise around a point.
    pub(crate) fn rotated(&self, around: Point<2>, angle: Angle) -> Self {
        Self(
            self.0
                .iter()
                .map(|l| l.mapped(|s| s.rotated(around, angle)))
                .collect(),
        )
    }

    /// Return this `Region` scaled by a factor relative to a fixed point or `None` if nothing is
    /// left of it.
    pub(crate) fn scaled(&self, fixed_point: Point<2>, factor: f64) -> Option<Self> {
        let scaled = Self(
            self.0
                .iter()
                .map(|l| l.mapped(|s| s.scaled(fixed_point, factor)))
                .collect(),
        );
        if scaled.area() < NEGLIGIBLE_AREA {
            None
        } else {
            Some(scaled)
        }
    }
}

impl<B: Bend> Region<B> {
    /// Construct the `Region` enclosed by a closed chain of edges or return `None` if they do
    /// not enclose an area.
    pub(crate) fn from_edges(edges: &[Edge]) -> Option<Self> {
        let mut segments: Vec<Segment<B>> = edges.iter().flat_map(Segment::from_edge).collect();
        if segments.len() < 2 {
            return None;
        }
        // close gaps that are smaller than the length of the ignored edges
        for index in 0..segments.len() {
            let previous_end = segments[(index + segments.len() - 1) % segments.len()].end();
            segments[index] = segments[index].with_start(previous_end);
        }

        let boundary = Loop(segments);
        let area = boundary.signed_area();
        if area.abs() < NEGLIGIBLE_AREA {
            None
        } else if area.is_sign_negative() {
            Some(Self(vec![boundary.reversed()]))
        } else {
            Some(Self(vec![boundary]))
        }
    }

    /// Return the area spanned by this `Region`.
    pub(crate) fn area(&self) -> Area {
        self.0.iter().fold(Area::new::<square_meter>(0.), |sum, l| {
            sum + l.signed_area()
        })
    }

    /// Return the center of mass of this `Region`.
    pub(crate) fn center(&self) -> Point<2> {
        let total_area = self.area();
        self.0.iter().flat_map(Loop::area_contributions).fold(
            Point::<2>::origin(),
            |center, (area, area_center)| {
                let share: f64 = (area / total_area).into();
                center + area_center * share
            },
        )
    }

    /// Return a point inside this `Region` that is neither on its boundary nor in a place that
    /// stands out, like its center.
    pub(crate) fn unremarkable_point(&self) -> Option<Point<2>> {
        let is_inside = |point: &Point<2>| {
            self.segments().all(|segment| !segment.contains(*point)) && self.contains(*point)
        };
        let size = self.area().sqrt();
        let beside_center = [0.3, 0.1, 0.03, 0.01]
            .into_iter()
            .map(|share| self.center() + Point::<2>::new([size * 0.31, size * 0.17]) * share);
        let beside_boundary = self.segments().flat_map(|segment| {
            let inward = segment
                .tangent_at(0.37)
                .map(|direction| direction.perpendicular());
            [1e-2, 1e-4, 1e-6].into_iter().filter_map(move |share| {
                Some(segment.point_at(0.37) + inward? * (segment.length() * share))
            })
        });
        beside_center.chain(beside_boundary).find(is_inside)
    }

    /// Return the largest distance of this `Region` from the origin.
    pub(crate) fn extent(&self) -> Length {
        let origin = Point::<2>::origin();
        self.segments()
            .flat_map(|segment| {
                let mut candidates = vec![segment.start(), segment.end()];
                if let Segment::Arc { start, center, .. } = *segment
                    && let Ok(outward) = center.direction_from(origin)
                {
                    let furthest = center + outward * start.distance_to(center);
                    if segment.contains(furthest) {
                        candidates.push(furthest);
                    }
                }
                if let Segment::Bent { .. } = segment {
                    candidates.extend((1..32).map(|step| segment.point_at(step as f64 / 32.)));
                }
                candidates
            })
            .map(|point| point.distance_to(origin))
            .fold(Length::new::<meter>(0.), Length::max)
    }

    /// Return true if a point that does not lie on the boundary is inside this `Region`.
    pub(crate) fn contains(&self, point: Point<2>) -> bool {
        let winding_number: i32 = self.0.iter().map(|l| l.winding_number(point)).sum();
        winding_number != 0
    }

    pub(crate) fn segments(&self) -> impl Iterator<Item = &Segment<B>> {
        self.0.iter().flat_map(|l| l.0.iter())
    }

    /// Return the separate areas of this `Region` as pairs of an outer boundary and the
    /// boundaries of the holes inside it.
    pub(crate) fn areas(&self) -> Vec<(Loop<B>, Vec<Loop<B>>)> {
        let (boundaries, holes): (Vec<&Loop<B>>, Vec<&Loop<B>>) = self
            .0
            .iter()
            .partition(|l| l.signed_area().is_sign_positive());
        let mut areas: Vec<(Loop<B>, Vec<Loop<B>>)> = boundaries
            .iter()
            .map(|boundary| ((*boundary).clone(), vec![]))
            .collect();

        for hole in holes {
            let point_on_hole = hole.0[0].midpoint();
            let surrounding_boundary = boundaries
                .iter()
                .enumerate()
                .filter(|(_, boundary)| boundary.winding_number(point_on_hole) != 0)
                .min_by(|(_, a), (_, b)| a.signed_area().value.total_cmp(&b.signed_area().value));
            if let Some((index, _)) = surrounding_boundary {
                areas[index].1.push(hole.clone());
            }
        }
        areas
    }
}

#[cfg(test)]
mod tests {
    use core::f64::consts::PI;

    use approx::assert_relative_eq;

    use super::*;
    use crate::{IntoAngle, IntoLength, point};

    pub(in crate::sketches::region) fn area(region: &Region) -> f64 {
        region.area().get::<square_meter>()
    }

    pub(in crate::sketches::region) fn center(region: &Region) -> (f64, f64) {
        let point = region.center();
        (point.x().value, point.y().value)
    }

    fn p(x: f64, y: f64) -> Point<2> {
        point!(x.m(), y.m())
    }

    pub(in crate::sketches::region) fn rectangle(x1: f64, y1: f64, x2: f64, y2: f64) -> Region {
        Region::from_edges(&[
            Edge::Line(point!(x1.m(), y1.m()), point!(x2.m(), y1.m())),
            Edge::Line(point!(x2.m(), y1.m()), point!(x2.m(), y2.m())),
            Edge::Line(point!(x2.m(), y2.m()), point!(x1.m(), y2.m())),
            Edge::Line(point!(x1.m(), y2.m()), point!(x1.m(), y1.m())),
        ])
        .unwrap()
    }

    pub(in crate::sketches::region) fn circle(x: f64, y: f64, radius: f64) -> Region {
        Region::from_edges(&[
            Edge::Arc(
                point!((x - radius).m(), y.m()),
                point!(x.m(), (y - radius).m()),
                point!((x + radius).m(), y.m()),
            ),
            Edge::Arc(
                point!((x + radius).m(), y.m()),
                point!(x.m(), (y + radius).m()),
                point!((x - radius).m(), y.m()),
            ),
        ])
        .unwrap()
    }

    fn semicircle() -> Region {
        Region::from_edges(&[
            Edge::Arc(
                point!(-1.m(), 0.m()),
                point!(0.m(), 1.m()),
                point!(1.m(), 0.m()),
            ),
            Edge::Line(point!(1.m(), 0.m()), point!(-1.m(), 0.m())),
        ])
        .unwrap()
    }

    #[test]
    fn from_edges_without_area() {
        assert_eq!(Region::<Straight>::from_edges(&[]), None);
        assert_eq!(
            Region::<Straight>::from_edges(&[
                Edge::Line(point!(0, 0), point!(1.m(), 0.m())),
                Edge::Line(point!(1.m(), 0.m()), point!(0, 0)),
            ]),
            None
        );
    }

    #[test]
    fn from_edges_clockwise_equals_counter_clockwise() {
        let clockwise = semicircle();
        let counter_clockwise = Region::from_edges(&[
            Edge::Line(point!(-1.m(), 0.m()), point!(1.m(), 0.m())),
            Edge::Arc(
                point!(1.m(), 0.m()),
                point!(0.m(), 1.m()),
                point!(-1.m(), 0.m()),
            ),
        ])
        .unwrap();
        assert_relative_eq!(area(&clockwise), area(&counter_clockwise));
        assert!(area(&clockwise) > 0.);
    }

    #[test]
    fn from_edges_full_circle_arc() {
        let region = Region::from_edges(&[Edge::Arc(
            point!(-1.m(), 0.m()),
            point!(1.m(), 0.m()),
            point!(-1.m(), 0.m()),
        )])
        .unwrap();
        assert_relative_eq!(area(&region), PI);
    }

    #[test]
    fn area_of_rectangle() {
        assert_relative_eq!(area(&rectangle(1., 1., 3., 4.)), 6.)
    }

    #[test]
    fn area_of_circle() {
        assert_relative_eq!(area(&circle(2., 3., 1.)), PI, max_relative = 1e-12)
    }

    #[test]
    fn area_of_semicircle() {
        assert_relative_eq!(area(&semicircle()), PI / 2., max_relative = 1e-12)
    }

    #[test]
    fn center_of_rectangle() {
        let center = center(&rectangle(1., 1., 3., 4.));
        assert_relative_eq!(center.0, 2.);
        assert_relative_eq!(center.1, 2.5);
    }

    #[test]
    fn center_of_circle() {
        let center = center(&circle(2., 3., 1.));
        assert_relative_eq!(center.0, 2., max_relative = 1e-12);
        assert_relative_eq!(center.1, 3., max_relative = 1e-12);
    }

    #[test]
    fn center_of_semicircle() {
        let center = center(&semicircle());
        assert_relative_eq!(center.0, 0., epsilon = 1e-12);
        assert_relative_eq!(center.1, 4. / (3. * PI), max_relative = 1e-12);
    }

    #[test]
    fn contains_point() {
        let region = semicircle();
        assert!(region.contains(p(0., 0.5)));
        assert!(region.contains(p(0.9, 0.1)));
        assert!(!region.contains(p(0., -0.5)));
        assert!(!region.contains(p(0.9, 0.9)));
        assert!(!region.contains(p(2., 0.5)));
    }

    #[test]
    fn contains_point_on_chord_of_arcs() {
        let region = circle(0., 0., 2.);
        assert!(region.contains(p(0., 0.)));
        assert!(region.contains(p(1., 0.)));
        assert!(!region.contains(p(3., 0.)));
        assert_eq!(region.0[0].reversed().winding_number(p(1., 0.)), -1);
    }

    #[test]
    fn translated() {
        let center = center(&semicircle().translated(p(2., 3.)));
        assert_relative_eq!(center.0, 2., max_relative = 1e-12);
        assert_relative_eq!(center.1, 3. + 4. / (3. * PI), max_relative = 1e-12);
    }

    #[test]
    fn rotated() {
        let region = semicircle().rotated(p(1., 0.), 90.deg());
        assert_relative_eq!(area(&region), PI / 2., max_relative = 1e-12);
        assert_relative_eq!(center(&region).0, 1. - 4. / (3. * PI), max_relative = 1e-12);
        assert_relative_eq!(center(&region).1, -1., max_relative = 1e-12);
    }

    #[test]
    fn scaled() {
        let region = semicircle().scaled(p(1., 0.), 2.).unwrap();
        assert_relative_eq!(area(&region), 2. * PI, max_relative = 1e-12);
        assert_relative_eq!(center(&region).0, -1., max_relative = 1e-12);
        assert_relative_eq!(center(&region).1, 8. / (3. * PI), max_relative = 1e-12);
    }

    #[test]
    fn scaled_by_negative_factor_keeps_area_positive() {
        let region = semicircle().scaled(p(0., 0.), -1.).unwrap();
        assert_relative_eq!(area(&region), PI / 2., max_relative = 1e-12);
        assert_relative_eq!(center(&region).1, -4. / (3. * PI), max_relative = 1e-12);
    }

    #[test]
    fn scaled_by_zero() {
        assert_eq!(semicircle().scaled(p(0., 0.), 0.), None)
    }
}
