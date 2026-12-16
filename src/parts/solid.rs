//! The boundary representation of a `Part`.

use uom::si::f64::Area;

use crate::{
    Angle, Axis, Dir, Point,
    core::tolerance::{COINCIDENCE, NEGLIGIBLE_AREA},
    faces::Surface,
};

/// The position of a vertex in the list of vertices of a `Solid`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) struct VertexId(pub(crate) usize);

/// The position of an edge in the list of edges of a `Solid`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) struct EdgeId(pub(crate) usize);

/// The position of a face in the list of faces of a `Solid`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) struct FaceId(pub(crate) usize);

/// The shape of an edge between its two vertices.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Curve {
    /// A straight line.
    Line,
    /// A section of a circle that runs counter-clockwise around the normal.
    ///
    /// The radius is the distance of the vertices to the center. If the edge starts and ends at
    /// the same vertex, it is a full circle.
    Circle { center: Point<3>, normal: Dir<3> },
}

/// A curve between two vertices where exactly two faces of a `Solid` meet.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct SolidEdge {
    pub(crate) start: VertexId,
    pub(crate) end: VertexId,
    pub(crate) curve: Curve,
}

/// An edge as part of the boundary of a face, which may run against the direction of the edge.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct EdgeUse {
    pub(crate) edge: EdgeId,
    pub(crate) reversed: bool,
}

/// A piece of a surface that is part of the boundary of a `Solid`.
///
/// Seen from outside the solid, the boundaries run counter-clockwise around the piece and
/// clockwise around the holes in it. Closed surfaces like a sphere need no boundary.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct SolidFace {
    pub(crate) surface: Surface,
    /// True if the normals of the surface point into the solid, like for a drilled hole.
    pub(crate) flipped: bool,
    pub(crate) boundaries: Vec<Vec<EdgeUse>>,
}

/// The reason why vertices, edges and faces do not enclose a volume.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Defect {
    /// There is no face at all.
    NoFaces,
    /// An edge refers to a vertex that does not exist.
    UnknownVertex(EdgeId),
    /// A face refers to an edge that does not exist.
    UnknownEdge(FaceId),
    /// An edge has no length or its vertices do not fit its curve.
    DegenerateEdge(EdgeId),
    /// A boundary of a face is empty or does not end where it starts.
    OpenBoundary(FaceId),
    /// An edge of a face does not lie on its surface.
    EdgeOffSurface(FaceId, EdgeId),
    /// An edge is not used by exactly two faces in opposite directions, so the faces leave a gap
    /// or do not agree on which side is outside.
    EdgeNotShared(EdgeId),
}

/// One or more bodies in 3D space that enclose a volume.
///
/// Vertices, edges and faces refer to each other by their position in the lists, which keeps
/// the structure free of pointers and cheap to copy.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Solid {
    vertices: Vec<Point<3>>,
    edges: Vec<SolidEdge>,
    faces: Vec<SolidFace>,
}
impl Solid {
    /// Construct a `Solid` or return the first `Defect` that prevents the faces from enclosing a
    /// volume.
    pub(crate) fn new(
        vertices: Vec<Point<3>>,
        edges: Vec<SolidEdge>,
        faces: Vec<SolidFace>,
    ) -> Result<Self, Defect> {
        let solid = Self {
            vertices,
            edges,
            faces,
        };
        solid.validate()?;
        Ok(solid)
    }

    pub(crate) fn vertices(&self) -> &[Point<3>] {
        &self.vertices
    }

    pub(crate) fn edges(&self) -> &[SolidEdge] {
        &self.edges
    }

    pub(crate) fn faces(&self) -> &[SolidFace] {
        &self.faces
    }

    /// Return the vertices an edge starts and ends at when followed in the direction of its use.
    fn ends(&self, edge_use: EdgeUse) -> (VertexId, VertexId) {
        let edge = self.edges[edge_use.edge.0];
        if edge_use.reversed {
            (edge.end, edge.start)
        } else {
            (edge.start, edge.end)
        }
    }

