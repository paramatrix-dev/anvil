use crate::{Plane, faces::Surface, sketches::Region};

use super::{Curve, Solid, chart::Chart, section::Beside};

/// The ways to combine two solids.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Operation {
    Add,
    Subtract,
    Intersect,
}

impl Solid {
    /// Return the union of this `Solid` and another.
    ///
    /// `None` is also returned if one of the solids has curved faces, which is not supported yet.
    pub(crate) fn add(&self, other: &Self) -> Option<Self> {
        combine(self, other, Operation::Add)
    }

    /// Return this `Solid` without the volume it shares with another or `None` if nothing is
    /// left of it.
    ///
    /// `None` is also returned if one of the solids has curved faces, which is not supported yet.
    pub(crate) fn subtract(&self, other: &Self) -> Option<Self> {
        combine(self, other, Operation::Subtract)
    }

    /// Return the volume this `Solid` shares with another or `None` if they do not overlap.
    ///
    /// `None` is also returned if one of the solids has curved faces, which is not supported yet.
    pub(crate) fn intersect(&self, other: &Self) -> Option<Self> {
        combine(self, other, Operation::Intersect)
    }

    fn has_only_flat_faces(&self) -> bool {
        let flat_faces = self
            .faces
            .iter()
            .all(|face| matches!(face.surface, Surface::Plane { .. }));
        flat_faces && self.edges.iter().all(|edge| edge.curve == Curve::Line)
    }
}

/// Combine two solids by deciding for every face which part of it bounds the result.
///
/// A location on a face of one solid is inside the other solid if the other solid is present
/// right above and right below it. If it is present on one side only, both solids have a face
/// there. These parts are taken from the first solid, so they do not end up in the result twice.
fn combine(first: &Solid, second: &Solid, operation: Operation) -> Option<Solid> {
    if !first.has_only_flat_faces() || !second.has_only_flat_faces() {
        return None;
    }
    let mut faces: Vec<(Plane, Region)> = vec![];

    for face in first.faces() {
        let (plane, region) = first.flat_region(face)?;
        // above a face is outside of its own solid and below is inside
        let above = second.section(&Chart::Plane(plane), Beside::Above).ok()?;
        let below = second.section(&Chart::Plane(plane), Beside::Below).ok()?;
        let kept = match operation {
            Operation::Add => without(Some(region), above),
            Operation::Subtract => without(Some(region), below),
            Operation::Intersect => overlap(Some(region), below),
        };
        faces.extend(kept.map(|region| (plane, region)));
    }

    for face in second.faces() {
        let (plane, region) = second.flat_region(face)?;
        let above = first.section(&Chart::Plane(plane), Beside::Above).ok()?;
        let below = first.section(&Chart::Plane(plane), Beside::Below).ok()?;
        let kept = match operation {
            Operation::Add => without(without(Some(region), above), below),
            Operation::Subtract | Operation::Intersect => {
                overlap(overlap(Some(region), above), below)
            }
        };
        let Some(region) = kept else {
            continue;
        };
        if operation == Operation::Subtract {
            // what was removed is now outside, so the face is seen from its other side
            let behind = Plane::new(plane.origin(), plane.y(), plane.x()).ok()?;
            faces.push((behind, region.seen_from_behind()));
        } else {
            faces.push((plane, region));
        }
    }

    let faces: Vec<(Chart, Region)> = faces
        .into_iter()
        .map(|(plane, region)| (Chart::Plane(plane), region))
        .collect();
    Solid::from_faces(&faces)
}

fn without(region: Option<Region>, removed: Option<Region>) -> Option<Region> {
    match (region, removed) {
        (Some(region), Some(removed)) => region.subtract(&removed),
        (region, _) => region,
    }
}

fn overlap(region: Option<Region>, other: Option<Region>) -> Option<Region> {
    region?.intersect(&other?)
}

#[cfg(test)]
mod tests {
    use approx::{assert_abs_diff_eq, assert_relative_eq};
    use uom::si::volume::cubic_meter;

    use super::*;
    use crate::{Axis, IntoAngle, IntoLength, Point, point};

    fn cuboid(min: [f64; 3], max: [f64; 3]) -> Solid {
        Solid::cuboid(
            point!(min[0].m(), min[1].m(), min[2].m()),
            (max[0] - min[0]).m(),
            (max[1] - min[1]).m(),
            (max[2] - min[2]).m(),
        )
        .unwrap()
    }

    fn cube() -> Solid {
        cuboid([0.; 3], [1.; 3])
    }

    fn volume(solid: &Option<Solid>) -> f64 {
        match solid {
            Some(solid) => {
                assert_eq!(solid.validate(), Ok(()));
                solid.volume().get::<cubic_meter>()
            }
            None => 0.,
        }
    }

    fn center(solid: &Option<Solid>) -> Point<3> {
        solid.as_ref().unwrap().center()
    }

    #[test]
    fn partial_overlap() {
        let other = cuboid([0.5; 3], [1.5; 3]);
        assert_relative_eq!(volume(&cube().add(&other)), 1.875);
        assert_relative_eq!(volume(&cube().intersect(&other)), 0.125);
        assert_relative_eq!(volume(&cube().subtract(&other)), 0.875);
        assert_abs_diff_eq!(
            center(&cube().intersect(&other)),
            point!(0.75.m(), 0.75.m(), 0.75.m()),
            epsilon = 1e-12
        );
        assert_abs_diff_eq!(
            center(&cube().add(&other)),
            point!(0.75.m(), 0.75.m(), 0.75.m()),
            epsilon = 1e-12
        );
    }

