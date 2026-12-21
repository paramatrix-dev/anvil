//! The boundary representation of a `Part`.

mod assemble;
mod boolean;
mod bow;
mod chart;
mod crossing;
mod extrude;
mod group;
mod measure;
mod meet;
mod primitives;
mod section;
mod step;
mod stl;
mod tessellate;
mod transform;

pub(crate) use boolean::Failure;
pub(crate) use chart::Chart;

use core::f64::consts::TAU;

use uom::si::{angle::radian, f64::Area};

use crate::{
    Angle, Axis, Dir, Point,
    core::tolerance::{COINCIDENCE, NEGLIGIBLE_AREA},
    faces::Surface,
};

use crossing::Crossing;

/// An area on the map of a surface.
pub(crate) type Region = crate::sketches::Region<bow::Bow>;

/// A piece of the boundary of an area on the map of a surface.
pub(crate) type Segment = crate::sketches::Segment<bow::Bow>;

/// A line, circle or ellipse on the map of a surface.
pub(crate) type Track = crate::sketches::Track<bow::Bow>;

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
    /// A section of an ellipse, which is the curve in which a tilted plane cuts a cylinder.
    ///
    /// `major` and `minor` lead from the center to where the ellipse is furthest away from it
    /// and closest to it. The edge runs in the direction from `major` to `minor`. If it starts
    /// and ends at the same vertex, it is a full ellipse.
    Ellipse {
        center: Point<3>,
        major: Point<3>,
        minor: Point<3>,
    },
    /// A section of the curve in which a cylinder passes through another cylinder or a sphere,
    /// in the direction of the crossing. If the edge starts and ends at the same vertex, it is
    /// the whole curve.
    Crossing(Crossing),
}
impl Curve {
    /// Return the ellipse around a center that passes through the ends of two displacements
    /// from it, where it runs parallel to the other displacement.
    ///
    /// The ellipse runs in the direction from the first to the second displacement.
    pub(crate) fn ellipse(center: Point<3>, first: Point<3>, second: Point<3>) -> Self {
        // the angle from the first displacement at which the ellipse is furthest from its center
        let furthest = (first.dot(second) * 2.).atan2(first.dot(first) - second.dot(second)) / 2.;
        let (sine, cosine) = (furthest.sin().value, furthest.cos().value);
        Self::Ellipse {
            center,
            major: first * cosine + second * sine,
            minor: second * cosine - first * sine,
        }
    }

    /// Return the direction around which an ellipse runs counter-clockwise.
    pub(crate) fn ellipse_normal(major: Point<3>, minor: Point<3>) -> Option<Dir<3>> {
        Dir::<3>::try_from(cross(major, minor).map(|component| component.value)).ok()
    }
}

/// Return the angle from the major axis of an ellipse at which a point lies, as it appears when
/// the ellipse is stretched into a circle.
fn angle_on_ellipse(center: Point<3>, major: Point<3>, minor: Point<3>, point: Point<3>) -> Angle {
    let offset = point - center;
    let along_major: f64 = (offset.dot(major) / major.dot(major)).into();
    let along_minor: f64 = (offset.dot(minor) / minor.dot(minor)).into();
    Angle::new::<radian>(along_minor.atan2(along_major))
}

fn point_on_ellipse(center: Point<3>, major: Point<3>, minor: Point<3>, angle: Angle) -> Point<3> {
    center + major * angle.cos().value + minor * angle.sin().value
}

/// Return an angle as a turn in the positive direction of more than nothing and at most a full
/// turn.
fn as_positive_turn(angle: Angle) -> Angle {
    let turn = angle % Angle::FULL_TURN;
    if turn.value <= 0. {
        turn + Angle::FULL_TURN
    } else {
        turn
    }
}

/// Return an angle in radians as a turn in the positive direction of more than nothing and at
/// most a full turn.
fn positive_turn(angle: f64) -> f64 {
    let turn = angle.rem_euclid(TAU);
    if turn <= 0. { TAU } else { turn }
}