    /// Return the point at a relative position along an edge, where 0 is the start and 1 the end.
    pub(crate) fn point_on_edge(&self, id: EdgeId, t: f64) -> Point<3> {
        let edge = self.edges[id.0];
        let (start, end) = (self.vertices[edge.start.0], self.vertices[edge.end.0]);
        match edge.curve {
            Curve::Line => start + (end - start) * t,
            Curve::Circle { center, normal } => {
                let sweep = if edge.start == edge.end {
                    Angle::FULL_TURN
                } else {
                    let (from, to) = (start - center, end - center);
                    let angle = triple_product(from, to, normal).atan2(from.dot(to));
                    if angle.is_sign_negative() {
                        angle + Angle::FULL_TURN
                    } else {
                        angle
                    }
                };
                start.rotated_around(Axis::<3>::new(center, normal), sweep * t)
            }
        }
    }

    fn validate(&self) -> Result<(), Defect> {
        if self.faces.is_empty() {
            return Err(Defect::NoFaces);
        }
        for index in 0..self.edges.len() {
            self.validate_edge(EdgeId(index))?;
        }

        let mut forward_uses = vec![0; self.edges.len()];
        let mut reversed_uses = vec![0; self.edges.len()];
        for (index, face) in self.faces.iter().enumerate() {
            let id = FaceId(index);
            for boundary in &face.boundaries {
                if boundary.iter().any(|u| u.edge.0 >= self.edges.len()) {
                    return Err(Defect::UnknownEdge(id));
                }
                let is_closed = !boundary.is_empty()
                    && (0..boundary.len()).all(|position| {
                        let next = boundary[(position + 1) % boundary.len()];
                        self.ends(boundary[position]).1 == self.ends(next).0
                    });
                if !is_closed {
                    return Err(Defect::OpenBoundary(id));
                }
                for edge_use in boundary {
                    let lies_on_surface = [0., 0.5, 1.]
                        .iter()
                        .all(|t| face.surface.contains(self.point_on_edge(edge_use.edge, *t)));
                    if !lies_on_surface {
                        return Err(Defect::EdgeOffSurface(id, edge_use.edge));
                    }
                    if edge_use.reversed {
                        reversed_uses[edge_use.edge.0] += 1;
                    } else {
                        forward_uses[edge_use.edge.0] += 1;
                    }
                }
            }
        }

        match (0..self.edges.len()).find(|i| forward_uses[*i] != 1 || reversed_uses[*i] != 1) {
            Some(index) => Err(Defect::EdgeNotShared(EdgeId(index))),
            None => Ok(()),
        }
    }

    fn validate_edge(&self, id: EdgeId) -> Result<(), Defect> {
        let edge = self.edges[id.0];
        let (Some(start), Some(end)) = (
            self.vertices.get(edge.start.0),
            self.vertices.get(edge.end.0),
        ) else {
            return Err(Defect::UnknownVertex(id));
        };
        let is_valid = match edge.curve {
            Curve::Line => !start.is_close_to(*end),
            Curve::Circle { center, normal } => {
                let (from, to) = (*start - center, *end - center);
                from.norm() > COINCIDENCE
                    && (from.norm() - to.norm()).abs() < COINCIDENCE
                    && from.along(normal).abs() < COINCIDENCE
                    && to.along(normal).abs() < COINCIDENCE
                    && (edge.start == edge.end || !start.is_close_to(*end))
            }
        };
        if is_valid {
            Ok(())
        } else {
            Err(Defect::DegenerateEdge(id))
        }
    }
}

/// Return the part of the cross product of two displacements that points in a direction.
fn triple_product(a: Point<3>, b: Point<3>, direction: Dir<3>) -> Area {
    let [x, y, z] = direction.components();
    let product = (a.y() * b.z() - a.z() * b.y()) * x
        + (a.z() * b.x() - a.x() * b.z()) * y
        + (a.x() * b.y() - a.y() * b.x()) * z;
    if product.abs() < NEGLIGIBLE_AREA * f64::EPSILON {
        // keep the sign of half turns stable
        product.abs()
    } else {
        product
    }
}

