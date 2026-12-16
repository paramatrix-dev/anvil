use crate::{
    Plane, Point,
    core::tolerance::COINCIDENCE,
    faces::Surface,
    sketches::{Region, Segment},
};

use super::{Curve, EdgeId, EdgeUse, Solid, SolidEdge, SolidFace, VertexId};

impl Solid {
    /// Construct a `Solid` from flat faces with straight edges, which are given as areas in the
    /// coordinates of planes whose normals point out of the solid.
    ///
    /// The faces do not have to agree on where their shared edges start and end: edges are
    /// divided wherever a corner of another face lies on them. `None` is returned if the faces
    /// do not enclose a volume or have edges that are not straight.
    pub(crate) fn from_flat_faces(faces: &[(Plane, Region)]) -> Option<Self> {
        let mut vertices: Vec<Point<3>> = vec![];
        let mut vertex_at = |point: Point<3>| {
            let known = vertices.iter().position(|vertex| vertex.is_close_to(point));
            VertexId(known.unwrap_or_else(|| {
                vertices.push(point);
                vertices.len() - 1
            }))
        };

        // every face as its plane and its boundaries, which are closed chains of vertices
        let mut outlines: Vec<(Plane, Vec<Vec<VertexId>>)> = vec![];
        for (plane, region) in faces {
            for (boundary, holes) in region.areas() {
                let mut chains = vec![];
                for chain in std::iter::once(&boundary).chain(&holes) {
                    let mut corners = vec![];
                    for segment in chain.segments() {
                        let Segment::Line { start, .. } = segment else {
                            return None;
                        };
                        corners.push(vertex_at(start.to_3d(*plane)));
                    }
                    corners.dedup();
                    chains.push(corners);
                }
                outlines.push((*plane, chains));
            }
        }

        let mut edges: Vec<SolidEdge> = vec![];
        let mut has_reversed_use: Vec<bool> = vec![];
        let mut solid_faces = vec![];
        for (plane, chains) in &outlines {
            let boundaries = chains
                .iter()
                .map(|chain| {
                    let corners = with_vertices_on_edges(chain, &vertices);
                    (0..corners.len())
                        .map(|position| {
                            let start = corners[position];
                            let end = corners[(position + 1) % corners.len()];
                            let opposite = (0..edges.len()).find(|index| {
                                let edge = edges[*index];
                                edge.start == end && edge.end == start && !has_reversed_use[*index]
                            });
                            match opposite {
                                Some(index) => {
                                    has_reversed_use[index] = true;
                                    EdgeUse {
                                        edge: EdgeId(index),
                                        reversed: true,
                                    }
                                }
                                None => {
                                    edges.push(SolidEdge {
                                        start,
                                        end,
                                        curve: Curve::Line,
                                    });
                                    has_reversed_use.push(false);
                                    EdgeUse {
                                        edge: EdgeId(edges.len() - 1),
                                        reversed: false,
                                    }
                                }
                            }
                        })
                        .collect()
                })
                .collect();
            solid_faces.push(SolidFace {
                surface: Surface::Plane {
                    origin: plane.origin(),
                    normal: plane.normal(),
                },
                flipped: false,
                boundaries,
            });
        }
        Self::new(vertices, edges, solid_faces).ok()
    }
}

/// Return a closed chain of vertices with all other vertices added that lie on the straight
/// lines between consecutive vertices.
fn with_vertices_on_edges(chain: &[VertexId], vertices: &[Point<3>]) -> Vec<VertexId> {
    let mut result = vec![];
    for position in 0..chain.len() {
        let start = chain[position];
        let end = chain[(position + 1) % chain.len()];
        result.push(start);

        let offset = vertices[end.0] - vertices[start.0];
        let length = offset.norm();
        let Ok(direction) = vertices[end.0].direction_from(vertices[start.0]) else {
            continue;
        };
        let mut between: Vec<_> = (0..vertices.len())
            .filter_map(|index| {
                let from_start = vertices[index] - vertices[start.0];
                let along = from_start.along(direction);
                let beside = (from_start - direction * along).norm();
                let is_between =
                    beside < COINCIDENCE && along > COINCIDENCE && along < length - COINCIDENCE;
                is_between.then_some((along, VertexId(index)))
            })
            .collect();
        between.sort_by(|a, b| a.0.value.total_cmp(&b.0.value));
        result.extend(between.into_iter().map(|(_, vertex)| vertex));
    }
    result
}