/// A directed piece of a line, circle, ellipse or crossing between two different points.
///
/// Pieces of circles run counter-clockwise around the normal of the circle and span less than a
/// full turn, like pieces of ellipses.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Span {
    pub(crate) start: Point<3>,
    pub(crate) end: Point<3>,
    pub(crate) curve: Curve,
}
impl Span {
    /// Return the position along a crossing at which this piece starts and by how much the
    /// position changes up to its end.
    fn crossing_range(&self, crossing: &Crossing) -> (f64, f64) {
        let from = crossing.position_of(self.start).unwrap_or(0.);
        let to = crossing.position_of(self.end).unwrap_or(0.);
        let direction = if crossing.forward { 1. } else { -1. };
        (from, positive_turn((to - from) * direction) * direction)
    }

    /// Return the angle this piece turns by, which is zero for lines. For crossings, it is the
    /// change of the position along them.
    pub(crate) fn sweep(&self) -> Angle {
        match self.curve {
            Curve::Line => Angle::new::<radian>(0.),
            Curve::Circle { center, normal } => {
                let (from, to) = (self.start - center, self.end - center);
                let angle = triple_product(from, to, normal).atan2(from.dot(to));
                if angle.is_sign_negative() {
                    angle + Angle::FULL_TURN
                } else {
                    angle
                }
            }
            Curve::Ellipse {
                center,
                major,
                minor,
            } => as_positive_turn(
                angle_on_ellipse(center, major, minor, self.end)
                    - angle_on_ellipse(center, major, minor, self.start),
            ),
            Curve::Crossing(crossing) => {
                Angle::new::<radian>(self.crossing_range(&crossing).1.abs())
            }
        }
    }

    /// Return how far a point moves along this piece per change of its relative position.
    pub(crate) fn travel_at(&self, t: f64) -> Point<3> {
        let sweep = self.sweep().get::<radian>();
        match self.curve {
            Curve::Line => self.end - self.start,
            Curve::Circle { center, normal } => turned(normal, self.point_at(t) - center) * sweep,
            Curve::Ellipse {
                center,
                major,
                minor,
            } => {
                let angle =
                    angle_on_ellipse(center, major, minor, self.start).get::<radian>() + sweep * t;
                (minor * angle.cos() - major * angle.sin()) * sweep
            }
            Curve::Crossing(crossing) => {
                let (from, change) = self.crossing_range(&crossing);
                crossing
                    .velocity_at(from + change * t)
                    .map_or(self.end - self.start, |velocity| velocity * sweep)
            }
        }
    }

    /// Return the point at a relative position, where 0 is the start and 1 the end.
    pub(crate) fn point_at(&self, t: f64) -> Point<3> {
        match self.curve {
            Curve::Line => self.start + (self.end - self.start) * t,
            Curve::Circle { center, normal } => self
                .start
                .rotated_around(Axis::<3>::new(center, normal), self.sweep() * t),
            Curve::Ellipse {
                center,
                major,
                minor,
            } => {
                let start = angle_on_ellipse(center, major, minor, self.start);
                point_on_ellipse(center, major, minor, start + self.sweep() * t)
            }
            Curve::Crossing(crossing) => {
                let (from, change) = self.crossing_range(&crossing);
                crossing.point_at(from + change * t).unwrap_or(self.start)
            }
        }
    }

