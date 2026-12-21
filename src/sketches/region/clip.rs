//! Construction of regions from loose pieces and their intersection with lines.

use crate::{
    Dir, IntoLength, Length, Point,
    core::tolerance::{COINCIDENCE, NEGLIGIBLE_AREA},
};

use super::{Bend, Loop, Region, Segment, Straight, boolean::chain};

/// The side of a line when looking along its direction.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Side {
    Left,
    Right,
}

/// A directed line or circle without ends.
#[derive(Clone, Copy, Debug, PartialEq)]
#[allow(dead_code)] // circles are only needed once parts are built on the native solid
pub(crate) enum Track<B: Bend = Straight> {
    Line {
        through: Point<2>,
        direction: Dir<2>,
    },
    Circle {
        center: Point<2>,
        radius: Length,
        counter_clockwise: bool,
    },
    /// Another kind of curve between two positions along it, which may stand for the same
    /// point if the curve is closed.
    Bent { bend: B, from: f64, to: f64 },
}

impl<B: Bend> Region<B> {
    /// Construct a `Region` from pieces of its boundary in any order, which have the region on
    /// their left.
    pub(crate) fn from_pieces(pieces: Vec<Segment<B>>) -> Option<Self> {
        let loops: Vec<_> = chain(pieces)
            .into_iter()
            .filter(|l| l.signed_area().abs() > NEGLIGIBLE_AREA)
            .map(|l| l.simplified())
            .collect();
        if loops.is_empty() {
            None
        } else {
            Some(Self(loops))
        }
    }

    /// Return true if pieces of a boundary can be connected without leaving any piece behind.
    pub(crate) fn are_closed(pieces: &[Segment<B>]) -> bool {
        let connected: usize = chain(pieces.to_vec()).iter().map(|l| l.0.len()).sum();
        connected == pieces.len()
    }

    /// Construct a `Region` from pieces of its boundary like [`Region::from_pieces`], where the
    /// region does not continue beyond a frame that surrounds all pieces.
    ///
    /// If the pieces only describe holes, the region is everything else within the frame.
    pub(crate) fn from_pieces_within(
        pieces: Vec<Segment<B>>,
        frame: Vec<Segment<B>>,
    ) -> Option<Self> {
        let mut region = Self::from_pieces(pieces)?;
        let has_hole_without_area = region.0.iter().enumerate().any(|(index, hole)| {
            let on_hole = hole.0[0].midpoint();
            let surrounding: i32 = region
                .0
                .iter()
                .enumerate()
                .filter(|(other, _)| *other != index)
                .map(|(_, other)| other.winding_number(on_hole))
                .sum();
            hole.signed_area().is_sign_negative() && surrounding <= 0
        });
        if has_hole_without_area {
            region.0.push(Loop(frame));
        }
        Some(region)
    }

    /// Construct a `Region` from closed boundaries, which run counter-clockwise around areas and
    /// clockwise around holes.
    pub(crate) fn from_boundaries(boundaries: Vec<Vec<Segment<B>>>) -> Option<Self> {
        let region = Self(
            boundaries
                .into_iter()
                .filter(|boundary| !boundary.is_empty())
                .map(Loop)
                .collect(),
        );
        if region.area() > NEGLIGIBLE_AREA {
            Some(region)
        } else {
            None
        }
    }

    /// Return this `Region` as it appears from the other side of its plane, in coordinates
    /// whose x-axis points the other way.
    pub(crate) fn seen_from_behind(&self) -> Self {
        Self(
            self.0
                .iter()
                .map(|l| Loop(l.0.iter().rev().map(Segment::seen_from_behind).collect()))
                .collect(),
        )
    }

