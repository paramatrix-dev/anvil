use cxx::UniquePtr;
use opencascade_sys::ffi;
use uom::si::{angle::radian, area::square_meter, f64::Area};

use crate::{Angle, Axis, Edge, Error, IntoLength, Plane, Point};

use super::{Solid, Surface, convert};

/// One or more flat areas in 3D space that all lie in the same plane.
pub(crate) struct Region(UniquePtr<ffi::TopoDS_Shape>);
impl Region {
    /// Construct a `Region` from an OpenCascade shape or return `None` if it spans no area.
    fn from_occt(shape: &ffi::TopoDS_Shape) -> Option<Self> {
        let has_face = ffi::TopExp_Explorer_ctor(shape, ffi::TopAbs_ShapeEnum::TopAbs_FACE).More();
        if has_face {
            Some(Self(ffi::TopoDS_Shape_to_owned(shape)))
        } else {
            None
        }
    }

    /// Construct the `Region` enclosed by a closed loop of edges that lie on a plane.
    pub(crate) fn from_edges(edges: &[Edge], plane: Plane) -> Option<Self> {
        let occt_edges: Vec<UniquePtr<ffi::TopoDS_Edge>> = edges
            .iter()
            .filter_map(|edge| edge_to_occt(edge, plane))
            .collect();
        if occt_edges.is_empty() {
            return None;
        }

        let mut make_wire = ffi::BRepBuilderAPI_MakeWire_ctor();
        for edge in occt_edges {
            make_wire.pin_mut().add_edge(&edge)
        }
        let wire = ffi::TopoDS_Wire_to_owned(make_wire.pin_mut().Wire());

        let make_face = ffi::BRepBuilderAPI_MakeFace_wire(&wire, false);
        Self::from_occt(ffi::cast_face_to_shape(make_face.Face()))
    }

    /// Return the union of this `Region` and another.
    pub(crate) fn add(&self, other: &Self) -> Option<Self> {
        let mut operation = ffi::BRepAlgoAPI_Fuse_ctor(&self.0, &other.0);
        Self::from_occt(operation.pin_mut().Shape())
    }

    /// Return this `Region` without the area it shares with another.
    pub(crate) fn subtract(&self, other: &Self) -> Option<Self> {
        let mut operation = ffi::BRepAlgoAPI_Cut_ctor(&self.0, &other.0);
        Self::from_occt(operation.pin_mut().Shape())
    }

    /// Return the area this `Region` shares with another.
    pub(crate) fn intersect(&self, other: &Self) -> Option<Self> {
        let mut operation = ffi::BRepAlgoAPI_Common_ctor(&self.0, &other.0);
        Self::from_occt(operation.pin_mut().Shape())
    }

    /// Return this `Region` moved by a vector.
    pub(crate) fn move_by(&self, vector: Point<3>) -> Self {
        let mut transform = ffi::new_transform();
        transform
            .pin_mut()
            .set_translation_vec(&convert::vector(vector));
        self.transformed(&transform)
    }

    /// Return this `Region` rotated around an axis following the right-hand-rule.
    pub(crate) fn rotate_around(&self, axis: Axis<3>, angle: Angle) -> Self {
        let mut transform = ffi::new_transform();
        transform
            .pin_mut()
            .SetRotation(&convert::axis(axis), angle.get::<radian>());
        self.transformed(&transform)
    }

    /// Return this `Region` scaled by a factor relative to a fixed point.
    pub(crate) fn scale(&self, fixed_point: Point<3>, factor: f64) -> Self {
        let mut transform = ffi::new_transform();
        transform
            .pin_mut()
            .SetScale(&convert::point(fixed_point), factor);
        self.transformed(&transform)
    }

    /// Return the area spanned by this `Region`.
    pub(crate) fn area(&self) -> Area {
        Area::new::<square_meter>(self.surface_properties().Mass())
    }

    /// Return the center of mass of this `Region`.
    pub(crate) fn center(&self) -> Point<3> {
        let centre_of_mass = ffi::GProp_GProps_CentreOfMass(&self.surface_properties());
        Point::<3>::new([
            centre_of_mass.X().m(),
            centre_of_mass.Y().m(),
            centre_of_mass.Z().m(),
        ])
    }

    /// Return the `Solid` that is created by sweeping this `Region` along a vector.
    pub(crate) fn extrude(&self, vector: Point<3>) -> Option<Solid> {
        let mut make_solid =
            ffi::BRepPrimAPI_MakePrism_ctor(&self.0, &convert::vector(vector), false, true);
        Solid::from_occt(make_solid.pin_mut().Shape())
    }

    fn transformed(&self, transform: &ffi::gp_Trsf) -> Self {
        let mut operation = ffi::BRepBuilderAPI_Transform_ctor(&self.0, transform, false);
        Self(ffi::TopoDS_Shape_to_owned(operation.pin_mut().Shape()))
    }

    fn surface_properties(&self) -> UniquePtr<ffi::GProp_GProps> {
        let mut gprops = ffi::GProp_GProps_ctor();
        ffi::BRepGProp_SurfaceProperties(&self.0, gprops.pin_mut());
        gprops
    }

    /// Return this `Region` as a single `Surface`.
    ///
    /// Areas that touch are merged. If the `Region` consists of multiple areas that do not touch,
    /// an `Err(Error::DisjointSketch)` is returned.
    pub(crate) fn to_surface(&self) -> Result<Surface, Error> {
        let mut unifier = ffi::ShapeUpgrade_UnifySameDomain_ctor(&self.0, true, true, false);
        unifier.pin_mut().Build();

        let mut surfaces = Surface::all_in(unifier.Shape());
        match surfaces.len() {
            0 => Err(Error::EmptySketch),
            1 => Ok(surfaces.remove(0)),
            _ => Err(Error::DisjointSketch),
        }
    }
}

fn edge_to_occt(edge: &Edge, plane: Plane) -> Option<UniquePtr<ffi::TopoDS_Edge>> {
    if edge.len() == 0.m() {
        return None;
    }
    match edge {
        Edge::Arc(start, mid, end) => {
            let make_arc = ffi::GC_MakeArcOfCircle_point_point_point(
                &convert::point(start.to_3d(plane)),
                &convert::point(mid.to_3d(plane)),
                &convert::point(end.to_3d(plane)),
            );
            Some(ffi::TopoDS_Edge_to_owned(
                ffi::BRepBuilderAPI_MakeEdge_HandleGeomCurve(
                    &ffi::new_HandleGeomCurve_from_HandleGeom_TrimmedCurve(
                        &ffi::GC_MakeArcOfCircle_Value(&make_arc),
                    ),
                )
                .pin_mut()
                .Edge(),
            ))
        }
        Edge::Line(start, end) => {
            let mut constructor = ffi::BRepBuilderAPI_MakeEdge_gp_Pnt_gp_Pnt(
                &convert::point(start.to_3d(plane)),
                &convert::point(end.to_3d(plane)),
            );
            Some(ffi::TopoDS_Edge_to_owned(constructor.pin_mut().Edge()))
        }
    }
}