    /// Return the relative position of a point on this piece, where 0 is the start and 1 the
    /// end, or `None` if the point is not between the ends of the piece.
    pub(crate) fn position_of(&self, point: Point<3>) -> Option<f64> {
        if point.is_close_to(self.start) || point.is_close_to(self.end) {
            return None;
        }
        match self.curve {
            Curve::Line => {
                let direction = self.end.direction_from(self.start).ok()?;
                let length = self.start.distance_to(self.end);
                let along = (point - self.start).along(direction);
                let beside = (point - self.start - direction * along).norm();
                let position: f64 = (along / length).into();
                (beside < COINCIDENCE && position > 0. && position < 1.).then_some(position)
            }
            Curve::Circle { center, normal } => {
                let (from, to) = (self.start - center, point - center);
                let is_on_circle = (from.norm() - to.norm()).abs() < COINCIDENCE
                    && to.along(normal).abs() < COINCIDENCE;
                let angle = triple_product(from, to, normal).atan2(from.dot(to));
                let angle = if angle.is_sign_negative() {
                    angle + Angle::FULL_TURN
                } else {
                    angle
                };
                let position: f64 = (angle / self.sweep()).into();
                (is_on_circle && position < 1.).then_some(position)
            }
            Curve::Ellipse {
                center,
                major,
                minor,
            } => {
                let angle = angle_on_ellipse(center, major, minor, point);
                let is_on_ellipse =
                    point_on_ellipse(center, major, minor, angle).distance_to(point) < COINCIDENCE;
                let start = angle_on_ellipse(center, major, minor, self.start);
                let position: f64 = (as_positive_turn(angle - start) / self.sweep()).into();
                (is_on_ellipse && position < 1.).then_some(position)
            }
            Curve::Crossing(crossing) => {
                let (from, change) = self.crossing_range(&crossing);
                let position =
                    positive_turn((crossing.position_of(point)? - from) * change.signum())
                        / change.abs();
                (position < 1.).then_some(position)
            }
        }
    }

    /// Return the same piece in the opposite direction.
    pub(crate) fn reversed(&self) -> Self {
        Self {
            start: self.end,
            end: self.start,
            curve: match self.curve {
                Curve::Line => Curve::Line,
                Curve::Circle { center, normal } => Curve::Circle {
                    center,
                    normal: normal.reversed(),
                },
                Curve::Ellipse {
                    center,
                    major,
                    minor,
                } => Curve::Ellipse {
                    center,
                    major,
                    minor: minor * -1.,
                },
                Curve::Crossing(crossing) => Curve::Crossing(crossing.reversed()),
            },
        }
    }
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
/// clockwise around the holes in it. A piece of a cylinder or sphere reaches at most a quarter
/// turn from its middle in every direction, so a whole sphere consists of two faces.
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
    /// A face has no boundary or one that is empty or does not end where it starts.
    OpenBoundary(FaceId),
    /// An edge of a face does not lie on its surface.
    EdgeOffSurface(FaceId, EdgeId),
    /// An edge is not used by exactly two faces in opposite directions, so the faces leave a gap
    /// or do not agree on which side is outside.
    EdgeNotShared(EdgeId),
}

