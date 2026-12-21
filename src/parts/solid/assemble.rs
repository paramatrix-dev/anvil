use crate::{Point, core::tolerance::COINCIDENCE};

use super::{
    Defect, EdgeId, EdgeUse, FaceId, Region, Solid, SolidEdge, SolidFace, Span, VertexId,
    chart::Chart,
};

impl Solid {
    /// Construct a `Solid` from faces, which are given as areas on charts of their surfaces.
    ///
    /// The faces do not have to agree on where their shared edges start and end: edges are
    /// divided wherever a corner of another face lies on them.
    pub(crate) fn from_faces(faces: &[(Chart, Region)]) -> Result<Self, Defect> {
        // every face as its chart and its boundaries, which are closed chains of pieces
        let mut outlines: Vec<(Chart, Vec<Vec<Span>>)> = vec![];
        for (chart, region) in faces {
            for (boundary, holes) in region.areas() {
                let chains = std::iter::once(&boundary)
                    .chain(&holes)
                    .map(|chain| {
                        chain
                            .segments()
                            .iter()
                            .map(|segment| chart.span_of(*segment))
                            .collect::<Option<Vec<Span>>>()
                    })
                    .collect::<Option<Vec<Vec<Span>>>>()
                    .ok_or(Defect::OpenBoundary(FaceId(outlines.len())))?;
                outlines.push((*chart, chains));
            }
        }

        let mut vertices: Vec<Point<3>> = vec![];
        for span in outlines
            .iter()
            .flat_map(|(_, chains)| chains.iter().flatten())
        {
            for point in [span.start, span.end] {
                if !vertices.iter().any(|vertex| vertex.is_close_to(point)) {
                    vertices.push(point);
                }
            }
        }
        let vertex_at = |point: Point<3>| vertices.iter().position(|v| v.is_close_to(point));

        let mut edges: Vec<SolidEdge> = vec![];
        // the middle of every edge and whether a face already uses it against its direction
        let mut middles: Vec<Point<3>> = vec![];
        let mut has_reversed_use: Vec<bool> = vec![];
        let mut solid_faces = vec![];
        for (chart, chains) in &outlines {
            let mut boundaries = vec![];
            for chain in chains {
                let mut boundary = vec![];
                for span in chain {
                    for piece in between_vertices(*span, &vertices) {
                        let (Some(start), Some(end)) =
                            (vertex_at(piece.start), vertex_at(piece.end))
                        else {
                            continue;
                        };
                        let (start, end) = (VertexId(start), VertexId(end));
                        if start == end {
                            continue;
                        }
                        let middle = piece.point_at(0.5);
                        let opposite = (0..edges.len()).find(|index| {
                            let edge = edges[*index];
                            // the same curve may be known in two ways that do not agree on
                            // where its middle is
                            let runs_along = || {
                                Span {
                                    start: vertices[edge.start.0],
                                    end: vertices[edge.end.0],
                                    curve: edge.curve,
                                }
                                .position_of(middle)
                                .is_some()
                            };
                            edge.start == end
                                && edge.end == start
                                && !has_reversed_use[*index]
                                && (middles[*index].distance_to(middle) < COINCIDENCE * 100.
                                    || runs_along())
                        });
                        boundary.push(match opposite {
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
                                    curve: piece.curve,
                                });
                                middles.push(middle);
                                has_reversed_use.push(false);
                                EdgeUse {
                                    edge: EdgeId(edges.len() - 1),
                                    reversed: false,
                                }
                            }
                        });
                    }
                }
                boundaries.push(boundary);
            }
            solid_faces.push(SolidFace {
                surface: chart.surface(),
                flipped: chart.flipped(),
                boundaries,
            });
        }
        Self::new(vertices, edges, solid_faces)
    }
}

/// Return a piece divided at all vertices that lie on it.
fn between_vertices(span: Span, vertices: &[Point<3>]) -> Vec<Span> {
    let mut cuts: Vec<(f64, Point<3>)> = vertices
        .iter()
        .filter_map(|vertex| Some((span.position_of(*vertex)?, *vertex)))
        .collect();
    cuts.sort_by(|a, b| a.0.total_cmp(&b.0));

    let mut pieces = vec![];
    let mut start = span.start;
    for (_, vertex) in cuts {
        pieces.push(Span {
            start,
            end: vertex,
            curve: span.curve,
        });
        start = vertex;
    }
    pieces.push(Span {
        start,
        end: span.end,
        curve: span.curve,
    });
    pieces
}

#[cfg(test)]
mod tests {
    use approx::assert_relative_eq;
    use uom::si::volume::cubic_meter;

    use core::f64::consts::PI;

    use super::*;
    use crate::{Edge, IntoLength, Plane, dir, point};

    fn cube_faces() -> Vec<(Chart, Region)> {
        let cube = Solid::cuboid(point!(0, 0, 0), 2.m(), 2.m(), 2.m()).unwrap();
        cube.faces()
            .iter()
            .map(|face| cube.face_region(face).unwrap())
            .collect()
    }

