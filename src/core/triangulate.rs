//! Triangulation of polygons.

use uom::si::{area::square_meter, f64::Area};

use crate::Point;

/// Divide a polygon with holes into triangles that run counter-clockwise.
///
/// The triangles refer to the points by their position in the list of all points, which starts
/// with the points of the outer boundary and continues with the points of the holes in the given
/// order. No points are added or left out, so neighboring polygons that share points on their
/// boundary also share the sides of their triangles.
pub(crate) fn triangulate(outer: &[Point<2>], holes: &[Vec<Point<2>>]) -> Vec<[usize; 3]> {
    let points: Vec<Point<2>> = outer
        .iter()
        .chain(holes.iter().flatten())
        .copied()
        .collect();
    let polygon = Polygon { points: &points };

    let mut ring: Vec<usize> = (0..outer.len()).collect();
    if polygon.signed_area(&ring) < no_area() {
        ring.reverse();
    }

    let mut first_point = outer.len();
    let mut hole_rings: Vec<Vec<usize>> = holes
        .iter()
        .map(|hole| {
            let mut hole_ring: Vec<usize> = (first_point..first_point + hole.len()).collect();
            first_point += hole.len();
            if polygon.signed_area(&hole_ring) > no_area() {
                hole_ring.reverse();
            }
            hole_ring
        })
        .filter(|hole_ring| hole_ring.len() >= 3)
        .collect();
    // holes further right can not hide the connection of a hole to the outer boundary
    hole_rings.sort_by(|a, b| polygon.rightmost(b).1.total_cmp(&polygon.rightmost(a).1));
    while !hole_rings.is_empty() {
        let hole_ring = hole_rings.remove(0);
        ring = polygon.connected(ring, &hole_ring, &hole_rings);
    }

    polygon.clip_ears(ring)
}

fn no_area() -> Area {
    Area::new::<square_meter>(0.)
}

