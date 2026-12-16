use core::f64::consts::{PI, TAU};

use uom::si::{angle::radian, area::square_meter, f64::Area};

use crate::{Angle, Axis, Dir, Length, Point, core::triangulate::triangulate, faces::Surface};

use super::{Curve, EdgeUse, Solid, SolidFace, measure::perpendicular_directions};

/// The triangles that approximate a face of a `Solid`.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct FaceMesh {
    pub(crate) points: Vec<Point<3>>,
    /// The direction that points out of the solid at every point.
    pub(crate) normals: Vec<Dir<3>>,
    /// The positions of the corners of every triangle in the list of points, running
    /// counter-clockwise when seen from outside the solid.
    pub(crate) triangles: Vec<[usize; 3]>,
}

impl FaceMesh {
    fn empty() -> Self {
        Self {
            points: vec![],
            normals: vec![],
            triangles: vec![],
        }
    }
}

impl Solid {
    /// Return triangles for every face that deviate from it by at most `tolerance`.
    ///
    /// Faces that meet in an edge share the points along it, so the triangles of all faces
    /// together enclose a volume without gaps.
    pub(crate) fn tessellate(&self, tolerance: Length) -> Vec<FaceMesh> {
        self.faces
            .iter()
            .map(|face| match face.surface {
                Surface::Plane { origin, normal } => {
                    let outward = if face.flipped {
                        normal.reversed()
                    } else {
                        normal
                    };
                    self.mesh_plane(face, origin, outward, tolerance)
                }
                Surface::Cylinder { axis, .. } => self.mesh_cylinder(face, axis, tolerance),
                Surface::Sphere { center, radius } => mesh_sphere(face, center, radius, tolerance),
            })
            .collect()
    }

    /// Return points along an edge in the direction of its use, including both of its ends.
    fn edge_points(&self, edge_use: EdgeUse, tolerance: Length) -> Vec<Point<3>> {
        let edge = self.edges[edge_use.edge.0];
        let steps = match edge.curve {
            Curve::Line => 1,
            Curve::Circle { center, .. } => {
                let radius = self.vertices[edge.start.0].distance_to(center);
                step_count(radius, self.edge_sweep(edge_use.edge), tolerance)
            }
        };
        let mut points: Vec<Point<3>> = (0..=steps)
            .map(|step| match step {
                // the ends are taken from the vertices so neighboring edges meet exactly
                0 => self.vertices[edge.start.0],
                _ if step == steps => self.vertices[edge.end.0],
                _ => self.point_on_edge(edge_use.edge, step as f64 / steps as f64),
            })
            .collect();
        if edge_use.reversed {
            points.reverse();
        }
        points
    }

    fn mesh_plane(
        &self,
        face: &SolidFace,
        origin: Point<3>,
        outward: Dir<3>,
        tolerance: Length,
    ) -> FaceMesh {
        let Some((u, v)) = perpendicular_directions(outward) else {
            return FaceMesh::empty();
        };
        let flatten = |point: &Point<3>| {
            let offset = *point - origin;
            Point::<2>::new([offset.along(u), offset.along(v)])
        };
        let loops: Vec<(Vec<Point<3>>, Vec<Point<2>>)> = face
            .boundaries
            .iter()
            .map(|boundary| {
                let points: Vec<Point<3>> = boundary
                    .iter()
                    .flat_map(|edge_use| {
                        let mut points = self.edge_points(*edge_use, tolerance);
                        points.pop();
                        points
                    })
                    .collect();
                let flat = points.iter().map(flatten).collect();
                (points, flat)
            })
            .collect();
        // seen from outside, only the boundaries of holes run clockwise
        let (outlines, holes): (Vec<_>, Vec<_>) = loops
            .iter()
            .partition(|(_, flat)| signed_area(flat) > Area::new::<square_meter>(0.));

        let mut mesh = FaceMesh::empty();
        for (points, flat) in &outlines {
            let own_holes: Vec<&(Vec<Point<3>>, Vec<Point<2>>)> = holes
                .iter()
                .filter(|(_, hole)| hole.first().is_some_and(|point| contains(flat, *point)))
                .copied()
                .collect();
            let flat_holes: Vec<Vec<Point<2>>> =
                own_holes.iter().map(|(_, hole)| hole.clone()).collect();

            let first_point = mesh.points.len();
            mesh.points.extend(points);
            mesh.points
                .extend(own_holes.iter().flat_map(|(points, _)| points));
            mesh.triangles.extend(
                triangulate(flat, &flat_holes)
                    .iter()
                    .map(|triangle| triangle.map(|corner| first_point + corner)),
            );
        }
        mesh.normals = vec![outward; mesh.points.len()];
        mesh
    }

