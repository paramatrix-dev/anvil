use std::{collections::BTreeMap, sync::Arc};

use uom::si::{angle::radian, length::meter};

use crate::{
    Angle, Error, IntoLength, Length, Plane, Point, RenderMesh,
    parts::{Chart, FaceId, Solid},
    sketches::Area,
};

/// A 2D surface that has a clear bound.
#[derive(Clone)]
pub struct Face {
    /// The solid this `Face` is a part of the boundary of.
    solid: Arc<Solid>,
    /// The faces of the solid this `Face` consists of, which all lie on the same surface.
    pieces: Vec<FaceId>,
    /// The map of the surface that locates the points of this `Face` for textures.
    chart: Chart,
}
impl Face {
    /// Return the faces of a solid, where the pieces round surfaces are divided into are
    /// joined.
    pub(crate) fn all_of(solid: &Arc<Solid>) -> Vec<Self> {
        solid
            .face_groups()
            .into_iter()
            .filter_map(|pieces| {
                let chart = solid.chart_of(&solid.faces()[pieces.first()?.0])?;
                Some(Self {
                    solid: solid.clone(),
                    pieces,
                    chart,
                })
            })
            .collect()
    }

    /// Construct a flat `Face` from an area on a plane, which faces in the direction of the
    /// normal of the plane.
    ///
    /// The `Face` is kept as the top of a slab below the plane, so it can be treated like the
    /// faces of any other solid.
    pub(crate) fn flat(area: &Area, plane: Plane) -> Result<Self, Error> {
        let slab = Solid::extrusion(std::slice::from_ref(area), plane, -1.m())
            .ok_or(Error::EmptySketch)?;
        let pieces: Vec<FaceId> = (0..slab.faces().len())
            .map(FaceId)
            .filter(|id| {
                let chart = slab.chart_of(&slab.faces()[id.0]);
                let outward = chart.and_then(|chart| chart.outward_at(plane.origin()));
                matches!(chart, Some(Chart::Plane(_)))
                    && outward.is_some_and(|outward| outward.dot(plane.normal()) > 0.5)
            })
            .collect();
        if pieces.is_empty() {
            return Err(Error::EmptySketch);
        }
        Ok(Self {
            solid: Arc::new(slab),
            pieces,
            chart: Chart::Plane(plane),
        })
    }

    /// Return a triangular mesh of this `Face` that deviates from it by at most `tolerance`.
    pub(crate) fn mesh(&self, tolerance: Length) -> Result<RenderMesh, Error> {
        let mut points = vec![];
        let mut normals = vec![];
        let mut triangles = vec![];
        // points on the edges between the pieces are only kept once
        let mut known: BTreeMap<[u64; 3], usize> = BTreeMap::new();
        for piece in &self.pieces {
            let mesh = self
                .solid
                .face_mesh(*piece, tolerance)
                .ok_or(Error::Triangulation)?;
            let positions: Vec<usize> = mesh
                .points
                .iter()
                .zip(&mesh.normals)
                .map(|(point, normal)| {
                    let key = [point.x(), point.y(), point.z()].map(|c| c.value.to_bits());
                    *known.entry(key).or_insert_with(|| {
                        points.push(*point);
                        normals.push(*normal);
                        points.len() - 1
                    })
                })
                .collect();
            triangles.extend(
                mesh.triangles
                    .iter()
                    .map(|triangle| triangle.map(|corner| positions[corner])),
            );
        }
        if triangles.is_empty() {
            return Err(Error::Triangulation);
        }

        let mut uvs: Vec<[f64; 2]> = points
            .iter()
            .map(|point| self.location_of(*point))
            .collect();
        if !matches!(self.chart, Chart::Plane(_)) {
            // triangles across the line where the angle around a round surface starts over
            // get corners of their own, whose angles continue beyond the line
            let mut beyond: BTreeMap<(usize, bool), usize> = BTreeMap::new();
            for triangle in &mut triangles {
                let reference = uvs[triangle[0]][0];
                for corner in &mut triangle[1..] {
                    let [angle, height] = uvs[*corner];
                    let difference = angle - reference;
                    if difference.abs() <= Angle::HALF_TURN.get::<radian>() {
                        continue;
                    }
                    let is_ahead = difference > 0.;
                    *corner = *beyond.entry((*corner, is_ahead)).or_insert_with(|| {
                        points.push(points[*corner]);
                        normals.push(normals[*corner]);
                        let full_turn = Angle::FULL_TURN.get::<radian>();
                        uvs.push([angle - full_turn * difference.signum(), height]);
                        points.len() - 1
                    });
                }
            }
        }
        for coordinate in 0..2 {
            let values = uvs.iter().map(|uv| uv[coordinate]);
            let lowest = values.clone().fold(f64::INFINITY, f64::min);
            let range = values.fold(f64::NEG_INFINITY, f64::max) - lowest;
            for uv in &mut uvs {
                uv[coordinate] = if range > 0. {
                    (uv[coordinate] - lowest) / range
                } else {
                    0.
                };
            }
        }

        Ok(RenderMesh::new(points, triangles, normals, uvs))
    }

    /// Return where a point lies on the surface of this `Face`.
    ///
    /// These are the coordinates on a plane, the angle around the axis and the height along it
    /// on a cylinder, and the longitude and latitude on a sphere. Angles increase to the left
    /// when the face is seen from outside of its solid.
    fn location_of(&self, point: Point<3>) -> [f64; 2] {
        match self.chart {
            Chart::Plane(plane) => {
                let flat = point.to_2d(plane);
                [flat.x().get::<meter>(), flat.y().get::<meter>()]
            }
            Chart::Cylinder {
                axis,
                toward,
                beside,
                flipped,
                ..
            } => {
                let offset = point - axis.origin;
                let angle = offset.along(beside).atan2(offset.along(toward));
                [
                    angle.get::<radian>() * if flipped { -1. } else { 1. },
                    offset.along(axis.direction).get::<meter>(),
                ]
            }
            Chart::Sphere {
                center,
                radius,
                toward,
                right,
                up,
                flipped,
                ..
            } => {
                let offset = point - center;
                // the poles are in the middle of the face and opposite of it
                let longitude = offset.along(up).atan2(offset.along(right));
                let height: f64 = (offset.along(toward) / radius).into();
                [
                    longitude.get::<radian>() * if flipped { -1. } else { 1. },
                    height.clamp(-1., 1.).asin(),
                ]
            }
        }
    }
}
