use uom::si::length::meter;

use crate::{
    Angle, Length, Plane, core::tolerance::COINCIDENCE, faces::Surface, sketches::Area,
    sketches::Segment,
};

use super::{Curve, EdgeId, EdgeUse, Solid, SolidEdge, SolidFace, VertexId};

impl Solid {
    /// Construct the `Solid` that is created by moving areas on a plane along its normal.
    ///
    /// A negative thickness moves the areas against the normal.
    pub(crate) fn extrusion(areas: &[Area], plane: Plane, thickness: Length) -> Option<Self> {
        let up = plane.normal();
        let height = thickness.abs();
        if height < COINCIDENCE {
            return None;
        }
        let bottom_offset = up * thickness.min(Length::new::<meter>(0.));
        let top_offset = bottom_offset + up * height;

        let mut vertices = vec![];
        let mut edges = vec![];
        let mut faces = vec![];
        for area in areas {
            let mut bottom_boundaries = vec![];
            let mut top_boundaries = vec![];
            for boundary in std::iter::once(&area.boundary).chain(&area.holes) {
                let segments: Vec<Segment> = boundary
                    .iter()
                    .flat_map(Segment::from_edge)
                    .flat_map(|segment| {
                        // faces on cylinders span at most half a turn
                        if segment.sweep().abs() > Angle::HALF_TURN * (1. + 1e-9) {
                            segment.split_at(&[segment.midpoint()])
                        } else {
                            vec![segment]
                        }
                    })
                    .collect();
                let count = segments.len();
                let first_vertex = vertices.len();
                let first_edge = edges.len();
                let bottom_vertex = |index: usize| VertexId(first_vertex + index % count);
                let top_vertex = |index: usize| VertexId(first_vertex + count + index % count);
                let edge_use = |index: usize, reversed| EdgeUse {
                    edge: EdgeId(first_edge + index),
                    reversed,
                };
                let bottom_edge = |index: usize, reversed| edge_use(index, reversed);
                let top_edge = |index: usize, reversed| edge_use(count + index, reversed);
                let upright_edge =
                    |index: usize, reversed| edge_use(2 * count + index % count, reversed);

                for offset in [bottom_offset, top_offset] {
                    vertices.extend(segments.iter().map(|s| s.start().to_3d(plane) + offset));
                }
                for (offset, start_of) in [
                    (bottom_offset, &bottom_vertex as &dyn Fn(usize) -> VertexId),
                    (top_offset, &top_vertex),
                ] {
                    edges.extend(
                        segments
                            .iter()
                            .enumerate()
                            .map(|(index, segment)| SolidEdge {
                                start: start_of(index),
                                end: start_of(index + 1),
                                curve: match *segment {
                                    Segment::Bent { bend, .. } => match bend {},
                                    Segment::Line { .. } => Curve::Line,
                                    Segment::Arc {
                                        center,
                                        counter_clockwise,
                                        ..
                                    } => Curve::Circle {
                                        center: center.to_3d(plane) + offset,
                                        normal: if counter_clockwise { up } else { up.reversed() },
                                    },
                                },
                            }),
                    );
                }
                edges.extend((0..count).map(|index| SolidEdge {
                    start: bottom_vertex(index),
                    end: top_vertex(index),
                    curve: Curve::Line,
                }));

                for (index, segment) in segments.iter().enumerate() {
                    let (surface, flipped) = match *segment {
                        Segment::Bent { bend, .. } => match bend {},
                        Segment::Line { start, end } => {
                            let along = end.to_3d(plane).direction_from(start.to_3d(plane)).ok()?;
                            let surface = Surface::Plane {
                                origin: start.to_3d(plane) + bottom_offset,
                                // the area is on the left of its boundary, so outside is right
                                normal: along.perpendicular_to(up)?,
                            };
                            (surface, false)
                        }
                        Segment::Arc {
                            start,
                            center,
                            counter_clockwise,
                            ..
                        } => {
                            let surface = Surface::Cylinder {
                                axis: (center.to_3d(plane) + bottom_offset, up).into(),
                                radius: start.distance_to(center),
                            };
                            // clockwise arcs curve away from the area, like the wall of a hole
                            (surface, !counter_clockwise)
                        }
                    };
                    faces.push(SolidFace {
                        surface,
                        flipped,
                        boundaries: vec![vec![
                            bottom_edge(index, false),
                            upright_edge(index + 1, false),
                            top_edge(index, true),
                            upright_edge(index, true),
                        ]],
                    });
                }
                bottom_boundaries.push((0..count).rev().map(|i| bottom_edge(i, true)).collect());
                top_boundaries.push((0..count).map(|i| top_edge(i, false)).collect());
            }
            faces.push(SolidFace {
                surface: Surface::Plane {
                    origin: plane.origin() + bottom_offset,
                    normal: up.reversed(),
                },
                flipped: false,
                boundaries: bottom_boundaries,
            });
            faces.push(SolidFace {
                surface: Surface::Plane {
                    origin: plane.origin() + top_offset,
                    normal: up,
                },
                flipped: false,
                boundaries: top_boundaries,
            });
        }
        Self::new(vertices, edges, faces).ok()
    }
}