    /// Mesh a face on a cylinder that lies between two arcs around its axis.
    fn mesh_cylinder(&self, face: &SolidFace, axis: Axis<3>, tolerance: Length) -> FaceMesh {
        let arcs: Vec<EdgeUse> = face
            .boundaries
            .iter()
            .flatten()
            .filter(|edge_use| matches!(self.edges[edge_use.edge.0].curve, Curve::Circle { .. }))
            .copied()
            .collect();
        let [first, second] = arcs[..] else {
            // other pieces of cylinders can not be built yet
            return FaceMesh::empty();
        };
        let near = self.edge_points(first, tolerance);
        // the boundary runs back along the second arc, so its points are in the opposite order
        let mut far = self.edge_points(second, tolerance);
        far.reverse();
        if near.len() != far.len() {
            return FaceMesh::empty();
        }

        let count = near.len();
        let triangles = (0..count - 1)
            .flat_map(|i| [[i, i + 1, count + i + 1], [i, count + i + 1, count + i]])
            .collect();
        let points: Vec<Point<3>> = near.into_iter().chain(far).collect();
        let normals = points
            .iter()
            .map(|point| {
                let offset = *point - axis.origin;
                let radial = offset - axis.direction * offset.along(axis.direction);
                let outward = radial
                    .direction_from(Point::<3>::origin())
                    .unwrap_or(axis.direction);
                if face.flipped {
                    outward.reversed()
                } else {
                    outward
                }
            })
            .collect();
        FaceMesh {
            points,
            normals,
            triangles,
        }
    }
}

/// Mesh a whole sphere along its circles of latitude and longitude.
fn mesh_sphere(face: &SolidFace, center: Point<3>, radius: Length, tolerance: Length) -> FaceMesh {
    if !face.boundaries.is_empty() {
        // pieces of spheres can not be built yet
        return FaceMesh::empty();
    }
    let around = step_count(radius, Angle::FULL_TURN, tolerance);
    let down = step_count(radius, Angle::HALF_TURN, tolerance).max(2);
    let direction = |ring: usize, position: usize| {
        let from_pole = PI * ring as f64 / down as f64;
        let around_pole = TAU * position as f64 / around as f64;
        let components = [
            from_pole.sin() * around_pole.cos(),
            from_pole.sin() * around_pole.sin(),
            from_pole.cos(),
        ];
        Dir::<3>::try_from(components).unwrap_or(Axis::<3>::z().direction)
    };

    // the poles are single points and every ring in between has one point per step around
    let mut directions = vec![direction(0, 0)];
    for ring in 1..down {
        directions.extend((0..around).map(|position| direction(ring, position)));
    }
    directions.push(direction(down, 0));
    let on_ring = |ring: usize, position: usize| 1 + (ring - 1) * around + position % around;
    let south_pole = directions.len() - 1;

    let mut triangles = vec![];
    for position in 0..around {
        triangles.push([0, on_ring(1, position), on_ring(1, position + 1)]);
        for ring in 1..down - 1 {
            let (upper, next_upper) = (on_ring(ring, position), on_ring(ring, position + 1));
            let (lower, next_lower) =
                (on_ring(ring + 1, position), on_ring(ring + 1, position + 1));
            triangles.push([upper, lower, next_lower]);
            triangles.push([upper, next_lower, next_upper]);
        }
        triangles.push([
            south_pole,
            on_ring(down - 1, position + 1),
            on_ring(down - 1, position),
        ]);
    }
    if face.flipped {
        // seen from inside a void, the triangles run the other way around
        for triangle in &mut triangles {
            triangle.swap(1, 2);
        }
    }

    FaceMesh {
        points: directions.iter().map(|d| center + *d * radius).collect(),
        normals: directions
            .iter()
            .map(|d| if face.flipped { d.reversed() } else { *d })
            .collect(),
        triangles,
    }
}