    fn top(height: f64) -> Chart {
        let origin = point!(0.m(), 0.m(), height.m());
        Chart::Plane(Plane::new(origin, dir!(1, 0, 0), dir!(0, 1, 0)).unwrap())
    }

    fn without_top(faces: Vec<(Chart, Region)>) -> Vec<(Chart, Region)> {
        faces
            .into_iter()
            .filter(|(chart, _)| chart.outward_at(point!(0, 0, 0)) != Some(dir!(0, 0, 1)))
            .collect()
    }

    fn all_faces(solid: &Solid) -> Vec<(Chart, Region)> {
        solid
            .faces()
            .iter()
            .map(|face| solid.face_region(face).unwrap())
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
        let cube = Solid::from_faces(&cube_faces()).unwrap();
        assert_eq!(cube.faces().len(), 6);
        assert_eq!(cube.edges().len(), 12);
        assert_eq!(cube.vertices().len(), 8);
        assert_relative_eq!(cube.volume().get::<cubic_meter>(), 8.);
    }

    #[test]
    fn face_in_two_pieces_splits_the_edges_of_its_neighbors() {
        let top = top(2.);
        let mut faces = without_top(cube_faces());
        faces.push((top, rectangle(0., 0., 1., 2.)));
        faces.push((top, rectangle(1., 0., 2., 2.)));

        let cube = Solid::from_faces(&faces).unwrap();
        assert_eq!(cube.faces().len(), 7);
        assert_eq!(cube.vertices().len(), 10);
        assert_eq!(cube.edges().len(), 15);
        assert_relative_eq!(cube.volume().get::<cubic_meter>(), 8.);
    }

    #[test]
    fn region_with_separate_areas_becomes_separate_faces() {
        let top = top(2.);
        let mut faces = without_top(cube_faces());
        let two_areas = rectangle(0., 0., 0.5, 2.)
            .add(&rectangle(1.5, 0., 2., 2.))
            .unwrap();
        faces.push((top, two_areas));
        faces.push((top, rectangle(0.5, 0., 1.5, 2.)));

        let cube = Solid::from_faces(&faces).unwrap();
        assert_eq!(cube.faces().len(), 8);
        assert_relative_eq!(cube.volume().get::<cubic_meter>(), 8.);
    }

    #[test]
    fn missing_face() {
        let mut faces = cube_faces();
        faces.pop();
        assert!(matches!(
            Solid::from_faces(&faces),
            Err(Defect::EdgeNotShared(_))
        ));
    }

    #[test]
    fn no_faces() {
        assert_eq!(Solid::from_faces(&[]), Err(Defect::NoFaces));
    }

    #[test]
    fn faces_of_a_cylinder() {
        let cylinder = Solid::cylinder(1.m(), 2.m()).unwrap();
        let rebuilt = Solid::from_faces(&all_faces(&cylinder)).unwrap();
        assert_eq!(rebuilt.faces().len(), 4);
        assert_eq!(rebuilt.edges().len(), 6);
        assert_eq!(rebuilt.vertices().len(), 4);
        assert_relative_eq!(
            rebuilt.volume().get::<cubic_meter>(),
            2. * PI,
            max_relative = 1e-12
        );
    }

    #[test]
    fn faces_of_a_sphere() {
        let sphere = Solid::sphere(1.m())
            .unwrap()
            .translated(point!(1.m(), 2.m(), 3.m()));
        let rebuilt = Solid::from_faces(&all_faces(&sphere)).unwrap();
        assert_eq!(rebuilt.faces().len(), 2);
        assert_eq!(rebuilt.edges().len(), 2);
        assert_relative_eq!(
            rebuilt.volume().get::<cubic_meter>(),
            4. / 3. * PI,
            max_relative = 1e-12
        );
    }

    #[test]
    fn face_in_two_pieces_splits_the_arcs_of_its_neighbors() {
        let cylinder = Solid::cylinder(1.m(), 2.m()).unwrap();
        let mut faces = without_top(all_faces(&cylinder));
        let disc = Region::from_edges(&[
            Edge::Arc(
                point!(1.m(), 0.m()),
                point!(0.m(), 1.m()),
                point!(-1.m(), 0.m()),
            ),
            Edge::Arc(
                point!(-1.m(), 0.m()),
                point!(0.m(), -1.m()),
                point!(1.m(), 0.m()),
            ),
        ])
        .unwrap();
        // the halves of the top meet in a line that ends in the middle of the arcs
        faces.push((
            top(1.),
            disc.intersect(&rectangle(0., -2., 2., 2.)).unwrap(),
        ));
        faces.push((
            top(1.),
            disc.intersect(&rectangle(-2., -2., 0., 2.)).unwrap(),
        ));

        let rebuilt = Solid::from_faces(&faces).unwrap();
        assert_eq!(rebuilt.faces().len(), 5);
        assert_eq!(rebuilt.vertices().len(), 6);
        assert_relative_eq!(
            rebuilt.volume().get::<cubic_meter>(),
            2. * PI,
            max_relative = 1e-12
        );
    }
}