struct Polygon<'a> {
    points: &'a [Point<2>],
}
impl Polygon<'_> {
    fn signed_area(&self, ring: &[usize]) -> Area {
        (0..ring.len()).fold(no_area(), |sum, position| {
            let next = ring[(position + 1) % ring.len()];
            sum + self.points[ring[position]].cross(self.points[next]) / 2.
        })
    }

    /// Return twice the area of the triangle between three points, which is positive if they run
    /// counter-clockwise.
    fn turn(&self, a: usize, b: usize, c: usize) -> Area {
        (self.points[b] - self.points[a]).cross(self.points[c] - self.points[a])
    }

    /// Return the position of the point of a ring that is furthest in x-direction and its
    /// x-coordinate in meters.
    fn rightmost(&self, ring: &[usize]) -> (usize, f64) {
        ring.iter()
            .map(|point| self.points[*point].x().value)
            .enumerate()
            .fold((0, f64::NEG_INFINITY), |best, (position, x)| {
                if x > best.1 { (position, x) } else { best }
            })
    }

    /// Return true if the lines between two pairs of points cross each other.
    fn crosses(&self, a: usize, b: usize, c: usize, d: usize) -> bool {
        let opposite = |first: Area, second: Area| {
            (first > no_area() && second < no_area()) || (first < no_area() && second > no_area())
        };
        opposite(self.turn(a, b, c), self.turn(a, b, d))
            && opposite(self.turn(c, d, a), self.turn(c, d, b))
    }

    /// Return true if a point lies in the corner at a position of a ring, on the inner side.
    fn is_in_corner(&self, ring: &[usize], position: usize, point: usize) -> bool {
        let previous = ring[(position + ring.len() - 1) % ring.len()];
        let current = ring[position];
        let next = ring[(position + 1) % ring.len()];
        let left_of_incoming = self.turn(previous, current, point) > no_area();
        let left_of_outgoing = self.turn(current, next, point) > no_area();
        if self.turn(previous, current, next) >= no_area() {
            left_of_incoming && left_of_outgoing
        } else {
            left_of_incoming || left_of_outgoing
        }
    }

    /// Return a ring that includes a hole by running to the hole and back along the same line.
    fn connected(
        &self,
        ring: Vec<usize>,
        hole: &[usize],
        other_holes: &[Vec<usize>],
    ) -> Vec<usize> {
        let hole_position = self.rightmost(hole).0;
        let hole_point = hole[hole_position];
        let is_visible = |position: usize| {
            let target = ring[position];
            let blocks = |edges: &[usize]| {
                (0..edges.len()).any(|i| {
                    self.crosses(hole_point, target, edges[i], edges[(i + 1) % edges.len()])
                })
            };
            self.is_in_corner(&ring, position, hole_point)
                && !blocks(&ring)
                && !blocks(hole)
                && !other_holes.iter().any(|other| blocks(other))
        };
        let nearest = (0..ring.len())
            .filter(|position| is_visible(*position))
            .min_by(|a, b| {
                let distance = |position: &usize| {
                    self.points[ring[*position]]
                        .distance_to(self.points[hole_point])
                        .value
                };
                distance(a).total_cmp(&distance(b))
            });
        let Some(ring_position) = nearest else {
            // only happens for holes that are not inside the outer boundary
            return ring;
        };

        let mut connected = ring[..=ring_position].to_vec();
        connected.extend(&hole[hole_position..]);
        connected.extend(&hole[..=hole_position]);
        connected.extend(&ring[ring_position..]);
        connected
    }

    /// Cut triangles off a counter-clockwise ring until nothing is left.
    fn clip_ears(&self, mut ring: Vec<usize>) -> Vec<[usize; 3]> {
        let mut triangles = vec![];
        let mut position = 0;
        while ring.len() >= 3 {
            let count = ring.len();
            let corner = |position: usize| {
                [
                    ring[(position + count - 1) % count],
                    ring[position % count],
                    ring[(position + 1) % count],
                ]
            };
            let ear = (position..position + count)
                .find(|candidate| self.is_ear(&ring, corner(*candidate)))
                // rings that are distorted by rounding are clipped at their sharpest corner
                .or_else(|| {
                    (0..count).max_by(|a, b| {
                        let [a1, a2, a3] = corner(*a);
                        let [b1, b2, b3] = corner(*b);
                        self.turn(a1, a2, a3)
                            .value
                            .total_cmp(&self.turn(b1, b2, b3).value)
                    })
                })
                .unwrap_or(0)
                % count;

            let [previous, current, next] = corner(ear);
            if self.turn(previous, current, next) > no_area() {
                triangles.push([previous, current, next]);
            }
            ring.remove(ear);
            position = ear.saturating_sub(1);
        }
        triangles
    }

    /// Return true if the triangle at a corner of a ring can be cut off without overlapping the
    /// rest of the ring.
    fn is_ear(&self, ring: &[usize], [previous, current, next]: [usize; 3]) -> bool {
        if self.turn(previous, current, next) <= no_area() {
            return false;
        }
        let corners = [previous, current, next].map(|corner| self.points[corner]);
        !ring.iter().any(|point| {
            !corners.contains(&self.points[*point])
                && self.turn(previous, current, *point) >= no_area()
                && self.turn(current, next, *point) >= no_area()
                && self.turn(next, previous, *point) >= no_area()
        })
    }
}

#[cfg(test)]
mod tests {
    use approx::assert_relative_eq;
    use uom::si::area::square_meter;

    use super::*;
    use crate::{IntoLength, point};

    fn p(x: f64, y: f64) -> Point<2> {
        point!(x.m(), y.m())
    }

    fn square(min: f64, max: f64) -> Vec<Point<2>> {
        vec![p(min, min), p(max, min), p(max, max), p(min, max)]
    }

