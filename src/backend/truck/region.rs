use truck_modeling::{InnerSpace, ParametricSurface3D, builder};

use crate::{Edge, Error, Plane, Point, backend::Area};

use super::{Solid, Surface, convert};

/// One or more flat areas in 3D space that all lie in the same plane.
pub(crate) struct Region(Vec<truck_modeling::Face>);
impl Region {
    /// Construct a `Region` from separate areas on a plane.
    pub(crate) fn from_areas(areas: &[Area], plane: Plane) -> Option<Self> {
        let normal = convert::direction(plane.normal());
        let mut faces = vec![];
        for area in areas {
            let mut wires = vec![wire(&area.boundary, plane)?];
            for hole in &area.holes {
                wires.push(wire(hole, plane)?);
            }
            let mut face = builder::try_attach_plane(&wires).ok()?;
            if face.oriented_surface().normal(0., 0.).dot(normal) < 0. {
                face.invert();
            }
            faces.push(face);
        }
        if faces.is_empty() {
            None
        } else {
            Some(Self(faces))
        }
    }

    /// Return the `Solid` that is created by sweeping this `Region` along a vector.
    pub(crate) fn extrude(&self, vector: Point<3>) -> Option<Solid> {
        let vector = convert::vector(vector);
        let mut shells = vec![];
        for face in &self.0 {
            let mut face = face.clone();
            if face.oriented_surface().normal(0., 0.).dot(vector) < 0. {
                // sweeping against the normal would turn the solid inside out
                face.invert();
            }
            let solid: truck_modeling::Solid = builder::tsweep(&face, vector);
            shells.extend(solid.into_boundaries());
        }
        truck_modeling::Solid::try_new(shells).ok().map(Solid)
    }

    /// Return this `Region` as a single `Surface`.
    ///
    /// If the `Region` consists of multiple areas, an `Err(Error::DisjointSketch)` is returned.
    pub(crate) fn to_surface(&self) -> Result<Surface, Error> {
        match self.0.as_slice() {
            [] => Err(Error::EmptySketch),
            [face] => Ok(Surface(face.clone())),
            _ => Err(Error::DisjointSketch),
        }
    }
}

/// Construct a closed wire from a closed chain of edges on a plane.
fn wire(edges: &[Edge], plane: Plane) -> Option<truck_modeling::Wire> {
    if edges.is_empty() {
        return None;
    }
    let vertices: Vec<truck_modeling::Vertex> = edges
        .iter()
        .map(|edge| builder::vertex(convert::point(edge.start().to_3d(plane))))
        .collect();
    let truck_edges = edges.iter().enumerate().map(|(index, edge)| {
        let start = &vertices[index];
        let end = &vertices[(index + 1) % vertices.len()];
        match edge {
            Edge::Line(..) => builder::line(start, end),
            Edge::Arc(_, mid, _) => {
                builder::circle_arc(start, end, convert::point(mid.to_3d(plane)))
            }
        }
    });
    Some(truck_edges.collect())
}
