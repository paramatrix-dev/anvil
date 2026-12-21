use crate::{Dir, Point, core::tolerance::COINCIDENCE, faces::Surface};

use super::{EdgeId, FaceId, Solid, SolidEdge, SolidFace, VertexId};

/// The largest difference between the components of two directions that count as the same.
const SAME_DIRECTION: f64 = 1e-9;

impl Solid {
    /// Return the faces of this `Solid` in groups that each cover a connected piece of a
    /// single surface.
    ///
    /// Curved surfaces are divided into several faces, like the halves of a sphere. A group
    /// holds all of them, so a sphere has a single group.
    pub(crate) fn face_groups(&self) -> Vec<Vec<FaceId>> {
        // the group of a face is found by following the links until a face links to itself
        let mut links: Vec<usize> = (0..self.faces.len()).collect();
        let group_of = |links: &[usize], mut face: usize| {
            while links[face] != face {
                face = links[face];
            }
            face
        };

        let mut users: Vec<Vec<usize>> = vec![vec![]; self.edges.len()];
        for (index, face) in self.faces.iter().enumerate() {
            for edge_use in face.boundaries.iter().flatten() {
                users[edge_use.edge.0].push(index);
            }
        }
        for faces in users {
            let [first, second] = faces[..] else {
                continue;
            };
            if covers_same_surface(&self.faces[first], &self.faces[second]) {
                let (first, second) = (group_of(&links, first), group_of(&links, second));
                links[first.max(second)] = first.min(second);
            }
        }

        let mut groups: Vec<Vec<FaceId>> = vec![vec![]; self.faces.len()];
        for face in 0..self.faces.len() {
            groups[group_of(&links, face)].push(FaceId(face));
        }
        groups.retain(|group| !group.is_empty());
        groups
    }

    /// Return the closed shells this `Solid` consists of, which are the faces that are
    /// connected by edges.
    ///
    /// Every shell is returned as a solid of its own. The volume of shells around voids, like a
    /// bubble in a body, is negative.
    pub(crate) fn shells(&self) -> Vec<Self> {
        let mut shell_of_face: Vec<Option<usize>> = vec![None; self.faces.len()];
        let mut users: Vec<Vec<usize>> = vec![vec![]; self.edges.len()];
        for (index, face) in self.faces.iter().enumerate() {
            for edge_use in face.boundaries.iter().flatten() {
                users[edge_use.edge.0].push(index);
            }
        }
        let mut shell_count = 0;
        for first in 0..self.faces.len() {
            if shell_of_face[first].is_some() {
                continue;
            }
            let mut pending = vec![first];
            while let Some(face) = pending.pop() {
                if shell_of_face[face].replace(shell_count).is_some() {
                    continue;
                }
                let edges = self.faces[face].boundaries.iter().flatten();
                pending.extend(edges.flat_map(|edge_use| users[edge_use.edge.0].iter().copied()));
            }
            shell_count += 1;
        }

        (0..shell_count)
            .map(|shell| {
                // the vertices and edges of the shell with their positions in its own lists
                let mut vertices: Vec<usize> = vec![];
                let mut edges: Vec<usize> = vec![];
                let position_in = |list: &mut Vec<usize>, item: usize| {
                    list.iter()
                        .position(|other| *other == item)
                        .unwrap_or_else(|| {
                            list.push(item);
                            list.len() - 1
                        })
                };
                let mut faces = vec![];
                for (_, face) in (self.faces.iter().enumerate())
                    .filter(|(index, _)| shell_of_face[*index] == Some(shell))
                {
                    let mut face = face.clone();
                    for edge_use in face.boundaries.iter_mut().flatten() {
                        edge_use.edge = EdgeId(position_in(&mut edges, edge_use.edge.0));
                    }
                    faces.push(face);
                }
                let edges = edges
                    .iter()
                    .map(|edge| {
                        let edge = self.edges[*edge];
                        SolidEdge {
                            start: VertexId(position_in(&mut vertices, edge.start.0)),
                            end: VertexId(position_in(&mut vertices, edge.end.0)),
                            curve: edge.curve,
                        }
                    })
                    .collect();
                Self {
                    vertices: vertices
                        .iter()
                        .map(|vertex| self.vertices[*vertex])
                        .collect(),
                    edges,
                    faces,
                }
            })
            .collect()
    }
}

/// Return true if two faces lie on the same surface and have the solid on the same side of it.
fn covers_same_surface(first: &SolidFace, second: &SolidFace) -> bool {
    match (first.surface, second.surface) {
        (
            Surface::Plane { origin, normal },
            Surface::Plane {
                origin: other_origin,
                normal: other_normal,
            },
        ) => {
            let outward =
                |normal: Dir<3>, flipped| if flipped { normal.reversed() } else { normal };
            is_same_direction(
                outward(normal, first.flipped),
                outward(other_normal, second.flipped),
            ) && (other_origin - origin).along(normal).abs() < COINCIDENCE
        }
        (
            Surface::Cylinder { axis, radius },
            Surface::Cylinder {
                axis: other_axis,
                radius: other_radius,
            },
        ) => {
            first.flipped == second.flipped
                && (radius - other_radius).abs() < COINCIDENCE
                && (is_same_direction(axis.direction, other_axis.direction)
                    || is_same_direction(axis.direction, other_axis.direction.reversed()))
                && distance_to_line(other_axis.origin, axis.origin, axis.direction) < COINCIDENCE
        }
        (
            Surface::Sphere { center, radius },
            Surface::Sphere {
                center: other_center,
                radius: other_radius,
            },
        ) => {
            first.flipped == second.flipped
                && (radius - other_radius).abs() < COINCIDENCE
                && center.is_close_to(other_center)
        }
        _ => false,
    }
}

