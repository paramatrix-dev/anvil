use cxx::UniquePtr;
use opencascade_sys::ffi;

/// A 3D object in space.
pub struct Part {
    pub(crate) inner: Option<UniquePtr<ffi::TopoDS_Shape>>,
}
impl Part {
    /// Construct a `Part` from an OpenCascade shape.
    ///
    /// Shapes that do not contain a solid, like the result of subtracting a part from itself,
    /// result in an empty `Part`.
    pub(crate) fn from_occt(part: &ffi::TopoDS_Shape) -> Self {
        let has_solid = ffi::TopExp_Explorer_ctor(part, ffi::TopAbs_ShapeEnum::TopAbs_SOLID).More();
        if !has_solid {
            return Self { inner: None };
        }
        let inner = ffi::TopoDS_Shape_to_owned(part);
        Self { inner: Some(inner) }
    }

    /// Return a copy of the OpenCascade shape that shares no data with this `Part`.
    ///
    /// Meshing stores the triangulation inside the shape, so shapes should be copied before they
    /// are meshed to keep the result independent of earlier meshing operations.
    pub(crate) fn occt_deep_copy(&self) -> Option<UniquePtr<ffi::TopoDS_Shape>> {
        self.inner.as_ref().map(|inner| deep_copy(inner))
    }
}

/// Return a copy of an OpenCascade shape that shares no data with the original.
pub(crate) fn deep_copy(shape: &ffi::TopoDS_Shape) -> UniquePtr<ffi::TopoDS_Shape> {
    let identity = ffi::new_transform();
    let mut operation = ffi::BRepBuilderAPI_Transform_ctor(shape, &identity, true);
    ffi::TopoDS_Shape_to_owned(operation.pin_mut().Shape())
}
