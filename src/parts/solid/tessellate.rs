use std::collections::BTreeMap;

use uom::si::{angle::radian, area::square_meter, f64::Area};

use crate::{Angle, Axis, Dir, Length, Point, core::triangulate::triangulate};

use super::{Curve, EdgeUse, FaceId, Solid, SolidFace, chart::Chart};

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
        (0..self.faces.len())
            .map(|face| {
                self.face_mesh(FaceId(face), tolerance)
                    .unwrap_or(FaceMesh::empty())
            })
            .collect()
    }

    /// Return triangles for a single face that deviate from it by at most `tolerance`.
    ///
    /// The points along the edges of the face are the same as in the triangles of the faces
    /// next to it.
    pub(crate) fn face_mesh(&self, face: FaceId, tolerance: Length) -> Option<FaceMesh> {
        let face = self.faces.get(face.0)?;
        let chart = self.chart_of(face)?;
        Some(self.mesh_on_chart(face, &chart, tolerance))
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
            Curve::Ellipse { major, .. } => {
                step_count(major.norm(), self.edge_sweep(edge_use.edge), tolerance)
            }
            Curve::Crossing(crossing) => {
                let mut steps =
                    step_count(crossing.size(), self.edge_sweep(edge_use.edge), tolerance);
                // the curve bends more than its surfaces in places, so the steps are refined
                // until the middle of none of them is too far away from the curve
                let at = |step: f64, steps: usize| {
                    self.point_on_edge(edge_use.edge, step / steps as f64)
                };
                let deviates = |steps: usize| {
                    (0..steps).any(|step| {
                        let (start, end) = (at(step as f64, steps), at(step as f64 + 1., steps));
                        let on_line = start + (end - start) * 0.5;
                        at(step as f64 + 0.5, steps).distance_to(on_line) > tolerance
                    })
                };
                while steps < 4096 && deviates(steps) {
                    steps *= 2;
                }
                steps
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

    /// Mesh a face by dividing its area on the chart of its surface into triangles.
    fn mesh_on_chart(&self, face: &SolidFace, chart: &Chart, tolerance: Length) -> FaceMesh {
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
                let flat = points.iter().map(|point| chart.flatten(*point)).collect();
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

            let mut patch = Patch {
                points: points
                    .iter()
                    .chain(own_holes.iter().flat_map(|(points, _)| points))
                    .copied()
                    .collect(),
                flat: flat
                    .iter()
                    .chain(flat_holes.iter().flatten())
                    .copied()
                    .collect(),
                triangles: triangulate(flat, &flat_holes),
            };
            match *chart {
                Chart::Plane(_) => {}
                Chart::Cylinder { radius, .. } | Chart::Sphere { radius, .. } => {
                    patch.follow_surface(chart, tolerance.min(radius * COARSEST));
                }
            }

            let first_point = mesh.points.len();
            mesh.points.extend(patch.points);
            mesh.triangles.extend(
                patch
                    .triangles
                    .iter()
                    .map(|triangle| triangle.map(|corner| first_point + corner)),
            );
        }
        mesh.normals = mesh
            .points
            .iter()
            .map(|point| chart.outward_at(*point).unwrap_or(Axis::<3>::z().direction))
            .collect();
        mesh
    }
}

/// The largest deviation of triangles from a curved surface relative to its radius.
///
/// Coarser triangles would no longer enclose a volume, like two lines for a full circle.
const COARSEST: f64 = 0.25;

/// Triangles between points on a curved surface, which are also known by their coordinates on
/// a chart of the surface.
struct Patch {
    points: Vec<Point<3>>,
    flat: Vec<Point<2>>,
    triangles: Vec<[usize; 3]>,
}
impl Patch {
    /// Add points and rearrange triangles until they deviate from the surface by at most
    /// `tolerance`.
    ///
    /// The points on the boundary stay the ones that are shared with the neighboring faces.
    fn follow_surface(&mut self, chart: &Chart, tolerance: Length) {
        self.improve();
        // the number of rounds and triangles is limited in case the chart does not fit the face
        for _ in 0..24 {
            let mut any_divided = false;
            for index in 0..self.triangles.len().min(200_000) {
                let [a, b, c] = self.triangles[index];
                let flat_middle = (self.flat[a] + self.flat[b] + self.flat[c]) * (1. / 3.);
                let on_surface = chart.lift(flat_middle);
                let on_triangle = (self.points[a] + self.points[b] + self.points[c]) * (1. / 3.);
                if on_surface.distance_to(on_triangle) <= tolerance {
                    continue;
                }
                let middle = self.points.len();
                self.points.push(on_surface);
                self.flat.push(flat_middle);
                self.triangles[index] = [a, b, middle];
                self.triangles.push([b, c, middle]);
                self.triangles.push([c, a, middle]);
                any_divided = true;
            }
            if !any_divided {
                break;
            }
            self.improve();
        }
    }

