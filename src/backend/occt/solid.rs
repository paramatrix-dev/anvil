use std::{path::Path, sync::Mutex};

use cxx::UniquePtr;
use opencascade_sys::ffi;
use uom::si::{angle::radian, f64::Volume, length::meter, volume::cubic_meter};

use crate::{Angle, Axis, IntoLength, Length, Point};

use super::{Surface, convert};

/// The STEP writer of OpenCascade shares global state, so only one thread may use it at a time.
static STEP_WRITER_LOCK: Mutex<()> = Mutex::new(());

/// One or more bodies in 3D space that enclose a volume.
pub(crate) struct Solid(UniquePtr<ffi::TopoDS_Shape>);
impl Solid {
    /// Construct a `Solid` from an OpenCascade shape or return `None` if it encloses no volume.
    pub(super) fn from_occt(shape: &ffi::TopoDS_Shape) -> Option<Self> {
        let has_solid =
            ffi::TopExp_Explorer_ctor(shape, ffi::TopAbs_ShapeEnum::TopAbs_SOLID).More();
        if has_solid {
            Some(Self(ffi::TopoDS_Shape_to_owned(shape)))
        } else {
            None
        }
    }

    /// Construct an axis-aligned cuboid from its minimum corner and its positive dimensions.
    pub(crate) fn cuboid(corner: Point<3>, dx: Length, dy: Length, dz: Length) -> Option<Self> {
        let mut make = ffi::BRepPrimAPI_MakeBox_ctor(
            &convert::point(corner),
            dx.get::<meter>(),
            dy.get::<meter>(),
            dz.get::<meter>(),
        );
        Self::from_occt(make.pin_mut().Shape())
    }

    /// Construct a cylinder around the z-axis that is centered at the origin.
    pub(crate) fn cylinder(radius: Length, height: Length) -> Option<Self> {
        let axis = ffi::gp_Ax2_ctor(
            &ffi::new_point(0., 0., -height.get::<meter>() / 2.),
            &ffi::gp_Dir_ctor(0., 0., 1.),
        );
        let mut make =
            ffi::BRepPrimAPI_MakeCylinder_ctor(&axis, radius.get::<meter>(), height.get::<meter>());
        Self::from_occt(make.pin_mut().Shape())
    }

    /// Construct a sphere that is centered at the origin.
    pub(crate) fn sphere(radius: Length) -> Option<Self> {
        let axis = ffi::gp_Ax2_ctor(&ffi::new_point(0., 0., 0.), &ffi::gp_Dir_ctor(0., 0., 1.));
        let mut make =
            ffi::BRepPrimAPI_MakeSphere_ctor(&axis, radius.get::<meter>(), std::f64::consts::TAU);
        Self::from_occt(make.pin_mut().Shape())
    }

    /// Return the union of this `Solid` and another.
    pub(crate) fn add(&self, other: &Self) -> Option<Self> {
        let mut operation = ffi::BRepAlgoAPI_Fuse_ctor(&self.0, &other.0);
        Self::from_occt(operation.pin_mut().Shape())
    }

    /// Return this `Solid` without the volume it shares with another.
    pub(crate) fn subtract(&self, other: &Self) -> Option<Self> {
        let mut operation = ffi::BRepAlgoAPI_Cut_ctor(&self.0, &other.0);
        Self::from_occt(operation.pin_mut().Shape())
    }

    /// Return the volume this `Solid` shares with another.
    pub(crate) fn intersect(&self, other: &Self) -> Option<Self> {
        let mut operation = ffi::BRepAlgoAPI_Common_ctor(&self.0, &other.0);
        Self::from_occt(operation.pin_mut().Shape())
    }

    /// Return this `Solid` moved by a vector.
    pub(crate) fn move_by(&self, vector: Point<3>) -> Self {
        let mut transform = ffi::new_transform();
        transform
            .pin_mut()
            .set_translation_vec(&convert::vector(vector));
        self.transformed(&transform)
    }