    /// Return the pieces of a line or circle that are inside this `Region`, in its direction.
    ///
    /// Where the track runs along the boundary, it only counts as inside if the region is on the
    /// given side of the track. Pieces are not joined and a full circle results in at least two.
    pub(crate) fn clip(&self, track: Track<B>, side: Side) -> Vec<Segment<B>> {
        match track {
            Track::Line { through, direction } => self
                .clip_line(through, direction, side)
                .into_iter()
                .map(|(start, end)| Segment::Line { start, end })
                .collect(),
            Track::Circle {
                center,
                radius,
                counter_clockwise,
            } => {
                let start = center + Point::<2>::new([radius, 0.m()]);
                let halfway = center - Point::<2>::new([radius, 0.m()]);
                let arc = |start, end| Segment::Arc {
                    start,
                    end,
                    center,
                    counter_clockwise,
                };
                self.clip_halves([arc(start, halfway), arc(halfway, start)], side)
            }
            Track::Bent { bend, from, to } => {
                let halfway = (from + to) / 2.;
                let piece = |from: f64, to: f64| Segment::Bent {
                    start: bend.point_at(from),
                    end: bend.point_at(to),
                    bend,
                    from,
                    to,
                };
                self.clip_halves([piece(from, halfway), piece(halfway, to)], side)
            }
        }
    }

    /// Return the pieces of two consecutive segments that are inside this `Region`.
    fn clip_halves(&self, halves: [Segment<B>; 2], side: Side) -> Vec<Segment<B>> {
        let frames = [halves[0].frame(), halves[1].frame()];
        let cuts: Vec<Point<2>> = self
            .segments()
            .flat_map(|segment| {
                // segments that are far away from the track do not have to be looked at closely
                let frame = segment.frame();
                let mut points: Vec<Point<2>> = halves
                    .iter()
                    .zip(&frames)
                    .filter(|(_, own_frame)| !own_frame.is_apart_from(&frame))
                    .flat_map(|(half, _)| half.intersection_candidates(segment))
                    .collect();
                if points.is_empty() && frames.iter().all(|own| own.is_apart_from(&frame)) {
                    return points;
                }
                points.retain(|point| segment.contains(*point));
                // segments along the track meet it at their ends
                points.extend([segment.start(), segment.end()]);
                points
            })
            .collect();
        halves
            .iter()
            .flat_map(|half| half.split_at(&cuts))
            .filter(|piece| {
                piece.tangent_at(0.5).is_some_and(|direction| {
                    self.contains_beside(piece.midpoint(), direction, side)
                })
            })
            .collect()
    }

    /// Return the pieces of an infinite line that are inside this `Region`, in the direction of
    /// the line.
    ///
    /// Where the line runs along the boundary, it only counts as inside if the region is on the
    /// given side of the line. Pieces are not joined where the line meets the boundary.
    fn clip_line(
        &self,
        through: Point<2>,
        direction: Dir<2>,
        side: Side,
    ) -> Vec<(Point<2>, Point<2>)> {
        let line = Segment::Line {
            start: through,
            end: through + direction * 1.m(),
        };
        let is_on_line = |point: Point<2>| {
            (point - through).along(direction.perpendicular()).abs() < COINCIDENCE
        };

        let mut positions: Vec<Length> = self
            .segments()
            .flat_map(|segment| {
                let mut points = line.intersection_candidates(segment);
                points.retain(|point| segment.contains(*point));
                // segments along the line meet it at their ends instead of at intersections
                points.extend(
                    [segment.start(), segment.end()]
                        .into_iter()
                        .filter(|p| is_on_line(*p)),
                );
                points
            })
            .map(|point| (point - through).along(direction))
            .collect();
        positions.sort_by(|a, b| a.value.total_cmp(&b.value));
        positions.dedup_by(|a, b| (*a - *b).abs() < COINCIDENCE);

        positions
            .windows(2)
            .filter(|pair| {
                self.contains_beside(
                    through + direction * ((pair[0] + pair[1]) / 2.),
                    direction,
                    side,
                )
            })
            .map(|pair| (through + direction * pair[0], through + direction * pair[1]))
            .collect()
    }

    /// Return true if the location right next to a point is inside this `Region`, where next
    /// means on the given side when looking in a direction.
    fn contains_beside(&self, point: Point<2>, direction: Dir<2>, side: Side) -> bool {
        let boundary_direction = self.segments().find_map(|segment| {
            let position = segment.parameter_of(point)?;
            segment.tangent_at(position)
        });
        match (boundary_direction, side) {
            // the region is on the left of its boundary
            (Some(boundary), Side::Left) => boundary.dot(direction) > 0.,
            (Some(boundary), Side::Right) => boundary.dot(direction) < 0.,
            (None, _) => self.contains(point),
        }
    }
}