#[cfg(test)]
mod tests {
    use approx::assert_abs_diff_eq;

    use super::*;
    use crate::{IntoLength, dir, point};

    /// The vertices, edges and faces of a solid with flat faces and straight edges, where every
    /// face is given by its normal and its corners counter-clockwise seen from outside.
    fn polyhedron(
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

    fn cube_parts() -> (Vec<Point<3>>, Vec<SolidEdge>, Vec<SolidFace>) {
        let vertices = [
            point!(0, 0, 0),
            point!(1.m(), 0.m(), 0.m()),
            point!(1.m(), 1.m(), 0.m()),
            point!(0.m(), 1.m(), 0.m()),
            point!(0.m(), 0.m(), 1.m()),
            point!(1.m(), 0.m(), 1.m()),
            point!(1.m(), 1.m(), 1.m()),
            point!(0.m(), 1.m(), 1.m()),
        ];
        polyhedron(
            &vertices,
            &[
                (dir!(0, 0, -1), &[0, 3, 2, 1]),
                (dir!(0, 0, 1), &[4, 5, 6, 7]),
                (dir!(0, -1, 0), &[0, 1, 5, 4]),
                (dir!(1, 0, 0), &[1, 2, 6, 5]),
                (dir!(0, 1, 0), &[2, 3, 7, 6]),
                (dir!(-1, 0, 0), &[3, 0, 4, 7]),
            ],
        )
    }

    fn cylinder() -> Result<Solid, Defect> {
        let axis = Axis::<3>::new(point!(0, 0, 0), dir!(0, 0, 1));
        let bottom = point!(0.m(), 0.m(), -1.m());
        let top = point!(0.m(), 0.m(), 1.m());
        let circle = |center, vertex| SolidEdge {
            start: VertexId(vertex),
            end: VertexId(vertex),
            curve: Curve::Circle {
                center,
                normal: dir!(0, 0, 1),
            },
        };
        let boundary = |edge, reversed| {
            vec![EdgeUse {
                edge: EdgeId(edge),
                reversed,
            }]
        };
        Solid::new(
            vec![point!(1.m(), 0.m(), -1.m()), point!(1.m(), 0.m(), 1.m())],
            vec![circle(bottom, 0), circle(top, 1)],
            vec![
                SolidFace {
                    surface: Surface::Plane {
                        origin: bottom,
                        normal: dir!(0, 0, -1),
                    },
                    flipped: false,
                    boundaries: vec![boundary(0, true)],
                },
                SolidFace {
                    surface: Surface::Plane {
                        origin: top,
                        normal: dir!(0, 0, 1),
                    },
                    flipped: false,
                    boundaries: vec![boundary(1, false)],
                },
                SolidFace {
                    surface: Surface::Cylinder {
                        axis,
                        radius: 1.m(),
                    },
                    flipped: false,
                    boundaries: vec![boundary(0, false), boundary(1, true)],
                },
            ],
        )
    }

    #[test]
    fn cube_is_valid() {
        let (vertices, edges, faces) = cube_parts();
        let cube = Solid::new(vertices, edges, faces).unwrap();
        assert_eq!(cube.vertices().len(), 8);
        assert_eq!(cube.edges().len(), 12);
        assert_eq!(cube.faces().len(), 6);
    }

    #[test]
    fn cylinder_is_valid_with_three_faces() {
        assert_eq!(cylinder().unwrap().faces().len(), 3);
    }

    #[test]
    fn sphere_is_valid_without_edges() {
        let sphere = Solid::new(
            vec![],
            vec![],
            vec![SolidFace {
                surface: Surface::Sphere {
                    center: point!(0, 0, 0),
                    radius: 1.m(),
                },
                flipped: false,
                boundaries: vec![],
            }],
        );
        assert!(sphere.is_ok());
    }

    #[test]
    fn no_faces() {
        assert_eq!(Solid::new(vec![], vec![], vec![]), Err(Defect::NoFaces));
    }

    #[test]
    fn missing_face_leaves_edges_unshared() {
        let (vertices, edges, mut faces) = cube_parts();
        faces.pop();
        assert!(matches!(
            Solid::new(vertices, edges, faces),
            Err(Defect::EdgeNotShared(_))
        ));
    }

    #[test]
    fn face_with_inverted_boundary_is_not_consistently_oriented() {
        let (vertices, edges, mut faces) = cube_parts();
        faces[1].boundaries[0].reverse();
        for edge_use in &mut faces[1].boundaries[0] {
            edge_use.reversed = !edge_use.reversed;
        }
        assert!(matches!(
            Solid::new(vertices, edges, faces),
            Err(Defect::EdgeNotShared(_))
        ));
    }

    #[test]
    fn boundary_with_missing_edge_is_open() {
        let (vertices, edges, mut faces) = cube_parts();
        faces[0].boundaries[0].pop();
        assert_eq!(
            Solid::new(vertices, edges, faces),
            Err(Defect::OpenBoundary(FaceId(0)))
        );
    }

    #[test]
    fn empty_boundary_is_open() {
        let (vertices, edges, mut faces) = cube_parts();
        faces[2].boundaries.push(vec![]);
        assert_eq!(
            Solid::new(vertices, edges, faces),
            Err(Defect::OpenBoundary(FaceId(2)))
        );
    }

    #[test]
    fn vertex_off_the_surface() {
        let (mut vertices, edges, faces) = cube_parts();
        vertices[6] = point!(1.m(), 1.m(), 1.5.m());
        assert!(matches!(
            Solid::new(vertices, edges, faces),
            Err(Defect::EdgeOffSurface(_, _))
        ));
    }

    #[test]
    fn edge_without_length() {
        let (mut vertices, edges, faces) = cube_parts();
        vertices[1] = vertices[0];
        assert!(matches!(
            Solid::new(vertices, edges, faces),
            Err(Defect::DegenerateEdge(_))
        ));
    }

    #[test]
    fn unknown_vertex() {
        let (mut vertices, edges, faces) = cube_parts();
        vertices.pop();
        assert!(matches!(
            Solid::new(vertices, edges, faces),
            Err(Defect::UnknownVertex(_))
        ));
    }

    #[test]
    fn unknown_edge() {
        let (vertices, mut edges, faces) = cube_parts();
        edges.pop();
        assert!(matches!(
            Solid::new(vertices, edges, faces),
            Err(Defect::UnknownEdge(_))
        ));
    }

    #[test]
    fn circle_with_vertex_outside_its_plane() {
        let mut solid = cylinder().unwrap();
        solid.vertices[0] = point!(1.m(), 0.m(), -1.1.m());
        assert_eq!(solid.validate(), Err(Defect::DegenerateEdge(EdgeId(0))));
    }

    #[test]
    fn point_on_line_edge() {
        let (vertices, edges, faces) = cube_parts();
        let cube = Solid::new(vertices, edges, faces).unwrap();
        let start = cube.vertices()[cube.edges()[0].start.0];
        let end = cube.vertices()[cube.edges()[0].end.0];
        assert_abs_diff_eq!(cube.point_on_edge(EdgeId(0), 0.5), (start + end) / 2.);
    }

    #[test]
    fn point_on_full_circle_edge() {
        let cylinder = cylinder().unwrap();
        assert_abs_diff_eq!(
            cylinder.point_on_edge(EdgeId(0), 0.25),
            point!(0.m(), 1.m(), -1.m())
        );
        assert_abs_diff_eq!(
            cylinder.point_on_edge(EdgeId(0), 0.5),
            point!(-1.m(), 0.m(), -1.m())
        );
    }

    #[test]
    fn point_on_arc_edge_runs_counter_clockwise_around_the_normal() {
        let mut cylinder = cylinder().unwrap();
        cylinder.vertices.push(point!(0.m(), -1.m(), -1.m()));
        cylinder.edges[0].end = VertexId(2);
        // three quarters of a turn from +x to -y
        assert_abs_diff_eq!(
            cylinder.point_on_edge(EdgeId(0), 1. / 3.),
            point!(0.m(), 1.m(), -1.m())
        );
    }
}