#[cfg(test)]
mod tests {
    use approx::assert_relative_eq;
    use uom::si::volume::cubic_meter;

    use super::*;
    use crate::{Edge, IntoLength, dir, point};

    fn cube_faces() -> Vec<(Plane, Region)> {
        let cube = Solid::cuboid(point!(0, 0, 0), 2.m(), 2.m(), 2.m()).unwrap();
        cube.faces()
            .iter()
            .map(|face| cube.flat_region(face).unwrap())
            .collect()
    }

    fn rectangle(x1: f64, y1: f64, x2: f64, y2: f64) -> Region {
        Region::from_edges(&[
            Edge::Line(point!(x1.m(), y1.m()), point!(x2.m(), y1.m())),
            Edge::Line(point!(x2.m(), y1.m()), point!(x2.m(), y2.m())),
            Edge::Line(point!(x2.m(), y2.m()), point!(x1.m(), y2.m())),
            Edge::Line(point!(x1.m(), y2.m()), point!(x1.m(), y1.m())),
        ])
        .unwrap()
    }

    #[test]
    fn faces_of_a_cube() {
        let cube = Solid::from_flat_faces(&cube_faces()).unwrap();
        assert_eq!(cube.faces().len(), 6);
        assert_eq!(cube.edges().len(), 12);
        assert_eq!(cube.vertices().len(), 8);
        assert_relative_eq!(cube.volume().get::<cubic_meter>(), 8.);
    }

    #[test]
    fn face_in_two_pieces_splits_the_edges_of_its_neighbors() {
        let top = Plane::new(point!(0.m(), 0.m(), 2.m()), dir!(1, 0, 0), dir!(0, 1, 0)).unwrap();
        let mut faces: Vec<(Plane, Region)> = cube_faces()
            .into_iter()
            .filter(|(plane, _)| plane.normal() != dir!(0, 0, 1))
            .collect();
        faces.push((top, rectangle(0., 0., 1., 2.)));
        faces.push((top, rectangle(1., 0., 2., 2.)));

        let cube = Solid::from_flat_faces(&faces).unwrap();
        assert_eq!(cube.faces().len(), 7);
        assert_eq!(cube.vertices().len(), 10);
        assert_eq!(cube.edges().len(), 15);
        assert_relative_eq!(cube.volume().get::<cubic_meter>(), 8.);
    }

    #[test]
    fn region_with_separate_areas_becomes_separate_faces() {
        let top = Plane::new(point!(0.m(), 0.m(), 2.m()), dir!(1, 0, 0), dir!(0, 1, 0)).unwrap();
        let mut faces: Vec<(Plane, Region)> = cube_faces()
            .into_iter()
            .filter(|(plane, _)| plane.normal() != dir!(0, 0, 1))
            .collect();
        let two_areas = rectangle(0., 0., 0.5, 2.)
            .add(&rectangle(1.5, 0., 2., 2.))
            .unwrap();
        faces.push((top, two_areas));
        faces.push((top, rectangle(0.5, 0., 1.5, 2.)));

        let cube = Solid::from_flat_faces(&faces).unwrap();
        assert_eq!(cube.faces().len(), 8);
        assert_relative_eq!(cube.volume().get::<cubic_meter>(), 8.);
    }

    #[test]
    fn missing_face() {
        let mut faces = cube_faces();
        faces.pop();
        assert_eq!(Solid::from_flat_faces(&faces), None);
    }

    #[test]
    fn no_faces() {
        assert_eq!(Solid::from_flat_faces(&[]), None);
    }
}
