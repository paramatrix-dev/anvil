use crate::{Edge, Error, IntoLength, Plane, Point};
use cxx::UniquePtr;
use opencascade_sys::ffi;

use super::{Solid, Surface, convert};
use crate::backend::Area;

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

    /// Construct a `Region` from separate areas on a plane.
    pub(crate) fn from_areas(areas: &[Area], plane: Plane) -> Option<Self> {
        let mut region: Option<Self> = None;
        for area in areas {
            let mut area_region = Self::from_edges(&area.boundary, plane)?;
            for hole in &area.holes {
                area_region = area_region.subtract(&Self::from_edges(hole, plane)?)?;
            }
            region = match region {
                Some(region) => region.add(&area_region),
                None => Some(area_region),
            };
        }
        region
    }

    /// Construct the `Region` enclosed by a closed loop of edges that lie on a plane.
    fn from_edges(edges: &[Edge], plane: Plane) -> Option<Self> {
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
    fn add(&self, other: &Self) -> Option<Self> {
        let mut operation = ffi::BRepAlgoAPI_Fuse_ctor(&self.0, &other.0);
        Self::from_occt(operation.pin_mut().Shape())
    }

    /// Return this `Region` without the area it shares with another.
    fn subtract(&self, other: &Self) -> Option<Self> {
        let mut operation = ffi::BRepAlgoAPI_Cut_ctor(&self.0, &other.0);
        Self::from_occt(operation.pin_mut().Shape())
    }

    /// Return the `Solid` that is created by sweeping this `Region` along a vector.
    pub(crate) fn extrude(&self, vector: Point<3>) -> Option<Solid> {
        let mut make_solid =
            ffi::BRepPrimAPI_MakePrism_ctor(&self.0, &convert::vector(vector), false, true);
        Solid::from_occt(make_solid.pin_mut().Shape())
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
