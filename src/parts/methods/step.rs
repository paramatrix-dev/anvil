use std::path::Path;

use crate::{Error, Part, Point};

impl Part {
    /// Write the `Part` to a file in the STEP format.
    pub fn write_step(&self, path: impl AsRef<Path>) -> Result<(), Error> {
        match &self.inner {
            Some(inner) => {
                let in_millimeters = inner.scale(Point::<3>::origin(), 1000.);
                if in_millimeters.write_step(path.as_ref()) {
                    Ok(())
                } else {
                    Err(Error::StepWrite(path.as_ref().to_path_buf()))
                }
            }
            None => Err(Error::EmptyPart),
        }
    }
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use approx::assert_relative_eq;
    use tempdir::TempDir;

    use crate::{Cube, Cuboid, Cylinder, Error, IntoLength, Part, point};

    fn step_content(part: &Part) -> String {
        let dir = TempDir::new("anvil").unwrap();
        let path = dir.path().join("part.step");
        part.write_step(&path).unwrap();
        std::fs::read_to_string(path).unwrap()
    }

    #[test]
    fn file_structure() {
        let content = step_content(&Cube::from_size(2.m()));
        assert!(content.starts_with("ISO-10303-21;"));
        assert!(content.trim_end().ends_with("END-ISO-10303-21;"));
        assert!(content.contains("MANIFOLD_SOLID_BREP"));
        // ADVANCED_FACE is a specialization of FACE_SURFACE and kernels may write either
        let face_count =
            content.matches("ADVANCED_FACE").count() + content.matches("FACE_SURFACE").count();
        assert_eq!(face_count, 6);
        assert_eq!(content.matches("VERTEX_POINT").count(), 8);
    }

    /// Return the smallest and largest coordinate of all 3D points in a STEP file.
    fn coordinate_range(content: &str) -> (f64, f64) {
        content
            .lines()
            .filter(|line| line.contains("CARTESIAN_POINT"))
            .filter_map(|line| line.split_once("(").map(|(_, arguments)| arguments))
            .filter_map(|arguments| arguments.split_once("(").map(|(_, rest)| rest))
            .filter_map(|rest| rest.split(')').next())
            .map(|coordinates| coordinates.split(',').collect::<Vec<_>>())
            .filter(|coordinates| coordinates.len() == 3) // skip 2D parameter-space points
            .flatten()
            .map(|coordinate| coordinate.trim().parse::<f64>().unwrap())
            .fold((f64::INFINITY, f64::NEG_INFINITY), |(min, max), c| {
                (min.min(c), max.max(c))
            })
    }

    #[test]
    fn coordinates_are_in_millimeters() {
        let content = step_content(&Cube::from_size(2.m()));
        let (min, max) = coordinate_range(&content);
        assert!(content.contains(".MILLI.,.METRE."));
        assert_relative_eq!(min, -1000.);
        assert_relative_eq!(max, 1000.);
    }

    #[test]
    fn part_not_centered_at_origin_keeps_its_position() {
        let cuboid = Cuboid::from_corners(point!(0, 0, 0), point!(2.m(), 2.m(), 2.m()));
        let (min, max) = coordinate_range(&step_content(&cuboid));
        assert_relative_eq!(min, 0.);
        assert_relative_eq!(max, 2000.);
    }

    #[test]
    fn curved_part() {
        let part = Cube::from_size(2.m())
            .subtract(&Cylinder::from_radius(0.5.m(), 4.m()))
            .unwrap();
        let content = step_content(&part);
        assert_eq!(content.matches("ADVANCED_FACE").count(), 7);
        assert!(content.contains("CYLINDRICAL_SURFACE"));
    }

    #[test]
    fn empty() {
        assert_eq!(
            Part::empty().write_step("unused.step"),
            Err(Error::EmptyPart)
        );
    }

    #[test]
    fn directory_does_not_exist() {
        let path = PathBuf::from("/nonexistent-dir/part.step");
        assert_eq!(
            Cube::from_size(1.m()).write_step(&path),
            Err(Error::StepWrite(path))
        );
    }
}
