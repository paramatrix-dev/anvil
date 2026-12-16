use crate::{
    Dir, Plane, Point,
    faces::Surface,
    sketches::{Region, Segment, Side, Track},
};

use super::{Solid, SolidFace, measure::perpendicular_directions};

impl Solid {
    /// Return the area of a flat face in the coordinates of a plane whose normal points out of
    /// this `Solid`, or `None` if the face is not flat.
    pub(crate) fn flat_region(&self, face: &SolidFace) -> Option<(Plane, Region)> {
        let Surface::Plane { origin, normal } = face.surface else {
            return None;
        };
        let outward = if face.flipped {
            normal.reversed()
        } else {
            normal
        };
        let (x, y) = perpendicular_directions(outward)?;
        let plane = Plane::new(origin, x, y).ok()?;

        let boundaries = face
            .boundaries
            .iter()
            .map(|boundary| {
                boundary
                    .iter()
                    .flat_map(|edge_use| {
                        self.flat_segments(*edge_use, outward, |point| point.to_2d(plane))
                    })
                    .collect()
            })
            .collect();
        Some((plane, Region::from_boundaries(boundaries)?))
    }

    /// Return the area where a plane is inside this `Solid`, in the coordinates of the plane.
    ///
    /// The plane is treated as if it was moved by a negligible distance to the given side, so
    /// faces that lie on the plane only count if the solid continues on that side. Faces that
    /// are not flat are ignored.
    pub(crate) fn section(&self, plane: Plane, beside: Beside) -> Option<Region> {
        // seen along the line where a face meets the plane, the normal of the plane points left
        let side = match beside {
            Beside::Above => Side::Left,
            Beside::Below => Side::Right,
        };
        let pieces = self
            .faces
            .iter()
            .filter_map(|face| self.flat_region(face))
            .flat_map(|(face_plane, region)| {
                let Some((through, direction)) = meeting_line(face_plane, plane) else {
                    return vec![];
                };
                region
                    .clip(Track::Line { through, direction }, side)
                    .into_iter()
                    .map(|piece| Segment::Line {
                        start: piece.start().to_3d(face_plane).to_2d(plane),
                        end: piece.end().to_3d(face_plane).to_2d(plane),
                    })
                    .collect()
            })
            .collect();
        Region::from_pieces(pieces)
    }
}

/// Return the line where a plane meets another in the coordinates of the first, as a point on the
/// line and its direction, or `None` if the planes are parallel.
///
/// The direction is chosen so that the second plane has the outside of the first on its right.
fn meeting_line(plane: Plane, other: Plane) -> Option<(Point<2>, Dir<2>)> {
    let direction = other.normal().perpendicular_to(plane.normal())?;
    let direction =
        Dir::<2>::try_from([direction.dot(plane.x()), direction.dot(plane.y())]).ok()?;

    // the other plane as a line: all points whose offset along `towards` equals `distance`
    let towards = [other.normal().dot(plane.x()), other.normal().dot(plane.y())];
    let distance = (other.origin() - plane.origin()).along(other.normal());
    let scale = towards[0] * towards[0] + towards[1] * towards[1];
    let through = Point::<2>::new([
        distance * (towards[0] / scale),
        distance * (towards[1] / scale),
    ]);
    Some((through, direction))
}

/// The side of a plane its normal points to or the opposite one.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Beside {
    Above,
    Below,
}

#[cfg(test)]
mod tests {
    use approx::assert_relative_eq;
    use uom::si::area::square_meter;

    use super::*;
    use crate::{Edge, IntoLength, Point, backend::Area, dir, point};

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

    fn area(solid: &Solid, plane: Plane, beside: Beside) -> f64 {
        match solid.section(plane, beside) {
            Some(region) => region.area().get::<square_meter>(),
            None => 0.,
        }
    }

    #[test]
    fn through_the_middle() {
        assert_relative_eq!(area(&cube(), horizontal(1.), Beside::Above), 4.);
        assert_relative_eq!(area(&cube(), horizontal(1.), Beside::Below), 4.);
    }

    #[test]
    fn is_in_the_coordinates_of_the_plane() {
        let plane = Plane::new(point!(5.m(), 5.m(), 1.m()), dir!(0, 1, 0), dir!(-1, 0, 0)).unwrap();
        let center = cube().section(plane, Beside::Above).unwrap().center();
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
        let section = solid.section(horizontal(0.5), Beside::Above).unwrap();
        assert_relative_eq!(section.area().get::<square_meter>(), 8.);
        assert_eq!(section.areas()[0].1.len(), 1);
        // a vertical cut through the hole results in two separate areas
        let plane =
            Plane::new(point!(0.m(), 1.5.m(), 0.m()), dir!(1, 0, 0), dir!(0, 0, 1)).unwrap();
        let section = solid.section(plane, Beside::Above).unwrap();
        assert_relative_eq!(section.area().get::<square_meter>(), 2.);
        assert_eq!(section.areas().len(), 2);
    }
}