/// Return the number of straight lines an arc has to be divided into, so that the lines deviate
/// from the arc by at most `tolerance`.
fn step_count(radius: Length, sweep: Angle, tolerance: Length) -> usize {
    let relative_tolerance: f64 = (tolerance / radius).into();
    let largest_step = 2. * (1. - relative_tolerance.clamp(1e-8, 1.)).acos();
    let steps = (sweep.abs().get::<radian>() / largest_step).ceil() as usize;
    if sweep.abs() >= Angle::FULL_TURN {
        // fewer lines would not enclose an area
        steps.max(3)
    } else {
        steps.max(1)
    }
}

fn signed_area(polygon: &[Point<2>]) -> Area {
    (0..polygon.len()).fold(Area::new::<square_meter>(0.), |sum, position| {
        sum + polygon[position].cross(polygon[(position + 1) % polygon.len()]) / 2.
    })
}

/// Return true if a point is inside a polygon.
fn contains(polygon: &[Point<2>], point: Point<2>) -> bool {
    let crossings = (0..polygon.len())
        .filter(|position| {
            let (a, b) = (polygon[*position], polygon[(*position + 1) % polygon.len()]);
            if (a.y() > point.y()) == (b.y() > point.y()) {
                return false;
            }
            let share: f64 = ((point.y() - a.y()) / (b.y() - a.y())).into();
            point.x() < a.x() + (b.x() - a.x()) * share
        })
        .count();
    crossings % 2 == 1
}

#[cfg(test)]
mod tests {
    use core::f64::consts::PI;
    use std::collections::HashMap;

    use approx::assert_relative_eq;

    use super::*;
    use crate::{Axis, Edge, IntoAngle, IntoLength, Plane, backend::Area, dir, point};

    type Corner = [u64; 3];

    fn corners(mesh: &FaceMesh) -> impl Iterator<Item = [Point<3>; 3]> {
        mesh.triangles.iter().map(|t| t.map(|i| mesh.points[i]))
    }

    fn coordinates(point: Point<3>) -> [f64; 3] {
        [point.x().value, point.y().value, point.z().value]
    }

    /// Return true if every side of every triangle is used exactly once in each direction.
    fn is_watertight(meshes: &[FaceMesh]) -> bool {
        let mut sides: HashMap<(Corner, Corner), i32> = HashMap::new();
        for [a, b, c] in meshes.iter().flat_map(corners) {
            let [a, b, c] = [a, b, c].map(|p| coordinates(p).map(f64::to_bits));
            for side in [(a, b), (b, c), (c, a)] {
                *sides.entry(side).or_default() += 1;
            }
        }
        sides
            .iter()
            .all(|((from, to), count)| *count == 1 && sides.get(&(*to, *from)) == Some(&1))
    }

    fn enclosed_volume(meshes: &[FaceMesh]) -> f64 {
        meshes
            .iter()
            .flat_map(corners)
            .map(|triangle| {
                let [a, b, c] = triangle.map(coordinates);
                (a[0] * (b[1] * c[2] - b[2] * c[1])
                    + a[1] * (b[2] * c[0] - b[0] * c[2])
                    + a[2] * (b[0] * c[1] - b[1] * c[0]))
                    / 6.
            })
            .sum()
    }

    fn triangle_count(meshes: &[FaceMesh]) -> usize {
        meshes.iter().map(|mesh| mesh.triangles.len()).sum()
    }

    /// Assert that the normals of a mesh point to the same side as its triangles.
    fn assert_normals_match_triangles(meshes: &[FaceMesh]) {
        for mesh in meshes {
            assert_eq!(mesh.normals.len(), mesh.points.len());
            for triangle in &mesh.triangles {
                let [a, b, c] = triangle.map(|i| mesh.points[i]);
                let (ab, ac) = (coordinates(b - a), coordinates(c - a));
                let facing = [
                    ab[1] * ac[2] - ab[2] * ac[1],
                    ab[2] * ac[0] - ab[0] * ac[2],
                    ab[0] * ac[1] - ab[1] * ac[0],
                ];
                for corner in triangle {
                    let normal = mesh.normals[*corner].components();
                    let agreement: f64 = (0..3).map(|i| normal[i] * facing[i]).sum();
                    assert!(agreement > 0.);
                }
            }
        }
    }