    fn total_area(points: &[Point<2>], triangles: &[[usize; 3]]) -> f64 {
        triangles
            .iter()
            .map(|[a, b, c]| {
                let area = (points[*b] - points[*a]).cross(points[*c] - points[*a]) / 2.;
                // every triangle has to run counter-clockwise
                assert!(area.get::<square_meter>() > 0.);
                area.get::<square_meter>()
            })
            .sum()
    }

    /// Return how often every side of the triangles is used in each direction.
    fn open_sides(triangles: &[[usize; 3]]) -> usize {
        let sides: Vec<(usize, usize)> = triangles
            .iter()
            .flat_map(|[a, b, c]| [(*a, *b), (*b, *c), (*c, *a)])
            .collect();
        sides
            .iter()
            .filter(|(from, to)| !sides.contains(&(*to, *from)))
            .count()
    }

    #[test]
    fn triangle() {
        let points = [p(0., 0.), p(1., 0.), p(0., 1.)];
        let triangles = triangulate(&points, &[]);
        assert_eq!(triangles.len(), 1);
        assert_relative_eq!(total_area(&points, &triangles), 0.5);
    }

    #[test]
    fn convex_polygon() {
        let points = square(0., 2.);
        let triangles = triangulate(&points, &[]);
        assert_eq!(triangles.len(), 2);
        assert_relative_eq!(total_area(&points, &triangles), 4.);
    }

    #[test]
    fn clockwise_polygon_results_in_counter_clockwise_triangles() {
        let mut points = square(0., 2.);
        points.reverse();
        let triangles = triangulate(&points, &[]);
        assert_relative_eq!(total_area(&points, &triangles), 4.);
    }

    #[test]
    fn concave_polygon() {
        let points = [
            p(0., 0.),
            p(2., 0.),
            p(2., 2.),
            p(1., 2.),
            p(1., 1.),
            p(0., 1.),
        ];
        let triangles = triangulate(&points, &[]);
        assert_eq!(triangles.len(), 4);
        assert_relative_eq!(total_area(&points, &triangles), 3.);
    }

    #[test]
    fn polygon_with_hole() {
        let mut hole = square(1., 2.);
        hole.reverse();
        let points = [square(0., 3.), hole.clone()].concat();
        let triangles = triangulate(&points[..4], &[hole]);
        assert_eq!(triangles.len(), 8);
        assert_relative_eq!(total_area(&points, &triangles), 8.);
        // only the sides on the boundaries are not shared by two triangles
        assert_eq!(open_sides(&triangles), 8);
    }

    #[test]
    fn polygon_with_two_holes() {
        let hole = |x: f64| vec![p(x, 1.), p(x, 2.), p(x + 1., 2.), p(x + 1., 1.)];
        let outer = vec![p(0., 0.), p(5., 0.), p(5., 3.), p(0., 3.)];
        let points = [outer.clone(), hole(1.), hole(3.)].concat();
        let triangles = triangulate(&outer, &[hole(1.), hole(3.)]);
        assert_eq!(triangles.len(), 14);
        assert_relative_eq!(total_area(&points, &triangles), 13.);
        assert_eq!(open_sides(&triangles), 12);
    }

    #[test]
    fn hole_given_counter_clockwise() {
        let points = [square(0., 3.), square(1., 2.)].concat();
        let triangles = triangulate(&points[..4], &[square(1., 2.)]);
        assert_relative_eq!(total_area(&points, &triangles), 8.);
    }

    #[test]
    fn points_on_a_straight_side_are_kept() {
        let points = [p(0., 0.), p(1., 0.), p(2., 0.), p(2., 2.), p(0., 2.)];
        let triangles = triangulate(&points, &[]);
        assert_eq!(triangles.len(), 3);
        assert_relative_eq!(total_area(&points, &triangles), 4.);
    }

    #[test]
    fn too_few_points() {
        assert_eq!(
            triangulate(&[p(0., 0.), p(1., 0.)], &[]),
            Vec::<[usize; 3]>::new()
        );
    }
}