#[cfg(test)]
mod tests {
    use core::f64::consts::PI;

    use approx::{assert_abs_diff_eq, assert_relative_eq};
    use uom::si::volume::cubic_meter;

    use super::*;
    use crate::{Edge, IntoLength, dir, point};

    fn volume(solid: &Solid) -> f64 {
        solid.volume().get::<cubic_meter>()
    }

    fn rectangle(x1: f64, y1: f64, x2: f64, y2: f64) -> Vec<Edge> {
        vec![
            Edge::Line(point!(x1.m(), y1.m()), point!(x2.m(), y1.m())),
            Edge::Line(point!(x2.m(), y1.m()), point!(x2.m(), y2.m())),
            Edge::Line(point!(x2.m(), y2.m()), point!(x1.m(), y2.m())),
            Edge::Line(point!(x1.m(), y2.m()), point!(x1.m(), y1.m())),
        ]
    }

    /// A circle around the origin that runs clockwise, like the boundary of a hole.
    fn clockwise_circle(radius: f64) -> Vec<Edge> {
        vec![
            Edge::Arc(
                point!(-radius.m(), 0.m()),
                point!(0.m(), radius.m()),
                point!(radius.m(), 0.m()),
            ),
            Edge::Arc(
                point!(radius.m(), 0.m()),
                point!(0.m(), -radius.m()),
                point!(-radius.m(), 0.m()),
            ),
        ]
    }

    /// A 2m x 2m square with a half circle attached on the left and right.
    fn stadium() -> Vec<Edge> {
        vec![
            Edge::Line(point!(-1.m(), -1.m()), point!(1.m(), -1.m())),
            Edge::Arc(
                point!(1.m(), -1.m()),
                point!(2.m(), 0.m()),
                point!(1.m(), 1.m()),
            ),
            Edge::Line(point!(1.m(), 1.m()), point!(-1.m(), 1.m())),
            Edge::Arc(
                point!(-1.m(), 1.m()),
                point!(-2.m(), 0.m()),
                point!(-1.m(), -1.m()),
            ),
        ]
    }

    fn area(boundary: Vec<Edge>) -> Area {
        Area {
            boundary,
            holes: vec![],
        }
    }

    #[test]
    fn rectangle_becomes_cuboid() {
        let solid = Solid::extrusion(&[area(rectangle(0., 0., 1., 2.))], Plane::xy(), 3.m());
        let solid = solid.unwrap();
        assert_eq!(solid.faces().len(), 6);
        assert_relative_eq!(volume(&solid), 6.);
        assert_abs_diff_eq!(
            solid.center(),
            point!(0.5.m(), 1.m(), 1.5.m()),
            epsilon = 1e-12
        );
    }

