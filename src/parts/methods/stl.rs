use std::{
    fs,
    io::{self, BufRead},
    path::Path,
};

use opencascade_sys::ffi;
use tempfile::NamedTempFile;

use crate::{Error, Part};

impl Part {
    /// Write the `Part` to a file in the STL format.
    pub fn write_stl(&self, path: impl AsRef<Path>) -> Result<(), Error> {
        self.write_stl_with_tolerance(path, 0.0001)
    }

    /// Write the `Part` to a file in the STL format with a specified tolerance.
    ///
    /// Smaller tolerances lead to higher precision in rounded shapes, but also larger file size.
    pub fn write_stl_with_tolerance(
        &self,
        path: impl AsRef<Path>,
        tolerance: f64,
    ) -> Result<(), Error> {
        match self.occt_deep_copy() {
            Some(shape) => {
                let mut writer = ffi::StlAPI_Writer_ctor();
                let mesh = ffi::BRepMesh_IncrementalMesh_ctor(&shape, tolerance);
                let success = ffi::write_stl(
                    writer.pin_mut(),
                    mesh.Shape(),
                    path.as_ref().to_string_lossy().to_string(),
                );
                if success {
                    Ok(())
                } else {
                    Err(Error::StlWrite(path.as_ref().to_path_buf()))
                }
            }
            None => Err(Error::EmptyPart),
        }
    }
    /// Return the STL lines that describe this `Part`.
    pub fn stl(&self) -> Result<Vec<String>, Error> {
        match &self.inner {
            Some(_) => {
                let temp_file = NamedTempFile::new().expect("could not create tempfile");
                let path = temp_file.path();

                self.write_stl(path)?;

                let file = fs::File::open(path).map_err(|_| Error::StlWrite(path.into()))?;
                let lines = io::BufReader::new(file)
                    .lines()
                    .collect::<Result<Vec<_>, _>>()
                    .map_err(|_| Error::StlWrite(path.into()))?;

                Ok(lines)
            }
            None => Err(Error::EmptyPart),
        }
    }
}

#[cfg(test)]
mod tests {
    use core::f64::consts::PI;
    use std::collections::HashMap;
    use std::path::PathBuf;

    use approx::assert_relative_eq;
    use tempdir::TempDir;
    use uom::si::volume::cubic_meter;

    use crate::{Cube, Cylinder, Error, IntoLength, Part, Sphere};

    type Triangle = [[f64; 3]; 3];

    fn triangles(part: &Part) -> Vec<Triangle> {
        let vertices: Vec<[f64; 3]> = part
            .stl()
            .unwrap()
            .iter()
            .filter_map(|line| line.trim().strip_prefix("vertex"))
            .map(|coordinates| {
                let mut values = coordinates
                    .split_whitespace()
                    .map(|value| value.parse().unwrap());
                [(); 3].map(|_| values.next().unwrap())
            })
            .collect();
        assert_eq!(vertices.len() % 3, 0);
        vertices
            .chunks(3)
            .map(|chunk| [chunk[0], chunk[1], chunk[2]])
            .collect()
    }

    /// Return the volume enclosed by the triangles, which is positive if they are wound outwards.
    fn enclosed_volume(triangles: &[Triangle]) -> f64 {
        triangles
            .iter()
            .map(|[a, b, c]| {
                (a[0] * (b[1] * c[2] - b[2] * c[1]) - a[1] * (b[0] * c[2] - b[2] * c[0])
                    + a[2] * (b[0] * c[1] - b[1] * c[0]))
                    / 6.
            })
            .sum()
    }

    /// Assert that every triangle edge is matched by exactly one edge in the opposite direction.
    fn assert_watertight(triangles: &[Triangle]) {
        let key = |point: [f64; 3]| point.map(|c| (c * 1e9).round() as i64);
        let mut edges: HashMap<([i64; 3], [i64; 3]), usize> = HashMap::new();
        for triangle in triangles {
            for i in 0..3 {
                let edge = (key(triangle[i]), key(triangle[(i + 1) % 3]));
                *edges.entry(edge).or_default() += 1;
            }
        }
        for ((start, end), count) in &edges {
            assert_eq!(*count, 1);
            assert_eq!(edges.get(&(*end, *start)), Some(&1));
        }
    }

    #[test]
    fn cube_is_watertight_and_in_meters() {
        let triangles = triangles(&Cube::from_size(2.m()));
        assert_eq!(triangles.len(), 12);
        assert_watertight(&triangles);
        assert_relative_eq!(enclosed_volume(&triangles), 8., max_relative = 1e-9);
    }

    #[test]
    fn part_with_hole_is_watertight() {
        let part = Cube::from_size(2.m()).subtract(&Cylinder::from_radius(0.5.m(), 4.m()));
        let triangles = triangles(&part);
        assert_watertight(&triangles);
        assert_relative_eq!(
            enclosed_volume(&triangles),
            part.volume().get::<cubic_meter>(),
            max_relative = 1e-2
        );
    }

    #[test]
    fn sphere_encloses_its_volume() {
        let triangles = triangles(&Sphere::from_radius(1.m()));
        assert_relative_eq!(
            enclosed_volume(&triangles),
            4. / 3. * PI,
            max_relative = 1e-2
        );
    }

    #[test]
    fn smaller_tolerance_gives_more_triangles() {
        let dir = TempDir::new("anvil").unwrap();
        let triangle_count = |tolerance: f64| {
            let path = dir.path().join(format!("{tolerance}.stl"));
            Sphere::from_radius(1.m())
                .write_stl_with_tolerance(&path, tolerance)
                .unwrap();
            std::fs::read_to_string(path)
                .unwrap()
                .matches("facet normal")
                .count()
        };
        assert!(triangle_count(0.001) > triangle_count(0.1));
    }

    #[test]
    fn file_structure() {
        let lines = Cube::from_size(1.m()).stl().unwrap();
        assert!(lines.first().unwrap().starts_with("solid"));
        assert!(lines.last().unwrap().starts_with("endsolid"));
    }

    #[test]
    fn empty() {
        assert_eq!(Part::empty().stl(), Err(Error::EmptyPart));
        assert_eq!(Part::empty().write_stl("unused.stl"), Err(Error::EmptyPart));
    }

    #[test]
    fn directory_does_not_exist() {
        let path = PathBuf::from("/nonexistent-dir/part.stl");
        assert_eq!(
            Cube::from_size(1.m()).write_stl(&path),
            Err(Error::StlWrite(path))
        );
    }
    #[test]
    fn tolerance_does_not_depend_on_earlier_exports() {
        let dir = TempDir::new("anvil").unwrap();
        let sphere = Sphere::from_radius(1.m());
        let triangle_count = |tolerance: f64| {
            let path = dir.path().join(format!("{tolerance}.stl"));
            sphere.write_stl_with_tolerance(&path, tolerance).unwrap();
            std::fs::read_to_string(path)
                .unwrap()
                .matches("facet normal")
                .count()
        };
        let fine_count = triangle_count(0.001);
        let coarse_count = triangle_count(0.1);
        assert!(fine_count > coarse_count);
    }
}