/// The error for solids whose surfaces meet in a way that can not be followed, like round
/// surfaces that touch in a single point.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Unsupported;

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

    #[cfg(test)]
    pub(crate) fn vertices(&self) -> &[Point<3>] {
        &self.vertices
    }

    #[cfg(test)]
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

    /// Return an edge as pieces in the direction of its use, which are two for a full circle or
    /// ellipse.
    pub(crate) fn spans(&self, edge_use: EdgeUse) -> Vec<Span> {
        let edge = self.edges[edge_use.edge.0];
        let span = |start, end| Span {
            start,
            end,
            curve: edge.curve,
        };
        let (start, end) = (self.vertices[edge.start.0], self.vertices[edge.end.0]);
        let forward = if edge.start == edge.end && edge.curve != Curve::Line {
            let halfway = self.point_on_edge(edge_use.edge, 0.5);
            vec![span(start, halfway), span(halfway, end)]
        } else {
            vec![span(start, end)]
        };
        if edge_use.reversed {
            forward.iter().rev().map(Span::reversed).collect()
        } else {
            forward
        }
    }

    /// Return the angle an edge turns by, which is zero for lines.
    pub(crate) fn edge_sweep(&self, id: EdgeId) -> Angle {
        let edge = self.edges[id.0];
        match edge.curve {
            Curve::Line => Angle::new::<radian>(0.),
            Curve::Circle { .. } | Curve::Ellipse { .. } | Curve::Crossing(_)
                if edge.start == edge.end =>
            {
                Angle::FULL_TURN
            }
            Curve::Ellipse { .. } | Curve::Crossing(_) => Span {
                start: self.vertices[edge.start.0],
                end: self.vertices[edge.end.0],
                curve: edge.curve,
            }
            .sweep(),
            Curve::Circle { center, normal } => {
                let from = self.vertices[edge.start.0] - center;
                let to = self.vertices[edge.end.0] - center;
                let angle = triple_product(from, to, normal).atan2(from.dot(to));
                if angle.is_sign_negative() {
                    angle + Angle::FULL_TURN
                } else {
                    angle
                }
            }
        }
    }

    /// Return the point at a relative position along an edge, where 0 is the start and 1 the end.
    pub(crate) fn point_on_edge(&self, id: EdgeId, t: f64) -> Point<3> {
        let edge = self.edges[id.0];
        let (start, end) = (self.vertices[edge.start.0], self.vertices[edge.end.0]);
        match edge.curve {
            Curve::Line => start + (end - start) * t,
            Curve::Circle { center, normal } => {
                start.rotated_around(Axis::<3>::new(center, normal), self.edge_sweep(id) * t)
            }
            Curve::Ellipse {
                center,
                major,
                minor,
            } => {
                let from = angle_on_ellipse(center, major, minor, start);
                point_on_ellipse(center, major, minor, from + self.edge_sweep(id) * t)
            }
            Curve::Crossing(_) => Span {
                start,
                end,
                curve: edge.curve,
            }
            .point_at(t),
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
            if face.boundaries.is_empty() {
                return Err(Defect::OpenBoundary(id));
            }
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
            Curve::Ellipse {
                center,
                major,
                minor,
            } => {
                let is_on_ellipse = |point: Point<3>| {
                    let angle = angle_on_ellipse(center, major, minor, point);
                    point_on_ellipse(center, major, minor, angle).distance_to(point) < COINCIDENCE
                };
                minor.norm() > COINCIDENCE
                    && major.norm() >= minor.norm()
                    && major.dot(minor).abs() < major.norm() * COINCIDENCE
                    && is_on_ellipse(*start)
                    && is_on_ellipse(*end)
                    && (edge.start == edge.end || !start.is_close_to(*end))
            }
            Curve::Crossing(crossing) => {
                crossing.position_of(*start).is_some()
                    && crossing.position_of(*end).is_some()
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

/// Return the cross product of two displacements.
fn cross(a: Point<3>, b: Point<3>) -> [Area; 3] {
    [
        a.y() * b.z() - a.z() * b.y(),
        a.z() * b.x() - a.x() * b.z(),
        a.x() * b.y() - a.y() * b.x(),
    ]
}

/// Return the cross product of a direction and a displacement.
fn turned(direction: Dir<3>, displacement: Point<3>) -> Point<3> {
    let [x, y, z] = direction.components();
    Point::<3>::new([
        displacement.z() * y - displacement.y() * z,
        displacement.x() * z - displacement.z() * x,
        displacement.y() * x - displacement.x() * y,
    ])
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
    use approx::{assert_abs_diff_eq, assert_relative_eq};

    use super::primitives::polyhedron_parts;
    use super::*;
    use crate::{IntoLength, dir, point};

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
        polyhedron_parts(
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

    fn cylinder() -> Option<Solid> {
        Solid::cylinder(1.m(), 2.m())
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
    fn face_without_boundary_is_open() {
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
        assert_eq!(sphere, Err(Defect::OpenBoundary(FaceId(0))));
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
        let mut cylinder = cylinder().unwrap();
        cylinder.edges[0].end = cylinder.edges[0].start;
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
        cylinder.edges[0].end = VertexId(cylinder.vertices.len() - 1);
        // three quarters of a turn from +x to -y
        assert_abs_diff_eq!(
            cylinder.point_on_edge(EdgeId(0), 1. / 3.),
            point!(0.m(), 1.m(), -1.m())
        );
    }

    fn quarter_of_an_ellipse() -> Span {
        Span {
            start: point!(3.m(), 0.m(), 1.m()),
            end: point!(1.m(), 0.m(), 2.m()),
            curve: Curve::ellipse(
                point!(1.m(), 0.m(), 1.m()),
                point!(2.m(), 0.m(), 0.m()),
                point!(0.m(), 0.m(), 1.m()),
            ),
        }
    }

    #[test]
    fn ellipse_is_described_by_its_longest_and_shortest_half_diameters() {
        // the displacements lead to opposite ends of a circle with a radius of 2 that is
        // stretched by a factor of 2 along the diagonal
        let curve = Curve::ellipse(
            point!(0, 0, 0),
            point!(3.m(), 1.m(), 0.m()),
            point!(-1.m(), -3.m(), 0.m()),
        );
        let Curve::Ellipse { major, minor, .. } = curve else {
            panic!("not an ellipse");
        };
        assert_relative_eq!(major.norm().value, 4.);
        assert_relative_eq!(minor.norm().value, 2.);
        assert_abs_diff_eq!(major.dot(minor).value, 0., epsilon = 1e-12);
        assert_eq!(Curve::ellipse_normal(major, minor), Some(dir!(0, 0, -1)));
    }

    #[test]
    fn span_along_an_ellipse() {
        let span = quarter_of_an_ellipse();
        assert_relative_eq!(span.sweep().get::<radian>(), core::f64::consts::FRAC_PI_2);
        let halfway = point!((1. + 2f64.sqrt()).m(), 0.m(), (1. + 0.5f64.sqrt()).m());
        assert_abs_diff_eq!(span.point_at(0.5), halfway, epsilon = 1e-12);
        assert_relative_eq!(span.position_of(halfway).unwrap(), 0.5);
        assert_eq!(span.position_of(point!(-1.m(), 0.m(), 1.m())), None);
        assert_eq!(span.position_of(point!(2.m(), 0.m(), 1.m())), None);
    }

    #[test]
    fn reversed_span_along_an_ellipse() {
        let reversed = quarter_of_an_ellipse().reversed();
        assert_relative_eq!(
            reversed.sweep().get::<radian>(),
            core::f64::consts::FRAC_PI_2
        );
        assert_abs_diff_eq!(
            reversed.point_at(0.25),
            quarter_of_an_ellipse().point_at(0.75),
            epsilon = 1e-12
        );
    }

    #[test]
    fn solid_with_edges_along_an_ellipse() {
        let rod = super::measure::tests::slanted_rod(1., 1., 3.);
        assert_eq!(rod.validate(), Ok(()));
        assert_relative_eq!(
            rod.edge_sweep(EdgeId(4)).get::<radian>(),
            core::f64::consts::PI
        );
        assert_abs_diff_eq!(
            rod.point_on_edge(EdgeId(4), 0.5),
            point!(0.m(), 1.m(), 2.m()),
            epsilon = 1e-12
        );
        let spans = rod.spans(EdgeUse {
            edge: EdgeId(5),
            reversed: true,
        });
        assert_eq!(spans.len(), 1);
        assert_abs_diff_eq!(
            spans[0].point_at(0.5),
            point!(0.m(), -1.m(), 2.m()),
            epsilon = 1e-12
        );
    }

    #[test]
    fn edge_that_does_not_end_on_its_ellipse() {
        let mut rod = super::measure::tests::slanted_rod(1., 1., 3.);
        rod.vertices[2] = point!(1.m(), 0.m(), 3.5.m());
        assert!(matches!(rod.validate(), Err(Defect::DegenerateEdge(_))));
    }
}