fn is_same_direction(first: Dir<3>, second: Dir<3>) -> bool {
    first
        .components()
        .iter()
        .zip(second.components())
        .all(|(a, b)| (a - b).abs() < SAME_DIRECTION)
}

fn distance_to_line(point: Point<3>, origin: Point<3>, direction: Dir<3>) -> crate::Length {
    let offset = point - origin;
    (offset - direction * offset.along(direction)).norm()
}

#[cfg(test)]
mod tests {
    use approx::assert_relative_eq;

    use super::*;
    use crate::{Axis, IntoAngle, IntoLength, point};

    fn cube(x: f64) -> Solid {
        Solid::cuboid(point!(x.m(), 0.m(), 0.m()), 1.m(), 1.m(), 1.m()).unwrap()
    }

    #[test]
    fn flat_faces_stay_on_their_own() {
        assert_eq!(cube(0.).face_groups().len(), 6);
    }

    #[test]
    fn wall_of_a_cylinder_is_one_group() {
        let cylinder = Solid::cylinder(1.m(), 2.m()).unwrap();
        assert_eq!(cylinder.face_groups().len(), 3);
    }

    #[test]
    fn sphere_is_one_group() {
        let sphere = Solid::sphere(1.m()).unwrap();
        let groups = sphere.face_groups();
        assert_eq!(groups.len(), 1);
        assert_eq!(groups[0].len(), sphere.faces().len());
    }

    #[test]
    fn every_face_is_in_exactly_one_group() {
        let solid = cube(0.)
            .subtract(&Solid::cylinder(0.25.m(), 4.m()).unwrap())
            .unwrap()
            .unwrap();
        let mut faces: Vec<FaceId> = solid.face_groups().into_iter().flatten().collect();
        faces.sort_by_key(|face| face.0);
        let all: Vec<FaceId> = (0..solid.faces().len()).map(FaceId).collect();
        assert_eq!(faces, all);
    }

    #[test]
    fn hole_adds_one_group() {
        let hole =
            Solid::cylinder(0.25.m(), 4.m())
                .unwrap()
                .translated(point!(0.5.m(), 0.5.m(), 0.m()));
        let solid = cube(0.).subtract(&hole).unwrap().unwrap();
        assert_eq!(solid.face_groups().len(), 7);
    }

    #[test]
    fn separate_bodies_keep_their_faces_apart() {
        let solid = cube(0.).add(&cube(5.)).unwrap().unwrap();
        assert_eq!(solid.face_groups().len(), 12);
    }

    #[test]
    fn faces_in_the_same_plane_that_do_not_touch_stay_apart() {
        // the notch divides the top of the block into two areas
        let block = Solid::cuboid(point!(0, 0, 0), 3.m(), 1.m(), 1.m()).unwrap();
        let notch = Solid::cuboid(point!(1.m(), -1.m(), 0.5.m()), 1.m(), 3.m(), 1.m()).unwrap();
        let solid = block.subtract(&notch).unwrap().unwrap();
        assert_eq!(solid.face_groups().len(), 10);
    }

    #[test]
    fn merged_blocks_have_no_faces_along_their_seam() {
        let solid = cube(0.).add(&cube(1.)).unwrap().unwrap();
        assert_eq!(solid.face_groups().len(), 6);
    }

    #[test]
    fn shells_are_the_separate_bodies() {
        let solid = cube(0.).add(&cube(5.)).unwrap().unwrap();
        let shells = solid.shells();
        assert_eq!(shells.len(), 2);
        for shell in shells {
            assert_eq!(shell.validate(), Ok(()));
            assert_eq!(shell.vertices().len(), 8);
            assert_relative_eq!(shell.volume().value, 1., max_relative = 1e-9);
        }
    }

    #[test]
    fn shell_around_a_void_has_a_negative_volume() {
        let bubble = Solid::sphere(0.25.m())
            .unwrap()
            .translated(point!(0.5.m(), 0.5.m(), 0.5.m()));
        let solid = cube(0.).subtract(&bubble).unwrap().unwrap();
        let volumes: Vec<f64> = solid.shells().iter().map(|s| s.volume().value).collect();
        assert_eq!(volumes.len(), 2);
        assert_relative_eq!(
            volumes[0] + volumes[1],
            solid.volume().value,
            max_relative = 1e-9
        );
        assert!(volumes.iter().any(|volume| *volume < 0.));
    }

    #[test]
    fn groups_do_not_depend_on_the_position_of_the_solid() {
        let cylinder = Solid::cylinder(1.m(), 2.m())
            .unwrap()
            .rotated_around(Axis::<3>::x(), 33.deg())
            .translated(point!(1.m(), 2.m(), 3.m()));
        assert_eq!(cylinder.face_groups().len(), 3);
    }
}
