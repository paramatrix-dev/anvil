use std::collections::HashMap;

use truck_meshalgo::prelude::*;
use uom::si::length::meter;

use crate::{Dir, Error, Length, Point, RenderMesh};

use super::convert;

/// A single bounded surface in 3D space.
#[derive(Clone)]
pub(crate) struct Surface(pub(super) truck_modeling::Face);
impl Surface {
    /// Return a triangular mesh of this `Surface` that deviates from it by at most `tolerance`.
    pub(crate) fn mesh(&self, tolerance: Length) -> Result<RenderMesh, Error> {
        let shell: truck_modeling::Shell = vec![self.0.clone()].into();
        let polygon = shell.triangulation(tolerance.get::<meter>()).to_polygon();

        let mut points: Vec<Point<3>> = vec![];
        let mut normals = vec![];
        let mut uvs = vec![];
        let mut indices = vec![];
        let mut known_vertices = HashMap::new();
        for triangle in polygon.faces().triangle_iter() {
            let positions = triangle.map(|vertex| polygon.positions()[vertex.pos]);
            let triangle_normal = (positions[1] - positions[0]).cross(positions[2] - positions[0]);

            let mut triangle_indices = [0; 3];
            for (corner, vertex) in triangle.iter().enumerate() {
                let key = (vertex.pos, vertex.uv, vertex.nor);
                let next_index = points.len();
                let index = *known_vertices.entry(key).or_insert(next_index);
                if index == next_index {
                    let normal = vertex
                        .nor
                        .map(|nor| polygon.normals()[nor])
                        .unwrap_or(triangle_normal);
                    let uv = vertex.uv.map(|uv| polygon.uv_coords()[uv]);
                    points.push(convert::from_point(positions[corner]));
                    normals.push(
                        Dir::try_from([normal.x, normal.y, normal.z])
                            .map_err(|_| Error::Triangulation)?,
                    );
                    uvs.push(uv.map(|uv| [uv.x, uv.y]).unwrap_or([0., 0.]));
                }
                triangle_indices[corner] = index;
            }
            indices.push(triangle_indices);
        }
        if indices.is_empty() {
            return Err(Error::Triangulation);
        }

        normalize(&mut uvs);
        Ok(RenderMesh::new(points, indices, normals, uvs))
    }
}

/// Scale texture coordinates so they span the range from zero to one.
fn normalize(uvs: &mut [[f64; 2]]) {
    for axis in 0..2 {
        let min = uvs.iter().map(|uv| uv[axis]).fold(f64::INFINITY, f64::min);
        let max = uvs
            .iter()
            .map(|uv| uv[axis])
            .fold(f64::NEG_INFINITY, f64::max);
        for uv in uvs.iter_mut() {
            uv[axis] = if max > min {
                (uv[axis] - min) / (max - min)
            } else {
                0.
            };
        }
    }
}