    /// Return this `Solid` rotated around an axis following the right-hand-rule.
    pub(crate) fn rotate_around(&self, axis: Axis<3>, angle: Angle) -> Self {
        let mut transform = ffi::new_transform();
        transform
            .pin_mut()
            .SetRotation(&convert::axis(axis), angle.get::<radian>());
        self.transformed(&transform)
    }

    /// Return this `Solid` scaled by a factor relative to a fixed point.
    pub(crate) fn scale(&self, fixed_point: Point<3>, factor: f64) -> Self {
        let mut transform = ffi::new_transform();
        transform
            .pin_mut()
            .SetScale(&convert::point(fixed_point), factor);
        self.transformed(&transform)
    }

    /// Return the volume enclosed by this `Solid`.
    pub(crate) fn volume(&self) -> Volume {
        Volume::new::<cubic_meter>(self.volume_properties().Mass())
    }

    /// Return the center of mass of this `Solid`.
    pub(crate) fn center(&self) -> Point<3> {
        let centre_of_mass = ffi::GProp_GProps_CentreOfMass(&self.volume_properties());
        Point::<3>::new([
            centre_of_mass.X().m(),
            centre_of_mass.Y().m(),
            centre_of_mass.Z().m(),
        ])
    }

    /// Write this `Solid` to an STL file in meters and return true if that was successful.
    pub(crate) fn write_stl(&self, path: &Path, tolerance: f64) -> bool {
        // meshing a copy keeps the result independent of earlier meshes of the same shape
        let copy = deep_copy(&self.0);
        let mut writer = ffi::StlAPI_Writer_ctor();
        let mesh = ffi::BRepMesh_IncrementalMesh_ctor(&copy, tolerance);
        ffi::write_stl(
            writer.pin_mut(),
            mesh.Shape(),
            path.to_string_lossy().to_string(),
        )
    }

    /// Write this `Solid` to a STEP file and return true if that was successful.
    ///
    /// STEP files are interpreted in millimeters, while the coordinates are written as they are.
    pub(crate) fn write_step(&self, path: &Path) -> bool {
        let _guard = STEP_WRITER_LOCK
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());

        let mut writer = ffi::STEPControl_Writer_ctor();
        let status = ffi::transfer_shape(writer.pin_mut(), &self.0);
        if status != ffi::IFSelect_ReturnStatus::IFSelect_RetDone {
            return false;
        }
        let status = ffi::write_step(writer.pin_mut(), path.to_string_lossy().to_string());
        status == ffi::IFSelect_ReturnStatus::IFSelect_RetDone
    }

    /// Return the surfaces that bound this `Solid`.
    pub(crate) fn faces(&self) -> Vec<Surface> {
        Surface::all_in(&self.0)
    }

    fn transformed(&self, transform: &ffi::gp_Trsf) -> Self {
        let mut operation = ffi::BRepBuilderAPI_Transform_ctor(&self.0, transform, false);
        Self(ffi::TopoDS_Shape_to_owned(operation.pin_mut().Shape()))
    }

    fn volume_properties(&self) -> UniquePtr<ffi::GProp_GProps> {
        let mut gprops = ffi::GProp_GProps_ctor();
        ffi::BRepGProp_VolumeProperties(&self.0, gprops.pin_mut());
        gprops
    }
}

impl Clone for Solid {
    fn clone(&self) -> Self {
        Self(ffi::TopoDS_Shape_to_owned(&self.0))
    }
}

/// Return a copy of an OpenCascade shape that shares no data with the original.
pub(super) fn deep_copy(shape: &ffi::TopoDS_Shape) -> UniquePtr<ffi::TopoDS_Shape> {
    let identity = ffi::new_transform();
    let mut operation = ffi::BRepBuilderAPI_Transform_ctor(shape, &identity, true);
    ffi::TopoDS_Shape_to_owned(operation.pin_mut().Shape())
}