    #[test]
    fn against_the_plane_normal() {
        let solid = Solid::extrusion(&[area(rectangle(0., 0., 1., 2.))], Plane::xy(), (-3.).m());
        let solid = solid.unwrap();
        assert_relative_eq!(volume(&solid), 6.);
        assert_abs_diff_eq!(
            solid.center(),
            point!(0.5.m(), 1.m(), -1.5.m()),
            epsilon = 1e-12
        );
    }

    #[test]
    fn arcs_become_cylindrical_faces() {
        let solid = Solid::extrusion(&[area(stadium())], Plane::xy(), 2.m()).unwrap();
        assert_eq!(solid.faces().len(), 6);
        assert_relative_eq!(volume(&solid), 2. * (4. + PI), max_relative = 1e-13);
        assert_abs_diff_eq!(solid.center(), point!(0.m(), 0.m(), 1.m()), epsilon = 1e-12);
    }

    #[test]
    fn arcs_of_more_than_half_a_turn_become_two_faces() {
        // three quarters of a disc
        let boundary = vec![
            Edge::Arc(
                point!(1.m(), 0.m()),
                point!(-1.m(), 0.m()),
                point!(0.m(), -1.m()),
            ),
            Edge::Line(point!(0.m(), -1.m()), point!(0, 0)),
            Edge::Line(point!(0, 0), point!(1.m(), 0.m())),
        ];
        let solid = Solid::extrusion(&[area(boundary)], Plane::xy(), 1.m()).unwrap();
        let curved_faces = solid
            .faces()
            .iter()
            .filter(|face| matches!(face.surface, Surface::Cylinder { .. }))
            .count();
        assert_eq!(curved_faces, 2);
        assert_relative_eq!(volume(&solid), 0.75 * PI, max_relative = 1e-12);
    }

    #[test]
    fn holes_are_left_out() {
        let with_hole = Area {
            boundary: rectangle(-1., -1., 1., 1.),
            holes: vec![clockwise_circle(0.5)],
        };
        let solid = Solid::extrusion(&[with_hole], Plane::xy(), 1.m()).unwrap();
        assert_relative_eq!(volume(&solid), 4. - PI / 4., max_relative = 1e-13);
        assert_abs_diff_eq!(
            solid.center(),
            point!(0.m(), 0.m(), 0.5.m()),
            epsilon = 1e-12
        );
    }

    #[test]
    fn separate_areas_become_separate_bodies() {
        let areas = [
            area(rectangle(0., 0., 1., 1.)),
            area(rectangle(3., 0., 4., 1.)),
        ];
        let solid = Solid::extrusion(&areas, Plane::xy(), 1.m()).unwrap();
        assert_eq!(solid.faces().len(), 12);
        assert_relative_eq!(volume(&solid), 2.);
        assert_abs_diff_eq!(
            solid.center(),
            point!(2.m(), 0.5.m(), 0.5.m()),
            epsilon = 1e-12
        );
    }

    #[test]
    fn on_a_tilted_plane_away_from_the_origin() {
        let plane = Plane::new(point!(1.m(), 2.m(), 3.m()), dir!(0, 1, 0), dir!(0, 0, 1)).unwrap();
        let solid = Solid::extrusion(&[area(stadium())], plane, 2.m());
        let solid = solid.unwrap();
        assert_relative_eq!(volume(&solid), 2. * (4. + PI), max_relative = 1e-12);
        assert_abs_diff_eq!(solid.center(), point!(2.m(), 2.m(), 3.m()), epsilon = 1e-11);
    }

    #[test]
    fn nothing_to_extrude() {
        assert_eq!(Solid::extrusion(&[], Plane::xy(), 1.m()), None);
        let areas = [area(rectangle(0., 0., 1., 1.))];
        assert_eq!(Solid::extrusion(&areas, Plane::xy(), 0.m()), None);
    }
}
