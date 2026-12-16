use cxx::UniquePtr;
use opencascade_sys::ffi;
use uom::si::length::meter;

use crate::{Dir, Error, IntoLength, Length, Point, RenderMesh};

use super::solid::deep_copy;

/// A single bounded surface in 3D space.
pub(crate) struct Surface(UniquePtr<ffi::TopoDS_Face>);
impl Surface {
    pub(super) fn from_occt(face: &ffi::TopoDS_Face) -> Self {
        Self(ffi::TopoDS_Face_to_owned(face))
    }

    /// Return the surfaces contained in an OpenCascade shape.
    pub(super) fn all_in(shape: &ffi::TopoDS_Shape) -> Vec<Self> {
        let mut surfaces = vec![];
        let mut explorer = ffi::TopExp_Explorer_ctor(shape, ffi::TopAbs_ShapeEnum::TopAbs_FACE);
        while explorer.More() {
            surfaces.push(Self::from_occt(ffi::TopoDS_cast_to_face(
                explorer.Current(),
            )));
            explorer.pin_mut().Next();
        }
        surfaces
    }

    /// Return a triangular mesh of this `Surface` that deviates from it by at most `tolerance`.
    pub(crate) fn mesh(&self, tolerance: Length) -> Result<RenderMesh, Error> {
        // meshing a copy keeps the result independent of earlier meshes of the same face
        let face_copy = deep_copy(ffi::cast_face_to_shape(&self.0));
        let mesh = ffi::BRepMesh_IncrementalMesh_ctor(&face_copy, tolerance.get::<meter>());
        let face = ffi::TopoDS_cast_to_face(mesh.as_ref().unwrap().Shape());
        let mut location = ffi::TopLoc_Location_ctor();

        let triangulation_handle = ffi::BRep_Tool_Triangulation(face, location.pin_mut());
        let transformation = ffi::TopLoc_Location_Transformation(&location);

        if let Ok(triangulation) = ffi::HandlePoly_Triangulation_Get(&triangulation_handle) {
            let mut points = vec![];
            let mut indices = vec![];
            let mut normals = vec![];
            let mut uvs = vec![];

            let orientation = face.Orientation();
            let face_point_count = triangulation.NbNodes();
            ffi::compute_normals(face, &triangulation_handle);

            for node_index in 1..=face_point_count {
                let mut point = ffi::Poly_Triangulation_Node(triangulation, node_index);
                point.pin_mut().Transform(&transformation);
                points.push(Point::<3>::new([
                    point.X().m(),
                    point.Y().m(),
                    point.Z().m(),
                ]));

                let uv = ffi::Poly_Triangulation_UV(triangulation, node_index);
                uvs.push([uv.X(), uv.Y()]);

                let mut normal = ffi::Poly_Triangulation_Normal(triangulation, node_index);
                normal.pin_mut().Transform(&transformation);
                let m = if orientation == ffi::TopAbs_Orientation::TopAbs_REVERSED {
                    -1.
                } else {
                    1.
                };
                normals.push(
                    Dir::try_from([normal.X() * m, normal.Y() * m, normal.Z() * m])
                        .expect("normals should not be zero"),
                );
            }

            let mut u_min = f64::INFINITY;
            let mut v_min = f64::INFINITY;
            let mut u_max = f64::NEG_INFINITY;
            let mut v_max = f64::NEG_INFINITY;

            for &[u, v] in &uvs {
                u_min = u_min.min(u);
                v_min = v_min.min(v);
                u_max = u_max.max(u);
                v_max = v_max.max(v);
            }

            for [u, v] in &mut uvs {
                *u = (*u - u_min) / (u_max - u_min);
                *v = (*v - v_min) / (v_max - v_min);

                if orientation == ffi::TopAbs_Orientation::TopAbs_REVERSED {
                    *u = 1.0 - *u;
                }
            }

            for triangle_index in 1..=triangulation.NbTriangles() {
                let triangle = triangulation.Triangle(triangle_index);
                let mut node_ids = [triangle.Value(1), triangle.Value(2), triangle.Value(3)]
                    .map(|id| id as usize - 1);

                if orientation == ffi::TopAbs_Orientation::TopAbs_REVERSED {
                    node_ids.swap(1, 2);
                }
                indices.push(node_ids);
            }

            Ok(RenderMesh::new(points, indices, normals, uvs))
        } else {
            Err(Error::Triangulation)
        }
    }
}

impl Clone for Surface {
    fn clone(&self) -> Self {
        Self::from_occt(&self.0)
    }
}
