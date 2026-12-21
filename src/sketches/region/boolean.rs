//! Boolean operations on `Region`s.
//!
//! All three operations follow the same steps: the boundaries of both regions are split wherever
//! they meet, every piece is classified by where it lies relative to the other region, the pieces
//! that bound the result are selected and finally chained into new loops.

use crate::{Dir, Point, core::tolerance::COINCIDENCE};

use super::{Bend, Loop, Region, Segment, segment::Frame};

/// Where a piece of the boundary of one region lies relative to another region.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Location {
    Inside,
    Outside,
    /// On the boundary of the other region, which runs in the same direction.
    OnBoundarySameDirection,
    /// On the boundary of the other region, which runs in the opposite direction.
    OnBoundaryOppositeDirection,
}

impl<B: Bend> Region<B> {
    /// Return the union of this `Region` and another.
    pub(crate) fn add(&self, other: &Self) -> Option<Self> {
        combine(
            self,
            other,
            |location| {
                matches!(
                    location,
                    Location::Outside | Location::OnBoundarySameDirection
                )
            },
            |location| location == Location::Outside,
            false,
        )
    }

    /// Return the area this `Region` shares with another.
    pub(crate) fn intersect(&self, other: &Self) -> Option<Self> {
        combine(
            self,
            other,
            |location| {
                matches!(
                    location,
                    Location::Inside | Location::OnBoundarySameDirection
                )
            },
            |location| location == Location::Inside,
            false,
        )
    }

    /// Return this `Region` without the area it shares with another.
    pub(crate) fn subtract(&self, other: &Self) -> Option<Self> {
        combine(
            self,
            other,
            |location| {
                matches!(
                    location,
                    Location::Outside | Location::OnBoundaryOppositeDirection
                )
            },
            |location| location == Location::Inside,
            true,
        )
    }
}

/// Construct a `Region` from the pieces of the boundaries of two regions selected by their
/// location relative to the other region.
///
/// Pieces of the second region that lie on the boundary of the first are never selected, because
/// the first region already contributes them.
fn combine<B: Bend>(
    region1: &Region<B>,
    region2: &Region<B>,
    keep_from_region1: impl Fn(Location) -> bool,
    keep_from_region2: impl Fn(Location) -> bool,
    reverse_region2: bool,
) -> Option<Region<B>> {
    let pieces1 = split_at_other(region1, region2);
    let pieces2 = split_at_other(region2, region1);

    let mut selected: Vec<Segment<B>> = pieces1
        .into_iter()
        .filter(|piece| keep_from_region1(locate(piece, region2)))
        .collect();
    selected.extend(
        pieces2
            .into_iter()
            .filter(|piece| keep_from_region2(locate(piece, region1)))
            .map(|piece| {
                if reverse_region2 {
                    piece.reversed()
                } else {
                    piece
                }
            }),
    );

    Region::from_pieces(selected)
}

/// Return the segments of a region split at every point where they meet the boundary of another.
fn split_at_other<B: Bend>(region: &Region<B>, other: &Region<B>) -> Vec<Segment<B>> {
    let others: Vec<(&Segment<B>, Frame)> = other
        .segments()
        .map(|segment| (segment, segment.frame()))
        .collect();
    region
        .segments()
        .flat_map(|segment| {
            let frame = segment.frame();
            let mut points = vec![];
            for (other_segment, other_frame) in &others {
                // segments that are far apart do not have to be looked at closely
                if frame.is_apart_from(other_frame) {
                    continue;
                }
                let mut candidates = segment.intersection_candidates(other_segment);
                // overlapping segments meet at their ends instead of at intersections
                candidates.extend([other_segment.start(), other_segment.end()]);
                points.extend(
                    candidates
                        .into_iter()
                        .filter(|p| segment.contains(*p) && other_segment.contains(*p)),
                );
            }
            segment.split_at(&points)
        })
        .collect()
}

