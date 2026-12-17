use core::f64::consts::{PI, TAU};

use crate::{Angle, Axis, Dir, Point, faces::Surface};

use super::{Curve, EdgeUse, Solid, SolidEdge, SolidFace, crossing::Crossing};

impl Solid {
    /// Return this `Solid` moved by a displacement.
    pub(crate) fn translated(&self, displacement: Point<3>) -> Self {
        self.mapped(
            |point| point + displacement,
            |direction| direction,
            |surface| surface.translated(displacement),
        )
    }

    /// Return this `Solid` rotated around an axis following the right-hand-rule.
    pub(crate) fn rotated_around(&self, axis: Axis<3>, angle: Angle) -> Self {
        self.mapped(
            |point| point.rotated_around(axis, angle),
            |direction| direction.rotated_around(axis.direction, angle),
            |surface| surface.rotated_around(axis, angle),
        )
    }

    /// Return this `Solid` scaled by a factor relative to a fixed point.
    ///
    /// Negative factors mirror the solid through the fixed point.
    pub(crate) fn scaled(&self, fixed_point: Point<3>, factor: f64) -> Self {
        let scaled = self.mapped(
            |point| fixed_point + (point - fixed_point) * factor,
            // mirroring a circle through a point turns it by half a turn within its plane
            |direction| direction,
            |surface| surface.scaled(fixed_point, factor),
        );
        if factor < 0. {
            scaled.with_reversed_boundaries()
        } else {
            scaled
        }
    }

    fn mapped(
        &self,
        map_point: impl Fn(Point<3>) -> Point<3>,
        map_circle_normal: impl Fn(Dir<3>) -> Dir<3>,
        map_surface: impl Fn(&Surface) -> Surface,
    ) -> Self {
        let map_displacement =
            |displacement: Point<3>| map_point(displacement) - map_point(Point::<3>::origin());
        Self {
            vertices: self
                .vertices
                .iter()
                .map(|vertex| map_point(*vertex))
                .collect(),
            edges: self
                .edges
                .iter()
                .map(|edge| SolidEdge {
                    curve: match edge.curve {
                        Curve::Line => Curve::Line,
                        Curve::Circle { center, normal } => Curve::Circle {
                            center: map_point(center),
                            normal: map_circle_normal(normal),
                        },
                        Curve::Ellipse {
                            center,
                            major,
                            minor,
                        } => Curve::Ellipse {
                            center: map_point(center),
                            major: map_displacement(major),
                            minor: map_displacement(minor),
                        },
                        Curve::Crossing(crossing) => {
                            Curve::Crossing(moved_crossing(crossing, &map_point, &map_surface))
                        }
                    },
                    ..*edge
                })
                .collect(),
            faces: self
                .faces
                .iter()
                .map(|face| SolidFace {
                    surface: map_surface(&face.surface),
                    ..face.clone()
                })
                .collect(),
        }
    }

    /// Return this `Solid` with every boundary running in the opposite direction, which is
    /// needed after mirroring because that swaps what is seen as clockwise from outside.
    fn with_reversed_boundaries(mut self) -> Self {
        for face in &mut self.faces {
            for boundary in &mut face.boundaries {
                boundary.reverse();
                for edge_use in boundary {
                    *edge_use = EdgeUse {
                        reversed: !edge_use.reversed,
                        ..*edge_use
                    };
                }
            }
        }
        self
    }
}

/// Return the crossing between moved surfaces that follows the moved points of a crossing in
/// the same direction.
fn moved_crossing(
    crossing: Crossing,
    map_point: &impl Fn(Point<3>) -> Point<3>,
    map_surface: &impl Fn(&Surface) -> Surface,
) -> Crossing {
    let Surface::Cylinder { axis, radius } = map_surface(&crossing.cylinder()) else {
        return crossing;
    };
    let moved_at = |position: f64| crossing.point_at(position).map(map_point);
    for upper in [true, false] {
        let candidate = Crossing {
            axis,
            radius,
            cutter: map_surface(&crossing.cutter),
            upper,
            forward: true,
        };
        let position_of = |position: f64| candidate.position_of(moved_at(position)?);
        if let (Some(before), Some(after)) = (position_of(0.3), position_of(0.31)) {
            let rises = (after - before + PI).rem_euclid(TAU) - PI > 0.;
            return Crossing {
                forward: rises == crossing.forward,
                ..candidate
            };
        }
    }
    crossing
}

#[cfg(test)]
mod tests {
    use approx::assert_abs_diff_eq;

    use super::*;
    use crate::{IntoAngle, IntoLength, dir, faces::Surface, point};

    fn cuboid() -> Solid {
        Solid::cuboid(point!(1.m(), 1.m(), 1.m()), 1.m(), 2.m(), 3.m()).unwrap()
    }