    /// Swap the side between two triangles for the other diagonal of the area they cover,
    /// wherever this results in triangles that are less narrow.
    ///
    /// A side is swapped if the circle through the corners of one of its triangles contains
    /// the far corner of the other. Circles on a chart are circles on its surface, so this
    /// improves the triangles on the surface as well.
    fn improve(&mut self) {
        for _ in 0..1000 {
            let mut users: BTreeMap<(usize, usize), Vec<usize>> = BTreeMap::new();
            for (index, [a, b, c]) in self.triangles.iter().enumerate() {
                for (from, to) in [(a, b), (b, c), (c, a)] {
                    users
                        .entry((*from.min(to), *from.max(to)))
                        .or_default()
                        .push(index);
                }
            }

            let mut is_changed = vec![false; self.triangles.len()];
            let mut any_changed = false;
            for ((low, high), triangles) in users {
                let [first, second] = triangles[..] else {
                    continue;
                };
                if is_changed[first] || is_changed[second] {
                    continue;
                }
                let far_corner = |index: usize| {
                    self.triangles[index]
                        .into_iter()
                        .find(|corner| *corner != low && *corner != high)
                };
                let (Some(near), Some(far)) = (far_corner(first), far_corner(second)) else {
                    continue;
                };
                // the side runs from `from` to `to` in the first triangle
                let position = self.triangles[first].iter().position(|c| *c == low);
                let follows = position.map(|p| self.triangles[first][(p + 1) % 3] == high);
                let (from, to) = match follows {
                    Some(true) => (low, high),
                    _ => (high, low),
                };
                let stays_valid = self.turn(from, far, near) > 0. && self.turn(far, to, near) > 0.;
                if stays_valid && self.is_in_circle([from, to, near], far) {
                    self.triangles[first] = [from, far, near];
                    self.triangles[second] = [far, to, near];
                    is_changed[first] = true;
                    is_changed[second] = true;
                    any_changed = true;
                }
            }
            if !any_changed {
                break;
            }
        }
    }

    /// Return twice the area of a triangle on the chart relative to the square of its longest
    /// side, which is positive if its corners run counter-clockwise.
    fn turn(&self, a: usize, b: usize, c: usize) -> f64 {
        let (ab, ac) = (self.flat[b] - self.flat[a], self.flat[c] - self.flat[a]);
        let longest = ab.dot(ab).max(ac.dot(ac));
        let turn: f64 = (ab.cross(ac) / longest).into();
        if turn.abs() < 1e-12 { 0. } else { turn }
    }

    /// Return true if a point lies clearly inside the circle through the corners of a
    /// counter-clockwise triangle on the chart.
    fn is_in_circle(&self, triangle: [usize; 3], point: usize) -> bool {
        let [a, b, c] = triangle.map(|corner| {
            let offset = self.flat[corner] - self.flat[point];
            [offset.x().value, offset.y().value]
        });
        let square = |p: [f64; 2]| p[0] * p[0] + p[1] * p[1];
        let determinant = (a[0] * b[1] - b[0] * a[1]) * square(c)
            + (b[0] * c[1] - c[0] * b[1]) * square(a)
            + (c[0] * a[1] - a[0] * c[1]) * square(b);
        let scale = square(a).max(square(b)).max(square(c));
        determinant > 1e-9 * scale * scale
    }
}