/// Return where a piece of a boundary lies relative to a region whose boundary it does not cross.
fn locate<B: Bend>(piece: &Segment<B>, region: &Region<B>) -> Location {
    let midpoint = piece.midpoint();
    for segment in region.segments() {
        let Some(t) = segment.parameter_of(midpoint) else {
            continue;
        };
        if let (Some(direction), Some(other)) = (piece.tangent_at(0.5), segment.tangent_at(t)) {
            return if direction.dot(other) > 0. {
                Location::OnBoundarySameDirection
            } else {
                Location::OnBoundaryOppositeDirection
            };
        }
    }
    if region.contains(midpoint) {
        Location::Inside
    } else {
        Location::Outside
    }
}

/// Connect directed segments into closed loops.
///
/// Where more than one segment continues from a point, the one turning furthest to the left is
/// followed, which keeps areas that only touch in a point separate.
pub(super) fn chain<B: Bend>(segments: Vec<Segment<B>>) -> Vec<Loop<B>> {
    let is_connected = |a: Point<2>, b: Point<2>| a.distance_to(b) < COINCIDENCE * 10.;
    let mut unused = segments;
    let mut loops = vec![];

    while let Some(first) = unused.pop() {
        let mut current_loop = vec![first];
        let mut last = first;
        loop {
            if is_connected(last.end(), first.start()) {
                loops.push(close(current_loop));
                break;
            }
            let next = unused
                .iter()
                .enumerate()
                .filter(|(_, candidate)| is_connected(candidate.start(), last.end()))
                .map(|(index, candidate)| {
                    let turn = left_turn(last.tangent_at(1.), candidate.tangent_at(0.));
                    (index, turn)
                })
                .max_by(|a, b| a.1.total_cmp(&b.1));
            match next {
                Some((index, _)) => {
                    last = unused.swap_remove(index);
                    current_loop.push(last);
                }
                // the chain can not be closed, which only happens for degenerate input
                None => break,
            }
        }
    }
    loops
}

/// Return the angle in radians by which the direction changes to the left.
fn left_turn(incoming: Option<Dir<2>>, outgoing: Option<Dir<2>>) -> f64 {
    match (incoming, outgoing) {
        (Some(incoming), Some(outgoing)) => incoming.angle_to(outgoing).value,
        _ => 0.,
    }
}

/// Remove the gaps between consecutive segments that result from limited precision.
fn close<B: Bend>(segments: Vec<Segment<B>>) -> Loop<B> {
    let count = segments.len();
    Loop(
        (0..count)
            .map(|index| segments[index].with_start(segments[(index + count - 1) % count].end()))
            .collect(),
    )
}

#[cfg(test)]
mod tests {
    use core::f64::consts::PI;

    use approx::assert_relative_eq;

    use super::super::tests::{area, center, circle, rectangle};
    use super::*;

    fn segment_count(region: &Region) -> usize {
        region.segments().count()
    }

    #[test]
    fn add_overlapping_rectangles() {
        let union = rectangle(0., 0., 2., 2.)
            .add(&rectangle(1., 1., 3., 3.))
            .unwrap();
        assert_relative_eq!(area(&union), 7.);
        assert_eq!(union.0.len(), 1);
        assert_eq!(segment_count(&union), 8);
    }

    #[test]
    fn add_rectangles_sharing_an_edge() {
        let union = rectangle(0., 0., 1., 2.)
            .add(&rectangle(1., 0., 2., 2.))
            .unwrap();
        assert_relative_eq!(area(&union), 4.);
        assert_eq!(union.0.len(), 1);
        assert_eq!(segment_count(&union), 4);
    }

    #[test]
    fn add_rectangles_sharing_part_of_an_edge() {
        let union = rectangle(0., 0., 1., 2.)
            .add(&rectangle(1., 1., 2., 3.))
            .unwrap();
        assert_relative_eq!(area(&union), 4.);
        assert_eq!(union.0.len(), 1);
        assert_eq!(segment_count(&union), 8);
    }

