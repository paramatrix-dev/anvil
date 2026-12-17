use std::fmt::Write;

use uom::si::length::meter;

use crate::{Dir, Length, Point};

use super::Solid;

impl Solid {
    /// Return the content of an ASCII STL file in meters, whose triangles deviate from this
    /// `Solid` by at most `tolerance`.
    pub(crate) fn stl(&self, tolerance: Length) -> String {
        let mut stl = String::from("solid \n");
        for mesh in self.tessellate(tolerance) {
            for triangle in &mesh.triangles {
                let corners = triangle.map(|corner| mesh.points[corner]);
                let Some([x, y, z]) = facing(corners).map(|normal| normal.components()) else {
                    continue;
                };
                // writing to a string can not fail
                let _ = writeln!(stl, " facet normal {} {} {}", x + 0., y + 0., z + 0.);
                stl.push_str("   outer loop\n");
                for corner in corners {
                    let [x, y, z] = [corner.x(), corner.y(), corner.z()].map(|c| c.get::<meter>());
                    let _ = writeln!(stl, "     vertex {x} {y} {z}");
                }
                stl.push_str("   endloop\n endfacet\n");
            }
        }
        stl.push_str("endsolid \n");
        stl
    }
}

/// Return the direction a counter-clockwise triangle faces or `None` if it has no area.
fn facing([a, b, c]: [Point<3>; 3]) -> Option<Dir<3>> {
    let (ab, ac) = (b - a, c - a);
    let cross = [
        ab.y() * ac.z() - ab.z() * ac.y(),
        ab.z() * ac.x() - ab.x() * ac.z(),
        ab.x() * ac.y() - ab.y() * ac.x(),
    ];
    Dir::<3>::try_from(cross.map(|component| component.value)).ok()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{IntoLength, point};

    fn cuboid_stl() -> String {
        Solid::cuboid(point!(0, 0, 0), 1.m(), 2.m(), 3.m())
            .unwrap()
            .stl(1.mm())
    }

    #[test]
    fn starts_and_ends_like_an_ascii_stl_file() {
        let stl = cuboid_stl();
        assert!(stl.starts_with("solid \n"));
        assert!(stl.ends_with("endsolid \n"));
    }

    #[test]
    fn contains_one_facet_per_triangle() {
        let stl = cuboid_stl();
        assert_eq!(stl.matches("facet normal").count(), 12);
        assert_eq!(stl.matches("outer loop").count(), 12);
        assert_eq!(stl.matches("endloop").count(), 12);
        assert_eq!(stl.matches("endfacet").count(), 12);
        assert_eq!(stl.matches("vertex").count(), 36);
    }

    #[test]
    fn coordinates_are_in_meters() {
        let stl = cuboid_stl();
        let coordinates: Vec<f64> = stl
            .lines()
            .filter_map(|line| line.trim().strip_prefix("vertex"))
            .flat_map(|vertex| vertex.split_whitespace())
            .map(|coordinate| coordinate.parse().unwrap())
            .collect();
        let largest = coordinates
            .iter()
            .copied()
            .fold(f64::NEG_INFINITY, f64::max);
        let smallest = coordinates.iter().copied().fold(f64::INFINITY, f64::min);
        assert_eq!((smallest, largest), (0., 3.));
    }

    #[test]
    fn facet_normals_point_out_of_the_solid() {
        let stl = cuboid_stl();
        assert_eq!(stl.matches("facet normal 0 0 1\n").count(), 2);
        assert_eq!(stl.matches("facet normal 0 0 -1\n").count(), 2);
        assert_eq!(stl.matches("facet normal 1 0 0\n").count(), 2);
        assert_eq!(stl.matches("facet normal -1 0 0\n").count(), 2);
        assert_eq!(stl.matches("facet normal 0 1 0\n").count(), 2);
        assert_eq!(stl.matches("facet normal 0 -1 0\n").count(), 2);
    }
}