/// Return the number of straight lines an arc has to be divided into, so that the lines deviate
/// from the arc by at most `tolerance`.
fn step_count(radius: Length, sweep: Angle, tolerance: Length) -> usize {
    let relative_tolerance: f64 = (tolerance / radius).into();
    let largest_step = 2. * (1. - relative_tolerance.clamp(1e-8, COARSEST)).acos();
    let steps = (sweep.abs().get::<radian>() / largest_step).ceil() as usize;
    steps.max(1)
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

    use super::super::measure::tests::dome;
    use super::*;
    use crate::{Axis, Edge, IntoAngle, IntoLength, Plane, dir, point, sketches::Area};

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
        assert_eq!(meshes.len(), 4);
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
            assert_relative_eq!(
                point.distance_to(point!(0, 0, 0)).value,
                1.,
                max_relative = 1e-12
            );
        }
    }

    #[test]
    fn half_a_sphere_is_watertight_and_within_tolerance() {
        let dome = dome(2.).translated(point!(1.m(), 2.m(), 3.m()));
        let meshes = dome.tessellate(0.001.m());
        assert!(is_watertight(&meshes));
        assert_normals_match_triangles(&meshes);
        let exact = 2. / 3. * PI * 8.;
        assert_relative_eq!(enclosed_volume(&meshes), exact, max_relative = 2e-3);
        assert!(enclosed_volume(&meshes) < exact);
        for point in &meshes[0].points {
            let distance = point.distance_to(point!(1.m(), 2.m(), 3.m()));
            assert_relative_eq!(distance.value, 2., max_relative = 1e-12);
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
    fn slanted_rod_is_watertight() {
        let rod = super::super::measure::tests::slanted_rod(1., 1., 3.);
        let meshes = rod.tessellate(1.mm());
        assert!(is_watertight(&meshes));
        assert_normals_match_triangles(&meshes);
        assert_relative_eq!(enclosed_volume(&meshes), 2. * PI, max_relative = 5e-3);
    }

    #[test]
    fn combined_solids_stay_watertight() {
        let block = Solid::cuboid(point!(-1.m(), -1.m(), -1.m()), 2.m(), 2.m(), 2.m()).unwrap();
        let sphere = Solid::sphere(1.m()).unwrap();
        let corner = Solid::cuboid(point!(0, 0, 0), 2.m(), 2.m(), 2.m()).unwrap();
        let beside = sphere.translated(point!(1.m(), 0.m(), 0.m()));
        let cases = [
            block.subtract(&Solid::cylinder(0.5.m(), 4.m()).unwrap()),
            block.add(&Solid::cylinder(0.5.m(), 4.m()).unwrap()),
            sphere.intersect(&corner),
            sphere.subtract(&corner),
            sphere.add(&beside),
            sphere.intersect(&beside),
            block.subtract(&Solid::sphere(0.5.m()).unwrap()),
        ];
        for case in cases {
            let solid = case.unwrap().unwrap();
            let meshes = solid.tessellate(5.mm());
            assert!(is_watertight(&meshes));
            assert_normals_match_triangles(&meshes);
            let exact = solid.volume().get::<uom::si::volume::cubic_meter>();
            assert_relative_eq!(enclosed_volume(&meshes), exact, max_relative = 2e-2);
        }
    }

    #[test]
    fn solids_with_crossings_stay_watertight() {
        let upright = Solid::cylinder(1.m(), 4.m()).unwrap();
        let lying = |radius: f64, x: f64| {
            Solid::cylinder(radius.m(), 4.m())
                .unwrap()
                .rotated_around(Axis::<3>::x(), 90.deg())
                .translated(point!(x.m(), 0.m(), 0.m()))
        };
        let ball = |radius: f64, x: f64| {
            Solid::sphere(radius.m())
                .unwrap()
                .translated(point!(x.m(), 0.m(), 0.m()))
        };
        let cases = [
            upright.subtract(&lying(0.5, 0.)),
            upright.intersect(&lying(0.5, 0.25)),
            upright.add(&lying(1., 0.5)),
            upright.subtract(&lying(1., 1.5)),
            upright.subtract(&ball(1., 1.)),
            upright.add(&ball(1.5, 2.)),
            ball(2., 0.5).subtract(&upright),
            ball(2., 0.5).intersect(&upright),
        ];
        for case in cases {
            let solid = case.unwrap().unwrap();
            let meshes = solid.tessellate(5.mm());
            assert!(is_watertight(&meshes));
            assert_normals_match_triangles(&meshes);
            let exact = solid.volume().get::<uom::si::volume::cubic_meter>();
            assert_relative_eq!(enclosed_volume(&meshes), exact, max_relative = 2e-2);
        }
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