    #[test]
    fn coplanar_faces() {
        let other = cuboid([0.5, 0., 0.], [1.5, 1., 1.]);
        assert_relative_eq!(volume(&cube().add(&other)), 1.5);
        assert_relative_eq!(volume(&cube().intersect(&other)), 0.5);
        assert_relative_eq!(volume(&cube().subtract(&other)), 0.5);
        assert_abs_diff_eq!(
            center(&cube().subtract(&other)),
            point!(0.25.m(), 0.5.m(), 0.5.m()),
            epsilon = 1e-12
        );
    }

    #[test]
    fn touching_in_a_face() {
        let other = cuboid([1., 0., 0.], [2., 1., 1.]);
        assert_relative_eq!(volume(&cube().add(&other)), 2.);
        assert_eq!(cube().intersect(&other), None);
        assert_relative_eq!(volume(&cube().subtract(&other)), 1.);
    }

    #[test]
    fn touching_in_part_of_a_face() {
        let other = cuboid([1., 0.5, 0.5], [2., 1.5, 1.5]);
        assert_relative_eq!(volume(&cube().add(&other)), 2.);
        assert_eq!(cube().intersect(&other), None);
        assert_relative_eq!(volume(&cube().subtract(&other)), 1.);
    }

    #[test]
    fn touching_in_an_edge() {
        let other = cuboid([1., 1., 0.], [2., 2., 1.]);
        assert_relative_eq!(volume(&cube().add(&other)), 2.);
        assert_eq!(cube().intersect(&other), None);
        assert_relative_eq!(volume(&cube().subtract(&other)), 1.);
    }

    #[test]
    fn disjoint() {
        let other = cuboid([5., 0., 0.], [6., 1., 1.]);
        let both = cube().add(&other);
        assert_relative_eq!(volume(&both), 2.);
        assert_eq!(both.unwrap().faces().len(), 12);
        assert_eq!(cube().intersect(&other), None);
        assert_relative_eq!(volume(&cube().subtract(&other)), 1.);
    }

    #[test]
    fn contained() {
        let outer = cuboid([-1.; 3], [1.; 3]);
        let inner = cuboid([-0.5; 3], [0.5; 3]);
        assert_relative_eq!(volume(&outer.add(&inner)), 8.);
        assert_relative_eq!(volume(&outer.intersect(&inner)), 1.);
        assert_relative_eq!(volume(&inner.intersect(&outer)), 1.);
        assert_eq!(inner.subtract(&outer), None);
        // the inner cube becomes a void
        let hollow = outer.subtract(&inner);
        assert_relative_eq!(volume(&hollow), 7., max_relative = 1e-14);
        assert_eq!(hollow.unwrap().faces().len(), 12);
    }

    #[test]
    fn identical() {
        assert_relative_eq!(volume(&cube().add(&cube())), 1.);
        assert_relative_eq!(volume(&cube().intersect(&cube())), 1.);
        assert_eq!(cube().subtract(&cube()), None);
    }

    #[test]
    fn pocket_flush_with_a_face() {
        let block = cuboid([-1.; 3], [1.; 3]);
        let pocket = cuboid([-0.5, -0.5, 0.], [0.5, 0.5, 1.]);
        assert_relative_eq!(volume(&block.subtract(&pocket)), 7., max_relative = 1e-14);
        assert_abs_diff_eq!(
            center(&block.subtract(&pocket)),
            point!(0.m(), 0.m(), (-0.5 / 7.).m()),
            epsilon = 1e-12
        );
    }

    #[test]
    fn hole_through_a_block() {
        let block = cuboid([-1.; 3], [1.; 3]);
        let drill = cuboid([-0.5, -0.5, -2.], [0.5, 0.5, 2.]);
        let drilled = block.subtract(&drill);
        assert_relative_eq!(volume(&drilled), 6.);
        assert_eq!(drilled.unwrap().faces().len(), 10);
    }

    #[test]
    fn cut_into_two_bodies() {
        let bar = cuboid([0., 0., 0.], [3., 1., 1.]);
        let cutter = cuboid([1., -1., -1.], [2., 2., 2.]);
        let pieces = bar.subtract(&cutter);
        assert_relative_eq!(volume(&pieces), 2.);
        assert_eq!(pieces.unwrap().faces().len(), 12);
    }

    #[test]
    fn rotated_operand() {
        let turned = cuboid([-1.; 3], [1.; 3]).rotated_around(Axis::<3>::z(), 45.deg());
        let block = cuboid([-1.; 3], [1.; 3]);
        // two squares turned by 45 degrees overlap in a regular octagon
        let octagon_area = 8. * (f64::sqrt(2.) - 1.);
        assert_relative_eq!(
            volume(&block.intersect(&turned)),
            2. * octagon_area,
            max_relative = 1e-12
        );
        assert_relative_eq!(
            volume(&block.add(&turned)),
            2. * (8. - octagon_area),
            max_relative = 1e-12
        );
    }

    #[test]
    fn results_can_be_combined_again() {
        let other = cuboid([0.5; 3], [1.5; 3]);
        let remainder = cube().subtract(&other).unwrap();
        assert_relative_eq!(volume(&remainder.add(&other)), 1.875);
        assert_relative_eq!(
            volume(&remainder.add(&other).unwrap().intersect(&cube())),
            1.
        );
        assert_eq!(remainder.intersect(&other), None);
    }

    #[test]
    fn millimeter_scale() {
        let small = cuboid([0.; 3], [0.001; 3]);
        let other = cuboid([0.0005; 3], [0.0015; 3]);
        assert_relative_eq!(volume(&small.add(&other)), 1.875e-9, max_relative = 1e-9);
    }

    #[test]
    fn curved_solids_are_not_supported_yet() {
        let cylinder = Solid::cylinder(1.m(), 1.m()).unwrap();
        assert_eq!(cube().add(&cylinder), None);
        assert_eq!(cylinder.intersect(&cube()), None);
    }
}
