//! Construction of regions from loose pieces and their intersection with lines.

use crate::{
    Dir, IntoLength, Length, Point,
    core::tolerance::{COINCIDENCE, NEGLIGIBLE_AREA},
};

use super::{Loop, Region, Segment, boolean::chain};

/// The side of a line when looking along its direction.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Side {
    Left,
    Right,
}

impl Region {
    /// Construct a `Region` from pieces of its boundary in any order, which have the region on
    /// their left.
    pub(crate) fn from_pieces(pieces: Vec<Segment>) -> Option<Self> {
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

    /// Construct a `Region` from closed boundaries, which run counter-clockwise around areas and
    /// clockwise around holes.
    pub(crate) fn from_boundaries(boundaries: Vec<Vec<Segment>>) -> Option<Self> {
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
    /// whose x- and y-axis are swapped.
    pub(crate) fn seen_from_behind(&self) -> Self {
        Self(
            self.0
                .iter()
                .map(|l| Loop(l.0.iter().rev().map(Segment::seen_from_behind).collect()))
                .collect(),
        )
    }

    /// Return the pieces of an infinite line that are inside this `Region`, in the direction of
    /// the line.
    ///
    /// Where the line runs along the boundary, it only counts as inside if the region is on the
    /// given side of the line. Pieces are not joined where the line meets the boundary.
    pub(crate) fn clip_line(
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

    use super::super::tests::{area, rectangle};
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
        assert_eq!(Region::from_pieces(vec![]), None);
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
}
