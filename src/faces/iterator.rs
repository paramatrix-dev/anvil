use opencascade_sys::ffi;

use crate::Part;

use super::face::Face;

/// Iterator over the `Face`s of a `Part`.
///
/// ```rust
/// use anvil::{Cube, Face, FaceIterator, IntoLength};
///
/// let face_iterator: FaceIterator = Cube::from_size(1.m()).faces();
/// for face in face_iterator {
///     // ...
/// }
/// ```
pub struct FaceIterator(std::vec::IntoIter<Face>);

impl Iterator for FaceIterator {
    type Item = Face;

    fn next(&mut self) -> Option<Self::Item> {
        self.0.next()
    }

    fn size_hint(&self) -> (usize, Option<usize>) {
        self.0.size_hint()
    }
}
impl ExactSizeIterator for FaceIterator {}
impl FaceIterator {
    /// Return `true` if this `FaceIterator` has a length of 0.
    pub fn is_empty(self) -> bool {
        self.len() == 0
    }
}
impl From<&Part> for FaceIterator {
    fn from(value: &Part) -> Self {
        let mut faces = vec![];
        if let Some(inner) = &value.inner {
            let mut explorer =
                ffi::TopExp_Explorer_ctor(inner.as_occt(), ffi::TopAbs_ShapeEnum::TopAbs_FACE);
            while explorer.More() {
                faces.push(Face::from_occt(ffi::TopoDS_cast_to_face(
                    explorer.Current(),
                )));
                explorer.pin_mut().Next();
            }
        }
        Self(faces.into_iter())
    }
}

#[cfg(test)]
mod tests {
    use core::f64::consts::PI;

    use approx::assert_relative_eq;

    use super::*;
    use crate::{Cylinder, IntoLength, RenderMesh};

    #[test]
    fn len_matches_iterated_faces() {
        let cylinder = Cylinder::from_radius(1.m(), 2.m());
        assert_eq!(cylinder.faces().len(), 3);
        assert_eq!(cylinder.faces().count(), 3);
    }

    #[test]
    fn faces_cover_whole_surface() {
        let cylinder = Cylinder::from_radius(1.m(), 2.m());
        let total_area: f64 = cylinder
            .faces()
            .map(|face| RenderMesh::try_from((face, 1.mm())).unwrap().area())
            .sum();
        assert_relative_eq!(total_area, 6. * PI, max_relative = 1e-2);
    }

    #[test]
    fn len_is_number_of_remaining_faces() {
        let mut faces = Cylinder::from_radius(1.m(), 2.m()).faces();
        faces.next();
        assert_eq!(faces.len(), 2);
    }

    #[test]
    fn empty() {
        assert!(Part::empty().faces().is_empty())
    }
}