    fn assert_faces_point_away_from(solid: &Solid, inside: Point<3>) {
        for face in solid.faces() {
            assert!(face.surface.distance_to(inside) < 0.m());
        }
    }

    #[test]
    fn translated_moves_vertices_and_surfaces() {
        let moved = cuboid().translated(point!(1.m(), 0.m(), -1.m()));
        assert_eq!(moved.validate(), Ok(()));
        assert!(moved.vertices().contains(&point!(2.m(), 1.m(), 0.m())));
        assert!(moved.vertices().contains(&point!(3.m(), 3.m(), 3.m())));
        assert_faces_point_away_from(&moved, point!(2.5.m(), 2.m(), 1.5.m()));
    }

    #[test]
    fn translated_moves_circles() {
        let moved = Solid::cylinder(1.m(), 2.m())
            .unwrap()
            .translated(point!(5.m(), 0.m(), 0.m()));
        assert_eq!(moved.validate(), Ok(()));
        assert_faces_point_away_from(&moved, point!(5.m(), 0.m(), 0.m()));
    }

    #[test]
    fn rotated_around_follows_right_hand_rule() {
        let rotated = cuboid().rotated_around(Axis::<3>::z(), 90.deg());
        assert_eq!(rotated.validate(), Ok(()));
        let corner = rotated
            .vertices()
            .iter()
            .find(|vertex| vertex.is_close_to(point!(-3.m(), 2.m(), 4.m())));
        assert!(corner.is_some());
        assert_faces_point_away_from(&rotated, point!(-2.m(), 1.5.m(), 2.5.m()));
    }

    #[test]
    fn rotated_around_turns_circles() {
        let rotated = Solid::cylinder(1.m(), 2.m())
            .unwrap()
            .rotated_around(Axis::<3>::x(), 90.deg());
        assert_eq!(rotated.validate(), Ok(()));
        let axis_direction = rotated.faces().iter().find_map(|face| match face.surface {
            Surface::Cylinder { axis, .. } => Some(axis.direction),
            _ => None,
        });
        assert_abs_diff_eq!(axis_direction.unwrap(), dir!(0, -1, 0));
    }

    #[test]
    fn scaled_grows_relative_to_fixed_point() {
        let scaled = cuboid().scaled(point!(1.m(), 1.m(), 1.m()), 2.);
        assert_eq!(scaled.validate(), Ok(()));
        assert!(scaled.vertices().contains(&point!(1.m(), 1.m(), 1.m())));
        assert!(scaled.vertices().contains(&point!(3.m(), 5.m(), 7.m())));
    }

    #[test]
    fn scaled_changes_radii() {
        let scaled = Solid::sphere(1.m()).unwrap().scaled(point!(0, 0, 0), 3.);
        assert_eq!(scaled, Solid::sphere(3.m()).unwrap());
    }

    #[test]
    fn scaled_by_negative_factor_keeps_faces_pointing_outward() {
        let mirrored = cuboid().scaled(point!(0, 0, 0), -1.);
        assert_eq!(mirrored.validate(), Ok(()));
        assert!(
            mirrored
                .vertices()
                .contains(&point!(-2.m(), -3.m(), -4.m()))
        );
        assert_faces_point_away_from(&mirrored, point!(-1.5.m(), -2.m(), -2.5.m()));
        assert_eq!(mirrored.scaled(point!(0, 0, 0), -1.), cuboid());
    }

    #[test]
    fn scaled_by_negative_factor_keeps_curved_solids_valid() {
        let mirrored = Solid::cylinder(1.m(), 2.m())
            .unwrap()
            .translated(point!(0.m(), 0.m(), 5.m()))
            .scaled(point!(0, 0, 0), -2.);
        assert_eq!(mirrored.validate(), Ok(()));
        assert_faces_point_away_from(&mirrored, point!(0.m(), 0.m(), -10.m()));
    }

    #[test]
    fn ellipses_stay_valid_when_moved_turned_and_scaled() {
        let rod = super::super::measure::tests::slanted_rod(1., 1., 3.);
        let axis = Axis::<3>::new(point!(1.m(), 2.m(), 3.m()), dir!(1, 1, 0));
        assert_eq!(
            rod.translated(point!(1.m(), 2.m(), 3.m())).validate(),
            Ok(())
        );
        assert_eq!(rod.rotated_around(axis, 37.deg()).validate(), Ok(()));
        assert_eq!(
            rod.scaled(point!(1.m(), 2.m(), 3.m()), 2.5).validate(),
            Ok(())
        );
        assert_eq!(
            rod.scaled(point!(1.m(), 2.m(), 3.m()), -0.5).validate(),
            Ok(())
        );
    }
}