    #[test]
    fn cuboid_has_two_triangles_per_face() {
        let cuboid = Solid::cuboid(point!(1.m(), 1.m(), 1.m()), 1.m(), 2.m(), 3.m()).unwrap();
        let meshes = cuboid.tessellate(1.mm());
        assert_eq!(meshes.len(), 6);
        assert!(meshes.iter().all(|mesh| mesh.triangles.len() == 2));
        assert!(is_watertight(&meshes));
        assert_relative_eq!(enclosed_volume(&meshes), 6.);
        assert_normals_match_triangles(&meshes);
    }

    #[test]
    fn cylinder_is_watertight_and_within_tolerance() {
        let cylinder = Solid::cylinder(1.m(), 2.m()).unwrap();
        let meshes = cylinder.tessellate(1.mm());
        assert_eq!(meshes.len(), 3);
        assert!(is_watertight(&meshes));
        let volume = enclosed_volume(&meshes);
        assert!(volume < 2. * PI);
        assert_relative_eq!(volume, 2. * PI, max_relative = 2e-3);
        assert_normals_match_triangles(&meshes);
    }

    #[test]
    fn sphere_is_watertight_and_within_tolerance() {
        let sphere = Solid::sphere(1.m()).unwrap();
        let meshes = sphere.tessellate(1.mm());
        assert!(is_watertight(&meshes));
        let volume = enclosed_volume(&meshes);
        assert!(volume < 4. / 3. * PI);
        assert_relative_eq!(volume, 4. / 3. * PI, max_relative = 4e-3);
        assert_normals_match_triangles(&meshes);
        for point in &meshes[0].points {
            assert_relative_eq!(point.distance_to(point!(0, 0, 0)).value, 1.);
        }
    }

    #[test]
    fn transformed_solids_stay_watertight() {
        let axis = Axis::<3>::new(point!(1.m(), 0.m(), 0.m()), dir!(1, 2, 3));
        let cylinder = Solid::cylinder(1.m(), 2.m())
            .unwrap()
            .translated(point!(3.m(), 4.m(), 5.m()))
            .rotated_around(axis, 40.deg())
            .scaled(point!(0, 0, 0), -1.);
        let meshes = cylinder.tessellate(1.mm());
        assert!(is_watertight(&meshes));
        assert_relative_eq!(enclosed_volume(&meshes), 2. * PI, max_relative = 2e-3);
        assert_normals_match_triangles(&meshes);
    }

    #[test]
    fn extrusion_with_arcs_and_hole() {
        let p = |x: f64, y: f64| point!(x.m(), y.m());
        let stadium = vec![
            Edge::Line(p(-1., -1.), p(1., -1.)),
            Edge::Arc(p(1., -1.), p(2., 0.), p(1., 1.)),
            Edge::Line(p(1., 1.), p(-1., 1.)),
            Edge::Arc(p(-1., 1.), p(-2., 0.), p(-1., -1.)),
        ];
        let hole = vec![
            Edge::Arc(p(-0.5, 0.), p(0., 0.5), p(0.5, 0.)),
            Edge::Arc(p(0.5, 0.), p(0., -0.5), p(-0.5, 0.)),
        ];
        let area = Area {
            boundary: stadium,
            holes: vec![hole],
        };
        let solid = Solid::extrusion(&[area], Plane::xz(), 2.m()).unwrap();
        let meshes = solid.tessellate(0.1.mm());
        assert!(is_watertight(&meshes));
        let exact = 2. * (4. + PI - PI / 4.);
        assert_relative_eq!(enclosed_volume(&meshes), exact, max_relative = 1e-3);
        assert_normals_match_triangles(&meshes);
    }

    #[test]
    fn smaller_tolerance_results_in_more_triangles() {
        let cylinder = Solid::cylinder(1.m(), 2.m()).unwrap();
        let coarse = triangle_count(&cylinder.tessellate(10.mm()));
        let fine = triangle_count(&cylinder.tessellate(1.mm()));
        assert!(fine > 2 * coarse);
    }

    #[test]
    fn tolerance_larger_than_the_solid() {
        let meshes = Solid::cylinder(1.m(), 2.m()).unwrap().tessellate(5.m());
        assert!(is_watertight(&meshes));
        assert!(enclosed_volume(&meshes) > 0.);
        let meshes = Solid::sphere(1.m()).unwrap().tessellate(5.m());
        assert!(is_watertight(&meshes));
        assert!(enclosed_volume(&meshes) > 0.);
    }
}