#[cfg(test)]
mod tests {
    use approx::assert_relative_eq;

    use core::f64::consts::{PI, TAU};

    use super::super::tests::{area, circle, rectangle};
    use super::*;
    use crate::{IntoLength, dir, point};

    fn p(x: f64, y: f64) -> Point<2> {
        point!(x.m(), y.m())
    }

    fn line(x1: f64, y1: f64, x2: f64, y2: f64) -> Segment {
        Segment::Line {
            start: p(x1, y1),
            end: p(x2, y2),
        }
    }

    #[test]
    fn from_pieces_in_any_order() {
        let pieces = vec![
            line(2., 2., 0., 2.),
            line(0., 0., 2., 0.),
            line(0., 2., 0., 0.),
            line(2., 0., 2., 2.),
        ];
        let region = Region::from_pieces(pieces).unwrap();
        assert_relative_eq!(area(&region), 4.);
    }

    #[test]
    fn from_pieces_merges_pieces_on_the_same_line() {
        let pieces = vec![
            line(0., 0., 1., 0.),
            line(1., 0., 2., 0.),
            line(2., 0., 2., 2.),
            line(2., 2., 0., 2.),
            line(0., 2., 0., 0.),
        ];
        let region = Region::from_pieces(pieces).unwrap();
        assert_eq!(region.areas()[0].0.segments().len(), 4);
    }

    #[test]
    fn from_pieces_with_hole() {
        let mut pieces = vec![
            line(0., 0., 3., 0.),
            line(3., 0., 3., 3.),
            line(3., 3., 0., 3.),
            line(0., 3., 0., 0.),
        ];
        pieces.extend([
            line(1., 1., 1., 2.),
            line(1., 2., 2., 2.),
            line(2., 2., 2., 1.),
            line(2., 1., 1., 1.),
        ]);
        let region = Region::from_pieces(pieces).unwrap();
        assert_relative_eq!(area(&region), 8.);
        assert_eq!(region.areas()[0].1.len(), 1);
    }

    #[test]
    fn from_pieces_without_area() {
        assert_eq!(Region::<Straight>::from_pieces(vec![]), None);
        assert_eq!(Region::from_pieces(vec![line(0., 0., 1., 0.)]), None);
    }

    #[test]
    fn clip_line_through_the_middle() {
        let square = rectangle(0., 0., 2., 2.);
        for side in [Side::Left, Side::Right] {
            assert_eq!(
                square.clip_line(p(-5., 1.), dir!(1, 0), side),
                vec![(p(0., 1.), p(2., 1.))]
            );
        }
    }

    #[test]
    fn clip_line_follows_the_direction_of_the_line() {
        let square = rectangle(0., 0., 2., 2.);
        assert_eq!(
            square.clip_line(p(5., 1.), dir!(-1, 0), Side::Left),
            vec![(p(2., 1.), p(0., 1.))]
        );
    }

    #[test]
    fn clip_line_outside() {
        let square = rectangle(0., 0., 2., 2.);
        assert_eq!(square.clip_line(p(0., 3.), dir!(1, 0), Side::Left), vec![]);
    }

    #[test]
    fn clip_line_along_the_boundary_only_counts_on_the_inner_side() {
        let square = rectangle(0., 0., 2., 2.);
        let along_bottom = |direction, side| square.clip_line(p(1., 0.), direction, side);
        assert_eq!(
            along_bottom(dir!(1, 0), Side::Left),
            vec![(p(0., 0.), p(2., 0.))]
        );
        assert_eq!(along_bottom(dir!(1, 0), Side::Right), vec![]);
        assert_eq!(along_bottom(dir!(-1, 0), Side::Left), vec![]);
        assert_eq!(
            along_bottom(dir!(-1, 0), Side::Right),
            vec![(p(2., 0.), p(0., 0.))]
        );
    }