    #[test]
    fn add_disjoint_rectangles() {
        let union = rectangle(0., 0., 1., 1.)
            .add(&rectangle(3., 0., 4., 1.))
            .unwrap();
        assert_relative_eq!(area(&union), 2.);
        assert_eq!(union.areas().len(), 2);
    }

    #[test]
    fn add_rectangles_touching_in_a_corner() {
        let union = rectangle(0., 0., 1., 1.)
            .add(&rectangle(1., 1., 2., 2.))
            .unwrap();
        assert_relative_eq!(area(&union), 2.);
        assert_eq!(union.areas().len(), 2);
    }

    #[test]
    fn add_identical_regions() {
        let union = circle(0., 0., 1.).add(&circle(0., 0., 1.)).unwrap();
        assert_relative_eq!(area(&union), PI, max_relative = 1e-12);
        assert_eq!(union.0.len(), 1);
    }

    #[test]
    fn add_contained_region() {
        let union = rectangle(-2., -2., 2., 2.)
            .add(&circle(0., 0., 1.))
            .unwrap();
        assert_relative_eq!(area(&union), 16.);
        assert_eq!(union.0.len(), 1);
    }

    #[test]
    fn add_closes_hole() {
        let ring = circle(0., 0., 2.).subtract(&circle(0., 0., 1.)).unwrap();
        let union = ring.add(&circle(0., 0., 1.5)).unwrap();
        assert_relative_eq!(area(&union), 4. * PI, max_relative = 1e-12);
        assert_eq!(union.0.len(), 1);
    }

    #[test]
    fn add_rectangle_and_circles_to_stadium() {
        let stadium = rectangle(-1., -1., 1., 1.)
            .add(&circle(1., 0., 1.))
            .unwrap()
            .add(&circle(-1., 0., 1.))
            .unwrap();
        assert_relative_eq!(area(&stadium), 4. + PI, max_relative = 1e-12);
        assert_eq!(stadium.0.len(), 1);
        assert_eq!(segment_count(&stadium), 4);
    }

    #[test]
    fn intersect_overlapping_rectangles() {
        let intersection = rectangle(0., 0., 2., 2.)
            .intersect(&rectangle(1., 1., 3., 3.))
            .unwrap();
        assert_relative_eq!(area(&intersection), 1.);
        assert_relative_eq!(center(&intersection).0, 1.5);
        assert_relative_eq!(center(&intersection).1, 1.5);
    }

    #[test]
    fn intersect_identical_regions() {
        let intersection = circle(1., 2., 1.).intersect(&circle(1., 2., 1.)).unwrap();
        assert_relative_eq!(area(&intersection), PI, max_relative = 1e-12);
    }

    #[test]
    fn intersect_contained_region() {
        let intersection = rectangle(-2., -2., 2., 2.)
            .intersect(&circle(0., 0., 1.))
            .unwrap();
        assert_relative_eq!(area(&intersection), PI, max_relative = 1e-12);
    }

    #[test]
    fn intersect_circles_to_lens() {
        let lens = circle(0., 0., 1.).intersect(&circle(1., 0., 1.)).unwrap();
        assert_relative_eq!(
            area(&lens),
            2. * PI / 3. - f64::sqrt(3.) / 2.,
            max_relative = 1e-12
        );
        assert_relative_eq!(center(&lens).0, 0.5, max_relative = 1e-12);
        assert_eq!(segment_count(&lens), 2);
    }

    #[test]
    fn intersect_without_overlap() {
        assert_eq!(
            rectangle(0., 0., 1., 1.).intersect(&rectangle(3., 0., 4., 1.)),
            None
        );
        assert_eq!(
            rectangle(0., 0., 1., 1.).intersect(&rectangle(1., 0., 2., 1.)),
            None
        );
        assert_eq!(
            rectangle(0., 0., 1., 1.).intersect(&rectangle(1., 1., 2., 2.)),
            None
        );
        assert_eq!(circle(0., 0., 1.).intersect(&circle(2., 0., 1.)), None);
    }

