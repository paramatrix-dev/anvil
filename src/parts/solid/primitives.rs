use uom::si::length::meter;

use crate::{Dir, Length, Point, dir, faces::Surface, point};

use super::{Curve, EdgeId, EdgeUse, Solid, SolidEdge, SolidFace, VertexId};

impl Solid {
    /// Construct an axis-aligned cuboid from its minimum corner and its positive dimensions.
    pub(crate) fn cuboid(corner: Point<3>, dx: Length, dy: Length, dz: Length) -> Option<Self> {
        let zero = Length::new::<meter>(0.);
        if dx <= zero || dy <= zero || dz <= zero {
            return None;
        }
        let vertices = [
            point!(zero, zero, zero),
            point!(dx, zero, zero),
            point!(dx, dy, zero),
            point!(zero, dy, zero),
            point!(zero, zero, dz),
            point!(dx, zero, dz),
            point!(dx, dy, dz),
            point!(zero, dy, dz),
        ]
        .map(|vertex| corner + vertex);
        let (vertices, edges, faces) = polyhedron_parts(
            &vertices,
            &[
                (dir!(0, 0, -1), &[0, 3, 2, 1]),
                (dir!(0, 0, 1), &[4, 5, 6, 7]),
                (dir!(0, -1, 0), &[0, 1, 5, 4]),
                (dir!(1, 0, 0), &[1, 2, 6, 5]),
                (dir!(0, 1, 0), &[2, 3, 7, 6]),
                (dir!(-1, 0, 0), &[3, 0, 4, 7]),
            ],
        );
        Self::new(vertices, edges, faces).ok()
    }
}

/// Return the vertices, edges and faces of a solid with flat faces and straight edges, where
/// every face is given by its normal and its corners counter-clockwise seen from outside.
pub(super) fn polyhedron_parts(
    vertices: &[Point<3>],
    faces: &[(Dir<3>, &[usize])],
) -> (Vec<Point<3>>, Vec<SolidEdge>, Vec<SolidFace>) {
    let mut edges: Vec<SolidEdge> = vec![];
    let mut solid_faces = vec![];
    for (normal, corners) in faces {
        let mut boundary = vec![];
        for position in 0..corners.len() {
            let start = VertexId(corners[position]);
            let end = VertexId(corners[(position + 1) % corners.len()]);
            let known = edges.iter().position(|e| e.start == end && e.end == start);
            let edge_use = match known {
                Some(index) => EdgeUse {
                    edge: EdgeId(index),
                    reversed: true,
                },
                None => {
                    edges.push(SolidEdge {
                        start,
                        end,
                        curve: Curve::Line,
                    });
                    EdgeUse {
                        edge: EdgeId(edges.len() - 1),
                        reversed: false,
                    }
                }
            };
            boundary.push(edge_use);
        }
        solid_faces.push(SolidFace {
            surface: Surface::Plane {
                origin: vertices[corners[0]],
                normal: *normal,
            },
            flipped: false,
            boundaries: vec![boundary],
        });
    }
    (vertices.to_vec(), edges, solid_faces)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::IntoLength;

    #[test]
    fn cuboid_has_six_outward_facing_planes() {
        let cuboid = Solid::cuboid(point!(1.m(), 2.m(), 3.m()), 1.m(), 2.m(), 3.m()).unwrap();
        assert_eq!(cuboid.vertices().len(), 8);
        assert_eq!(cuboid.edges().len(), 12);
        assert_eq!(cuboid.faces().len(), 6);
        let center = point!(1.5.m(), 3.m(), 4.5.m());
        for face in cuboid.faces() {
            assert!(matches!(face.surface, Surface::Plane { .. }));
            assert!(face.surface.distance_to(center) < 0.m());
        }
    }

    #[test]
    fn cuboid_spans_from_corner_along_dimensions() {
        let cuboid = Solid::cuboid(point!(1.m(), 2.m(), 3.m()), 1.m(), 2.m(), 3.m()).unwrap();
        assert!(cuboid.vertices().contains(&point!(1.m(), 2.m(), 3.m())));
        assert!(cuboid.vertices().contains(&point!(2.m(), 4.m(), 6.m())));
    }

    #[test]
    fn cuboid_without_volume() {
        let corner = point!(0, 0, 0);
        assert_eq!(Solid::cuboid(corner, 0.m(), 1.m(), 1.m()), None);
        assert_eq!(Solid::cuboid(corner, 1.m(), -1.m(), 1.m()), None);
        assert_eq!(Solid::cuboid(corner, 1.m(), 1.m(), 0.m()), None);
    }
}