    #[test]
    fn clip_line_through_a_corner_only() {
        let square = rectangle(0., 0., 2., 2.);
        assert_eq!(
            square.clip_line(p(-1., 1.), dir!(1, -1), Side::Left),
            vec![]
        );
        assert_eq!(
            square.clip_line(p(-1., 1.), dir!(1, -1), Side::Right),
            vec![]
        );
    }

    #[test]
    fn clip_line_through_opposite_corners() {
        let square = rectangle(0., 0., 2., 2.);
        let pieces = square.clip_line(p(0., 0.), dir!(1, 1), Side::Left);
        assert_eq!(pieces.len(), 1);
        assert_relative_eq!(pieces[0].0.distance_to(p(0., 0.)).value, 0.);
        assert_relative_eq!(
            pieces[0].1.distance_to(p(2., 2.)).value,
            0.,
            epsilon = 1e-12
        );
    }

    #[test]
    fn clip_line_skips_holes() {
        let frame = rectangle(0., 0., 3., 3.)
            .subtract(&rectangle(1., 1., 2., 2.))
            .unwrap();
        assert_eq!(
            frame.clip_line(p(0., 1.5), dir!(1, 0), Side::Left),
            vec![(p(0., 1.5), p(1., 1.5)), (p(2., 1.5), p(3., 1.5))]
        );
        // along the lower boundary of the hole, the frame is on the right
        assert_eq!(
            frame.clip_line(p(0., 1.), dir!(1, 0), Side::Right),
            vec![
                (p(0., 1.), p(1., 1.)),
                (p(1., 1.), p(2., 1.)),
                (p(2., 1.), p(3., 1.))
            ]
        );
        assert_eq!(
            frame.clip_line(p(0., 1.), dir!(1, 0), Side::Left),
            vec![(p(0., 1.), p(1., 1.)), (p(2., 1.), p(3., 1.))]
        );
    }

    fn swept(pieces: &[Segment]) -> f64 {
        pieces.iter().map(|piece| piece.sweep().abs().value).sum()
    }

    fn circle_track(x: f64, radius: f64, counter_clockwise: bool) -> Track {
        Track::Circle {
            center: p(x, 0.),
            radius: radius.m(),
            counter_clockwise,
        }
    }

    #[test]
    fn clip_circle_that_crosses_the_boundary() {
        let pieces = rectangle(0., -2., 2., 2.).clip(circle_track(0., 1., true), Side::Left);
        assert_relative_eq!(swept(&pieces), PI);
        for piece in pieces {
            assert!(piece.midpoint().x() > 0.m());
            assert!(matches!(
                piece,
                Segment::Arc {
                    counter_clockwise: true,
                    ..
                }
            ));
        }
    }

    #[test]
    fn clip_circle_inside_results_in_more_than_one_piece() {
        let pieces = rectangle(-2., -2., 2., 2.).clip(circle_track(0., 1., false), Side::Right);
        assert!(pieces.len() >= 2);
        assert_relative_eq!(swept(&pieces), TAU);
    }

    #[test]
    fn clip_circle_outside() {
        let pieces = rectangle(-2., -2., 2., 2.).clip(circle_track(5., 1., true), Side::Left);
        assert_eq!(pieces, vec![]);
    }

    #[test]
    fn clip_circle_along_the_boundary_depends_on_the_side() {
        let disc = circle(0., 0., 1.);
        assert_relative_eq!(
            swept(&disc.clip(circle_track(0., 1., true), Side::Left)),
            TAU
        );
        assert_eq!(disc.clip(circle_track(0., 1., true), Side::Right), vec![]);
        assert_eq!(disc.clip(circle_track(0., 1., false), Side::Left), vec![]);
        assert_relative_eq!(
            swept(&disc.clip(circle_track(0., 1., false), Side::Right)),
            TAU
        );
    }

    #[test]
    fn clip_line_as_track_results_in_segments() {
        let track = Track::Line {
            through: p(-5., 1.),
            direction: dir!(1, 0),
        };
        let pieces = rectangle(0., 0., 2., 2.).clip(track, Side::Left);
        assert_eq!(pieces, vec![line(0., 1., 2., 1.)]);
    }
}
