use std::{path::Path, sync::Mutex};

use opencascade_sys::ffi;

use crate::{Error, Part};

/// The STEP writer of OpenCascade shares global state, so only one thread may use it at a time.
static STEP_WRITER_LOCK: Mutex<()> = Mutex::new(());

impl Part {
    /// Write the `Part` to a file in the STEP format.
    pub fn write_step(&self, path: impl AsRef<Path>) -> Result<(), Error> {
        match &self.scale(1000.).inner {
            Some(inner) => {
                let _guard = STEP_WRITER_LOCK
                    .lock()
                    .unwrap_or_else(|poisoned| poisoned.into_inner());
                let mut writer = ffi::STEPControl_Writer_ctor();
                let status = ffi::transfer_shape(writer.pin_mut(), inner);
                if status != ffi::IFSelect_ReturnStatus::IFSelect_RetDone {
                    return Err(Error::StepWrite(path.as_ref().to_path_buf()));
                }
                let status = ffi::write_step(
                    writer.pin_mut(),
                    path.as_ref().to_string_lossy().to_string(),
                );
                if status != ffi::IFSelect_ReturnStatus::IFSelect_RetDone {
                    return Err(Error::StepWrite(path.as_ref().to_path_buf()));
                }
            }
            None => return Err(Error::EmptyPart),
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use approx::assert_relative_eq;
    use tempdir::TempDir;

    use crate::{Cube, Cylinder, Error, IntoLength, Part};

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
        assert_eq!(content.matches("ADVANCED_FACE").count(), 6);
        assert_eq!(content.matches("VERTEX_POINT").count(), 8);
    }

    #[test]
    fn coordinates_are_in_millimeters() {
        let content = step_content(&Cube::from_size(2.m()));
        let largest_coordinate = content
            .lines()
            .filter(|line| line.contains("CARTESIAN_POINT"))
            .filter_map(|line| line.split("',(").nth(1))
            .filter_map(|rest| rest.split(')').next())
            .map(|coordinates| coordinates.split(',').collect::<Vec<_>>())
            .filter(|coordinates| coordinates.len() == 3) // skip 2D parameter-space points
            .flatten()
            .map(|coordinate| coordinate.trim().parse::<f64>().unwrap().abs())
            .fold(0., f64::max);
        assert!(content.contains(".MILLI.,.METRE."));
        assert_relative_eq!(largest_coordinate, 1000.);
    }

    #[test]
    fn curved_part() {
        let part = Cube::from_size(2.m()).subtract(&Cylinder::from_radius(0.5.m(), 4.m()));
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