    #[test]
    fn intersect_rectangle_with_tangent_circle() {
        let intersection = rectangle(-1., -1., 1., 1.)
            .intersect(&circle(0., 0., 1.))
            .unwrap();
        assert_relative_eq!(area(&intersection), PI, max_relative = 1e-9);
    }

    #[test]
    fn subtract_overlapping_rectangles() {
        let difference = rectangle(0., 0., 2., 2.)
            .subtract(&rectangle(1., 1., 3., 3.))
            .unwrap();
        assert_relative_eq!(area(&difference), 3.);
        assert_eq!(segment_count(&difference), 6);
    }

    #[test]
    fn subtract_makes_hole() {
        let difference = rectangle(-1., -1., 1., 1.)
            .subtract(&circle(0., 0., 0.5))
            .unwrap();
        assert_relative_eq!(area(&difference), 4. - PI / 4., max_relative = 1e-12);
        let areas = difference.areas();
        assert_eq!(areas.len(), 1);
        assert_eq!(areas[0].1.len(), 1);
    }

    #[test]
    fn subtract_half_sharing_edges() {
        let difference = rectangle(0., 0., 2., 2.)
            .subtract(&rectangle(1., 0., 2., 2.))
            .unwrap();
        assert_relative_eq!(area(&difference), 2.);
        assert_relative_eq!(center(&difference).0, 0.5);
        assert_eq!(segment_count(&difference), 4);
    }

    #[test]
    fn subtract_splits_into_two_areas() {
        let difference = rectangle(0., 0., 3., 1.)
            .subtract(&rectangle(1., -1., 2., 2.))
            .unwrap();
        assert_relative_eq!(area(&difference), 2.);
        assert_eq!(difference.areas().len(), 2);
    }

    #[test]
    fn subtract_everything() {
        assert_eq!(
            rectangle(0., 0., 1., 1.).subtract(&rectangle(0., 0., 1., 1.)),
            None
        );
        assert_eq!(
            circle(0., 0., 1.).subtract(&rectangle(-2., -2., 2., 2.)),
            None
        );
    }

    #[test]
    fn subtract_without_overlap() {
        let square = rectangle(0., 0., 1., 1.);
        for other in [rectangle(3., 0., 4., 1.), rectangle(1., 0., 2., 1.)] {
            let difference = square.subtract(&other).unwrap();
            assert_relative_eq!(area(&difference), 1.);
            assert_relative_eq!(center(&difference).0, 0.5);
            assert_eq!(segment_count(&difference), 4);
        }
    }

    #[test]
    fn subtract_island_inside_hole_is_kept() {
        let ring = circle(0., 0., 3.).subtract(&circle(0., 0., 2.)).unwrap();
        let with_island = ring.add(&circle(0., 0., 1.)).unwrap();
        let difference = with_island
            .subtract(&rectangle(-0.5, -0.5, 0.5, 0.5))
            .unwrap();
        assert_relative_eq!(
            area(&difference),
            9. * PI - 4. * PI + PI - 1.,
            max_relative = 1e-12
        );
        let areas = difference.areas();
        assert_eq!(areas.len(), 2);
        assert_eq!(areas.iter().map(|(_, holes)| holes.len()).sum::<usize>(), 2);
    }

    #[test]
    fn millimeter_scale() {
        let lens = circle(0., 0., 0.001)
            .intersect(&circle(0.001, 0., 0.001))
            .unwrap();
        assert_relative_eq!(
            area(&lens),
            (2. * PI / 3. - f64::sqrt(3.) / 2.) * 1e-6,
            max_relative = 1e-9
        );
    }
}
