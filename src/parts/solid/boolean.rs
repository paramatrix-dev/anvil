use super::{Defect, Region, Solid, Unsupported, chart::Chart, section::Beside};

/// The ways to combine two solids.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Operation {
    Add,
    Subtract,
    Intersect,
}

/// The reason why two solids could not be combined.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Failure {
    /// Surfaces of the solids meet in a way that can not be followed, like round surfaces that
    /// touch in a single point.
    Unsupported,
    /// The faces of the result do not enclose a volume.
    Broken(Defect),
}
impl From<Unsupported> for Failure {
    fn from(_: Unsupported) -> Self {
        Self::Unsupported
    }
}

impl Solid {
    /// Return the union of this `Solid` and another.
    pub(crate) fn add(&self, other: &Self) -> Result<Option<Self>, Failure> {
        combine(self, other, Operation::Add)
    }

    /// Return this `Solid` without the volume it shares with another or `None` if nothing is
    /// left of it.
    pub(crate) fn subtract(&self, other: &Self) -> Result<Option<Self>, Failure> {
        combine(self, other, Operation::Subtract)
    }

    /// Return the volume this `Solid` shares with another or `None` if they do not overlap.
    pub(crate) fn intersect(&self, other: &Self) -> Result<Option<Self>, Failure> {
        combine(self, other, Operation::Intersect)
    }
}

/// Combine two solids by deciding for every face which part of it bounds the result.
///
/// A location on a face of one solid is inside the other solid if the other solid is present
/// right above and right below it. If it is present on one side only, both solids have a face
/// there. These parts are taken from the first solid, so they do not end up in the result twice.
fn combine(first: &Solid, second: &Solid, operation: Operation) -> Result<Option<Solid>, Failure> {
    let mut faces: Vec<(Chart, Region)> = vec![];

    for face in first.faces() {
        let Some((chart, region)) = first.face_region(face) else {
            continue;
        };
        let focus = first.focus(face, &region);
        // above a face is outside of its own solid and below is inside
        let above = second.section_near(&chart, focus.as_ref(), Beside::Above)?;
        let below = second.section_near(&chart, focus.as_ref(), Beside::Below)?;
        let kept = match operation {
            Operation::Add => without(Some(region), above),
            Operation::Subtract => without(Some(region), below),
            Operation::Intersect => overlap(Some(region), below),
        };
        faces.extend(kept.map(|region| (chart, region)));
    }

    for face in second.faces() {
        let Some((chart, region)) = second.face_region(face) else {
            continue;
        };
        let focus = second.focus(face, &region);
        let above = first.section_near(&chart, focus.as_ref(), Beside::Above)?;
        let below = first.section_near(&chart, focus.as_ref(), Beside::Below)?;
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
            let behind = chart.seen_from_behind().ok_or(Failure::Unsupported)?;
            faces.push((behind, region.seen_from_behind()));
        } else {
            faces.push((chart, region));
        }
    }

    if faces.is_empty() {
        return Ok(None);
    }
    Solid::from_faces(&faces).map(Some).map_err(Failure::Broken)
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

    use core::f64::consts::PI;

    use super::*;
    use crate::{Axis, IntoAngle, IntoLength, Path, Plane, Point, point};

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

    type Outcome = Result<Option<Solid>, Failure>;

    fn volume(solid: &Outcome) -> f64 {
        match solid {
            Ok(Some(solid)) => {
                assert_eq!(solid.validate(), Ok(()));
                solid.volume().get::<cubic_meter>()
            }
            Ok(None) => 0.,
            Err(failure) => panic!("{failure:?}"),
        }
    }

    fn face_count(solid: &Outcome) -> usize {
        solid.clone().unwrap().unwrap().faces().len()
    }

    fn cylinder(radius: f64, bottom: f64, top: f64) -> Solid {
        Solid::cylinder(radius.m(), (top - bottom).m())
            .unwrap()
            .translated(point!(0.m(), 0.m(), ((top + bottom) / 2.).m()))
    }

    fn sphere(radius: f64, x: f64) -> Solid {
        Solid::sphere(radius.m())
            .unwrap()
            .translated(point!(x.m(), 0.m(), 0.m()))
    }

    fn block() -> Solid {
        cuboid([-1.; 3], [1.; 3])
    }

    fn center(solid: &Outcome) -> Point<3> {
        solid.clone().unwrap().unwrap().center()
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
        assert_eq!(cube().intersect(&other), Ok(None));
        assert_relative_eq!(volume(&cube().subtract(&other)), 1.);
    }

    #[test]
    fn touching_in_part_of_a_face() {
        let other = cuboid([1., 0.5, 0.5], [2., 1.5, 1.5]);
        assert_relative_eq!(volume(&cube().add(&other)), 2.);
        assert_eq!(cube().intersect(&other), Ok(None));
        assert_relative_eq!(volume(&cube().subtract(&other)), 1.);
    }

    #[test]
    fn touching_in_an_edge() {
        let other = cuboid([1., 1., 0.], [2., 2., 1.]);
        assert_relative_eq!(volume(&cube().add(&other)), 2.);
        assert_eq!(cube().intersect(&other), Ok(None));
        assert_relative_eq!(volume(&cube().subtract(&other)), 1.);
    }

    #[test]
    fn disjoint() {
        let other = cuboid([5., 0., 0.], [6., 1., 1.]);
        let both = cube().add(&other);
        assert_relative_eq!(volume(&both), 2.);
        assert_eq!(face_count(&both), 12);
        assert_eq!(cube().intersect(&other), Ok(None));
        assert_relative_eq!(volume(&cube().subtract(&other)), 1.);
    }

    #[test]
    fn contained() {
        let outer = cuboid([-1.; 3], [1.; 3]);
        let inner = cuboid([-0.5; 3], [0.5; 3]);
        assert_relative_eq!(volume(&outer.add(&inner)), 8.);
        assert_relative_eq!(volume(&outer.intersect(&inner)), 1.);
        assert_relative_eq!(volume(&inner.intersect(&outer)), 1.);
        assert_eq!(inner.subtract(&outer), Ok(None));
        // the inner cube becomes a void
        let hollow = outer.subtract(&inner);
        assert_relative_eq!(volume(&hollow), 7., max_relative = 1e-14);
        assert_eq!(face_count(&hollow), 12);
    }

    #[test]
    fn identical() {
        assert_relative_eq!(volume(&cube().add(&cube())), 1.);
        assert_relative_eq!(volume(&cube().intersect(&cube())), 1.);
        assert_eq!(cube().subtract(&cube()), Ok(None));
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
        assert_eq!(face_count(&drilled), 10);
    }

    #[test]
    fn cut_into_two_bodies() {
        let bar = cuboid([0., 0., 0.], [3., 1., 1.]);
        let cutter = cuboid([1., -1., -1.], [2., 2., 2.]);
        let pieces = bar.subtract(&cutter);
        assert_relative_eq!(volume(&pieces), 2.);
        assert_eq!(face_count(&pieces), 12);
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
        let remainder = cube().subtract(&other).unwrap().unwrap();
        assert_relative_eq!(volume(&remainder.add(&other)), 1.875);
        assert_relative_eq!(
            volume(&remainder.add(&other).unwrap().unwrap().intersect(&cube())),
            1.
        );
        assert_eq!(remainder.intersect(&other), Ok(None));
    }

    #[test]
    fn millimeter_scale() {
        let small = cuboid([0.; 3], [0.001; 3]);
        let other = cuboid([0.0005; 3], [0.0015; 3]);
        assert_relative_eq!(volume(&small.add(&other)), 1.875e-9, max_relative = 1e-9);
    }

    #[test]
    fn round_hole_through_a_block() {
        let drilled = block().subtract(&cylinder(0.5, -2., 2.));
        assert_relative_eq!(volume(&drilled), 8. - PI / 2., max_relative = 1e-12);
        assert_eq!(face_count(&drilled), 8);
        assert_abs_diff_eq!(center(&drilled), point!(0, 0, 0), epsilon = 1e-12);
    }

    #[test]
    fn round_pocket_flush_with_a_face() {
        let pocket = block().subtract(&cylinder(0.5, 0., 1.));
        assert_relative_eq!(volume(&pocket), 8. - PI / 4., max_relative = 1e-12);
        let deeper = block().subtract(&cylinder(0.5, 0., 3.));
        assert_relative_eq!(volume(&deeper), 8. - PI / 4., max_relative = 1e-12);
        assert_abs_diff_eq!(center(&pocket), center(&deeper), epsilon = 1e-12);
    }

    #[test]
    fn stud_on_a_block() {
        let stud = cylinder(0.5, 1., 2.);
        assert_relative_eq!(
            volume(&block().add(&stud)),
            8. + PI / 4.,
            max_relative = 1e-12
        );
        assert_relative_eq!(
            volume(&stud.add(&block())),
            8. + PI / 4.,
            max_relative = 1e-12
        );
        assert_eq!(block().intersect(&stud), Ok(None));
        // partly sunk into the block
        let sunk = cylinder(0.5, 0., 2.);
        assert_relative_eq!(
            volume(&block().add(&sunk)),
            8. + PI / 4.,
            max_relative = 1e-12
        );
        assert_relative_eq!(
            volume(&block().intersect(&sunk)),
            PI / 4.,
            max_relative = 1e-12
        );
        assert_relative_eq!(
            volume(&sunk.subtract(&block())),
            PI / 4.,
            max_relative = 1e-12
        );
    }

    #[test]
    fn cylinder_that_touches_the_sides_of_a_block() {
        let fitting = cylinder(1., -1., 1.);
        assert_relative_eq!(
            volume(&block().subtract(&fitting)),
            8. - 2. * PI,
            max_relative = 1e-12
        );
        assert_relative_eq!(
            volume(&block().intersect(&fitting)),
            2. * PI,
            max_relative = 1e-12
        );
        assert_relative_eq!(volume(&block().add(&fitting)), 8., max_relative = 1e-12);
        assert_eq!(fitting.subtract(&block()), Ok(None));
    }

    #[test]
    fn cylinders_around_the_same_axis() {
        let (wide, narrow) = (cylinder(1., -1., 1.), cylinder(0.5, -1., 1.));
        let tube = wide.subtract(&narrow);
        assert_relative_eq!(volume(&tube), 1.5 * PI, max_relative = 1e-12);
        assert_eq!(face_count(&tube), 6);
        assert_relative_eq!(volume(&wide.add(&narrow)), 2. * PI, max_relative = 1e-12);
        assert_relative_eq!(
            volume(&wide.intersect(&narrow)),
            0.5 * PI,
            max_relative = 1e-12
        );
        assert_eq!(narrow.subtract(&wide), Ok(None));
        // the tube can be filled again
        let filled = tube.unwrap().unwrap().add(&narrow);
        assert_relative_eq!(volume(&filled), 2. * PI, max_relative = 1e-12);

        // cylinders of the same width that overlap along their axis
        let higher = cylinder(1., 0., 3.);
        assert_relative_eq!(volume(&wide.add(&higher)), 4. * PI, max_relative = 1e-12);
        assert_relative_eq!(volume(&wide.intersect(&higher)), PI, max_relative = 1e-12);
        assert_relative_eq!(volume(&wide.subtract(&higher)), PI, max_relative = 1e-12);
    }

    #[test]
    fn cylinders_side_by_side() {
        let (left, right) = (cylinder(1., -1., 1.), cylinder(1., -1., 1.));
        let right = right.translated(point!(1.m(), 0.m(), 0.m()));
        // two circles that pass through the center of each other
        let shared = 2. * PI / 3. - f64::sqrt(3.) / 2.;
        assert_relative_eq!(
            volume(&left.intersect(&right)),
            2. * shared,
            max_relative = 1e-12
        );
        assert_relative_eq!(
            volume(&left.add(&right)),
            2. * (2. * PI - shared),
            max_relative = 1e-12
        );
        assert_relative_eq!(
            volume(&left.subtract(&right)),
            2. * (PI - shared),
            max_relative = 1e-12
        );
    }

    #[test]
    fn eighth_of_a_sphere() {
        let eighth = sphere(1., 0.).intersect(&cuboid([0.; 3], [2.; 3]));
        assert_relative_eq!(volume(&eighth), PI / 6., max_relative = 1e-12);
        assert_abs_diff_eq!(
            center(&eighth),
            point!(0.375.m(), 0.375.m(), 0.375.m()),
            epsilon = 1e-12
        );
        assert_eq!(face_count(&eighth), 4);
        let rest = sphere(1., 0.).subtract(&cuboid([0.; 3], [2.; 3]));
        assert_relative_eq!(volume(&rest), 7. * PI / 6., max_relative = 1e-12);
        let both = cuboid([0.; 3], [2.; 3]).add(&sphere(1., 0.));
        assert_relative_eq!(volume(&both), 8. + 7. * PI / 6., max_relative = 1e-12);
    }

    #[test]
    fn half_of_a_sphere() {
        // the cut does not follow the edge between the halves the sphere is made of
        let half = sphere(1., 0.).intersect(&cuboid([0., -2., -2.], [2., 2., 2.]));
        assert_relative_eq!(volume(&half), 2. * PI / 3., max_relative = 1e-12);
        assert_abs_diff_eq!(
            center(&half),
            point!(0.375.m(), 0.m(), 0.m()),
            epsilon = 1e-12
        );
        let upper = sphere(1., 0.).intersect(&cuboid([-2., -2., 0.], [2., 2., 2.]));
        assert_relative_eq!(volume(&upper), 2. * PI / 3., max_relative = 1e-12);
        assert_abs_diff_eq!(
            center(&upper),
            point!(0.m(), 0.m(), 0.375.m()),
            epsilon = 1e-12
        );
    }

    #[test]
    fn overlapping_spheres() {
        let (left, right) = (sphere(1., 0.), sphere(1., 1.));
        let lens = left.intersect(&right);
        assert_relative_eq!(volume(&lens), 5. * PI / 12., max_relative = 1e-12);
        assert_abs_diff_eq!(
            center(&lens),
            point!(0.5.m(), 0.m(), 0.m()),
            epsilon = 1e-12
        );
        assert_relative_eq!(
            volume(&left.add(&right)),
            9. * PI / 4.,
            max_relative = 1e-12
        );
        assert_relative_eq!(
            volume(&left.subtract(&right)),
            11. * PI / 12.,
            max_relative = 1e-12
        );
    }

    #[test]
    fn sphere_inside_a_block() {
        let ball = sphere(0.5, 0.);
        assert_relative_eq!(
            volume(&block().intersect(&ball)),
            PI / 6.,
            max_relative = 1e-12
        );
        assert_relative_eq!(
            volume(&ball.intersect(&block())),
            PI / 6.,
            max_relative = 1e-12
        );
        assert_relative_eq!(volume(&block().add(&ball)), 8., max_relative = 1e-12);
        assert_eq!(ball.subtract(&block()), Ok(None));
        let hollow = block().subtract(&ball);
        assert_relative_eq!(volume(&hollow), 8. - PI / 6., max_relative = 1e-12);
        assert_eq!(face_count(&hollow), 8);
        // a sphere that touches all sides of the block
        let fitting = sphere(1., 0.);
        assert_relative_eq!(
            volume(&block().subtract(&fitting)),
            8. - 4. * PI / 3.,
            max_relative = 1e-12
        );
        assert_relative_eq!(
            volume(&fitting.intersect(&block())),
            4. * PI / 3.,
            max_relative = 1e-12
        );
    }

    #[test]
    fn identical_round_solids() {
        for solid in [sphere(1., 0.), cylinder(1., -1., 1.)] {
            let size = solid.volume().get::<cubic_meter>();
            assert_relative_eq!(volume(&solid.add(&solid)), size, max_relative = 1e-12);
            assert_relative_eq!(volume(&solid.intersect(&solid)), size, max_relative = 1e-12);
            assert_eq!(solid.subtract(&solid), Ok(None));
        }
    }

    #[test]
    fn disjoint_round_solids() {
        let (left, right) = (sphere(1., 0.), sphere(1., 5.));
        assert_relative_eq!(
            volume(&left.add(&right)),
            8. * PI / 3.,
            max_relative = 1e-12
        );
        assert_eq!(left.intersect(&right), Ok(None));
        assert_relative_eq!(
            volume(&left.subtract(&right)),
            4. * PI / 3.,
            max_relative = 1e-12
        );
    }

    #[test]
    fn sphere_around_a_cylinder() {
        // the sphere closes the cylinder with a round cap on both ends
        let capped = cylinder(1., -3., 3.).intersect(&sphere(2., 0.));
        let expected = 4. * PI / 3. * (8. - 3. * f64::sqrt(3.));
        assert_relative_eq!(volume(&capped), expected, max_relative = 1e-12);
        assert_eq!(face_count(&capped), 4);
        let ring = sphere(2., 0.).subtract(&cylinder(1., -3., 3.));
        assert_relative_eq!(
            volume(&ring),
            32. * PI / 3. - expected,
            max_relative = 1e-12
        );
    }

    #[test]
    fn round_results_can_be_combined_again() {
        let drilled = block().subtract(&cylinder(0.5, -2., 2.)).unwrap().unwrap();
        let halved = drilled.intersect(&cuboid([0., -2., -2.], [2., 2., 2.]));
        assert_relative_eq!(volume(&halved), 4. - PI / 4., max_relative = 1e-12);
        let plugged = drilled.add(&cylinder(0.5, -1., 1.));
        assert_relative_eq!(volume(&plugged), 8., max_relative = 1e-12);
        let moved = drilled
            .rotated_around(Axis::<3>::x(), 90.deg())
            .translated(point!(0.m(), 0.m(), 2.m()));
        assert_relative_eq!(volume(&drilled.add(&moved)), 16. - PI, max_relative = 1e-12);
    }

    #[test]
    fn millimeter_scale_round_solids() {
        let plate = cuboid([-0.008, -0.008, 0.], [0.008, 0.008, 0.0096]);
        let stud = Solid::cylinder(2.4.mm(), 1.6.mm())
            .unwrap()
            .translated(point!(4.mm(), 4.mm(), 10.4.mm()));
        let expected = 0.016 * 0.016 * 0.0096 + PI * 0.0024 * 0.0024 * 0.0016;
        assert_relative_eq!(volume(&plate.add(&stud)), expected, max_relative = 1e-9);
    }

    #[test]
    fn thin_cylinder_through_a_wide_one() {
        let upright = cylinder(1., -2., 2.);
        let thin = cylinder(0.5, -2., 2.).rotated_around(Axis::<3>::x(), 90.deg());
        // the integral of the lengths of the lines along the thin cylinder inside the other
        let shared = 1.520039988172892;
        assert_relative_eq!(
            volume(&upright.intersect(&thin)),
            shared,
            max_relative = 1e-9
        );
        assert_relative_eq!(
            volume(&thin.intersect(&upright)),
            shared,
            max_relative = 1e-9
        );
        assert_relative_eq!(
            volume(&upright.subtract(&thin)),
            4. * PI - shared,
            max_relative = 1e-9
        );
        assert_relative_eq!(
            volume(&thin.subtract(&upright)),
            PI - shared,
            max_relative = 1e-9
        );
        assert_relative_eq!(
            volume(&upright.add(&thin)),
            5. * PI - shared,
            max_relative = 1e-9
        );

        let beside = thin.translated(point!(0.25.m(), 0.m(), 0.m()));
        assert_relative_eq!(
            volume(&upright.intersect(&beside)),
            1.4640568123157667,
            max_relative = 1e-9
        );
    }

    #[test]
    fn cylinders_that_dip_into_each_other() {
        let upright = cylinder(1., -2., 2.);
        let lying = cylinder(1., -2., 2.).rotated_around(Axis::<3>::x(), 90.deg());
        for x in [0.5, 1., 1.5] {
            let beside = lying.translated(point!(x.m(), 0.m(), 0.m()));
            assert_volumes_add_up(&upright, &beside, "");
            assert!(volume(&upright.intersect(&beside)) > 0.01);
        }
        let tilted = cylinder(0.75, -3., 3.)
            .rotated_around(Axis::<3>::x(), 60.deg())
            .translated(point!(0.5.m(), 0.m(), 0.m()));
        assert_volumes_add_up(&upright, &tilted, "");
        assert!(volume(&upright.intersect(&tilted)) > 0.01);
    }

    #[test]
    fn cylinder_through_a_sphere_beside_its_center() {
        let ball = sphere(2., 0.5);
        let rod = cylinder(1., -3., 3.);
        // the integral of the lengths of the lines along the cylinder inside the sphere
        let shared = 11.278597393070818;
        assert_relative_eq!(volume(&ball.intersect(&rod)), shared, max_relative = 1e-9);
        assert_relative_eq!(volume(&rod.intersect(&ball)), shared, max_relative = 1e-9);
        assert_relative_eq!(
            volume(&ball.subtract(&rod)),
            32. / 3. * PI - shared,
            max_relative = 1e-9
        );
        assert_relative_eq!(
            volume(&rod.add(&ball)),
            32. / 3. * PI + 6. * PI - shared,
            max_relative = 1e-9
        );
    }

    #[test]
    fn cylinder_that_dips_into_a_sphere() {
        let rod = cylinder(1., -2., 2.);
        for (radius, x) in [(1., 1.), (0.5, 1.2), (1.5, 2.), (2., 2.5)] {
            let ball = sphere(radius, x);
            assert_volumes_add_up(&rod, &ball, "");
            assert!(volume(&rod.intersect(&ball)) > 0.01);
        }
    }

    #[test]
    fn solids_with_crossings_can_be_combined_again() {
        let upright = cylinder(1., -2., 2.);
        let thin = cylinder(0.5, -2., 2.).rotated_around(Axis::<3>::x(), 90.deg());
        let drilled = upright.subtract(&thin).unwrap().unwrap();
        // the hole is closed again
        assert_relative_eq!(
            volume(&drilled.add(&thin)),
            5. * PI - 1.520039988172892,
            max_relative = 1e-9
        );
        // half of it is cut away
        let half = drilled.intersect(&cuboid([-2., 0., -3.], [2., 2., 3.]));
        assert_relative_eq!(
            volume(&half),
            (4. * PI - 1.520039988172892) / 2.,
            max_relative = 1e-9
        );
        // another hole across the first one
        let across = cylinder(0.25, -2., 2.).rotated_around(Axis::<3>::y(), 90.deg());
        assert_volumes_add_up(&drilled, &across, "");

        let moved = drilled
            .rotated_around(Axis::<3>::y(), 30.deg())
            .translated(point!(1.m(), 2.m(), 3.m()))
            .scaled(point!(0, 0, 0), -2.);
        assert_eq!(moved.validate(), Ok(()));
        assert_relative_eq!(
            moved.volume().get::<cubic_meter>(),
            (4. * PI - 1.520039988172892) * 8.,
            max_relative = 1e-9
        );
    }

    #[test]
    fn surfaces_that_touch_in_a_point_are_not_supported() {
        let upright = cylinder(1., -2., 2.);
        // the sphere touches the far side of the cylinder from inside
        let ball = sphere(2., 1.);
        assert_eq!(upright.intersect(&ball), Err(Failure::Unsupported));
        // the thin cylinder touches the wall of the wide one from inside
        let thin = cylinder(0.5, -2., 2.)
            .rotated_around(Axis::<3>::x(), 90.deg())
            .translated(point!(0.5.m(), 0.m(), 0.m()));
        assert_eq!(upright.intersect(&thin), Err(Failure::Unsupported));
    }

    /// A large block whose top is tilted around the y-axis and passes the z-axis at a height.
    fn tilted_block(slope: f64, height: f64) -> Solid {
        cuboid([-5., -5., -10.], [5., 5., 0.])
            .rotated_around(Axis::<3>::y(), -slope.atan().rad())
            .translated(point!(0.m(), 0.m(), height.m()))
    }

    #[test]
    fn rod_with_a_slanted_end() {
        let rod = cylinder(1., 0., 4.);
        let block = tilted_block(-0.5, 2.);
        let slanted = rod.intersect(&block);
        assert_relative_eq!(volume(&slanted), 2. * PI, max_relative = 1e-10);
        let center = slanted.unwrap().unwrap().center();
        assert_abs_diff_eq!(
            center,
            point!(-0.0625.m(), 0.m(), 1.015625.m()),
            epsilon = 1e-10
        );
        assert_relative_eq!(
            volume(&block.intersect(&rod)),
            2. * PI,
            max_relative = 1e-10
        );
        assert_relative_eq!(volume(&rod.subtract(&block)), 2. * PI, max_relative = 1e-10);
        assert_relative_eq!(
            volume(&block.subtract(&rod)),
            1000. - 2. * PI,
            max_relative = 1e-10
        );
        assert_relative_eq!(
            volume(&rod.add(&block)),
            1000. + 2. * PI,
            max_relative = 1e-10
        );
    }

    #[test]
    fn rod_with_a_roof() {
        let rod = cylinder(1., 0., 4.);
        let slanted = rod.intersect(&tilted_block(-0.5, 2.)).unwrap().unwrap();
        let roofed = slanted.intersect(&tilted_block(0.5, 2.));
        assert_relative_eq!(volume(&roofed), 2. * PI - 2. / 3., max_relative = 1e-10);
        let cut_off = slanted.subtract(&tilted_block(0.5, 2.));
        assert_relative_eq!(volume(&cut_off), 2. / 3., max_relative = 1e-10);
    }

    #[test]
    fn tilted_hole_through_a_block() {
        let drill = cylinder(0.5, -3., 3.).rotated_around(Axis::<3>::y(), 15.deg());
        let removed = PI * 0.25 * 2. / 15f64.to_radians().cos();
        assert_relative_eq!(
            volume(&block().subtract(&drill)),
            8. - removed,
            max_relative = 1e-10
        );
        assert_relative_eq!(
            volume(&block().intersect(&drill)),
            removed,
            max_relative = 1e-10
        );
        assert_relative_eq!(
            volume(&drill.intersect(&block())),
            removed,
            max_relative = 1e-10
        );
        assert_volumes_add_up(&block(), &drill, "");
    }

    #[test]
    fn crossing_cylinders_of_the_same_size() {
        let upright = cylinder(1., -3., 3.);
        let lying = upright.rotated_around(Axis::<3>::x(), 90.deg());
        assert_relative_eq!(
            volume(&upright.intersect(&lying)),
            16. / 3.,
            max_relative = 1e-10
        );
        assert_relative_eq!(
            volume(&upright.add(&lying)),
            12. * PI - 16. / 3.,
            max_relative = 1e-10
        );
        assert_relative_eq!(
            volume(&upright.subtract(&lying)),
            6. * PI - 16. / 3.,
            max_relative = 1e-10
        );

        let leaning = upright.rotated_around(Axis::<3>::x(), 60.deg());
        let shared = 16. / (3. * 60f64.to_radians().sin());
        assert_relative_eq!(
            volume(&upright.intersect(&leaning)),
            shared,
            max_relative = 1e-10
        );
        assert_volumes_add_up(&upright, &leaning, "");
    }

    #[test]
    fn volumes_add_up_for_tilted_solids_that_meet_in_edges_and_corners() {
        let rod = cylinder(1., -1., 1.);
        let thin = cylinder(0.5, -0.75, 0.75);
        let cases = [
            // the axis passes through an edge of the block
            (block(), &thin, 15., [-1., 0., 1.]),
            (block(), &rod, 45., [0.5, 0., 0.5]),
            // the ends of the cylinder touch the top of the block
            (block(), &rod, 45., [0., 0., 1.]),
            (block(), &rod, 15., [0., 0., 0.5]),
            (rod.clone(), &rod, 45., [0.5, 0., 1.]),
            (rod.clone(), &rod, 45., [-1., 0., 0.]),
        ];
        for (first, second, angle, [x, y, z]) in cases {
            let moved = second
                .rotated_around(Axis::<3>::y(), angle.deg())
                .translated(point!(x.m(), y.m(), z.m()));
            assert!(first.intersect(&moved).is_ok());
            assert_volumes_add_up(&first, &moved, &format!("{angle} at {x}, {y}, {z}"));
        }
    }

    #[test]
    fn volumes_add_up_for_tilted_solids_in_many_positions() {
        let fixed = [
            ("block", block()),
            ("cylinder", cylinder(1., -1., 1.)),
            ("sphere", sphere(1., 0.)),
        ];
        let moving = [
            ("block", cuboid([-0.5; 3], [0.5; 3])),
            ("cylinder", cylinder(0.5, -0.75, 0.75)),
            ("same cylinder", cylinder(1., -1., 1.)),
            ("long cylinder", cylinder(1., -3., 3.)),
        ];
        let mut supported = 0;
        for (name, first) in &fixed {
            for (other_name, second) in &moving {
                for angle in [15., 45., 90.] {
                    for x in [-1., 0., 0.5] {
                        for z in [0., 0.5, 1.] {
                            let moved = second
                                .rotated_around(Axis::<3>::y(), angle.deg())
                                .translated(point!(x.m(), 0.m(), z.m()));
                            let case = format!("{name}, {other_name} by {angle} at {x}, 0, {z}");
                            if first.intersect(&moved) != Err(Failure::Unsupported) {
                                supported += 1;
                            }
                            assert_volumes_add_up(first, &moved, &case);
                        }
                    }
                }
            }
        }
        assert!(supported > 100);
    }

    #[test]
    fn crossing_cylinders_at_millimeter_scale() {
        let upright = Solid::cylinder(1.mm(), 6.mm()).unwrap();
        let lying = upright.rotated_around(Axis::<3>::x(), 90.deg());
        assert_relative_eq!(
            volume(&upright.intersect(&lying)),
            16. / 3. * 1e-9,
            max_relative = 1e-9
        );
    }

    #[test]
    fn brick_with_studs_and_a_tube() {
        let mm = |x: f64, y: f64, z: f64| point!(x.mm(), y.mm(), z.mm());
        let block = Solid::cuboid(mm(-8., -8., -4.8), 16.mm(), 16.mm(), 9.6.mm()).unwrap();
        let stud = Solid::cylinder(2.4.mm(), 1.6.mm())
            .unwrap()
            .translated(mm(4., 4., 5.6));
        let studs = (1..4).fold(stud.clone(), |studs, turn| {
            let next = stud.rotated_around(Axis::<3>::z(), 90.deg() * turn as f64);
            studs.add(&next).unwrap().unwrap()
        });
        let cavity = Solid::cuboid(mm(-7.4, -7.4, -5.4), 14.8.mm(), 14.8.mm(), 9.6.mm()).unwrap();
        let tube = Solid::cylinder(3.25.mm(), 8.4.mm())
            .unwrap()
            .subtract(&Solid::cylinder(2.95.mm(), 8.4.mm()).unwrap())
            .unwrap()
            .unwrap();

        let with_studs = block.add(&studs).unwrap().unwrap();
        let hollow = with_studs.subtract(&cavity).unwrap().unwrap();
        let brick = hollow.add(&tube);

        let expected = 16. * 16. * 9.6 + 4. * PI * 2.4 * 2.4 * 1.6 - 14.8 * 14.8 * 9.
            + PI / 4. * (6.5 * 6.5 - 5.9 * 5.9) * 8.4;
        assert_relative_eq!(volume(&brick) * 1e9, expected, max_relative = 1e-9);
    }

    #[test]
    fn hinge_with_holes() {
        let profile = Path::at(point!(0, 0))
            .line_by(0.m(), 1.m())
            .line_by(3.5.m(), 0.m())
            .arc_by(1.m(), 90.deg())
            .line_by(0.m(), 1.5.m())
            .arc_by(-3.5.m(), 180.deg())
            .line_by(0.m(), -1.5.m())
            .arc_by(1.m(), 90.deg())
            .line_by(3.5.m(), 0.m())
            .line_by(0.m(), -1.m())
            .close();
        let body = Solid::extrusion(&profile.areas().unwrap(), Plane::yz(), 7.m())
            .unwrap()
            .translated(point!(-3.5.m(), -8.m(), 0.m()));
        let hinge_hole = Solid::cylinder(2.5.m(), 8.m())
            .unwrap()
            .rotated_around(Axis::<3>::y(), 90.deg())
            .translated(point!(0.m(), 0.m(), 3.5.m()));
        let mount_hole = Solid::cylinder(0.5.m(), 2.m()).unwrap();

        let mut hinge = body.subtract(&hinge_hole).unwrap().unwrap();
        for (x, y) in [(2.5, 7.), (2.5, -7.), (-2.5, 7.), (-2.5, -7.)] {
            let hole = mount_hole.translated(point!(x.m(), y.m(), 0.5.m()));
            hinge = hinge.subtract(&hole).unwrap().unwrap();
        }

        let profile_area = 16. + 2. * (1. - PI / 4.) + 7. * 2.5 + PI * 3.5 * 3.5 / 2.;
        let expected = 7. * profile_area - 7. * PI * 2.5 * 2.5 - 4. * PI * 0.5 * 0.5;
        assert_relative_eq!(
            volume(&Ok(Some(hinge.clone()))),
            expected,
            max_relative = 1e-9
        );
        let center = hinge.center();
        assert_abs_diff_eq!(center.x().value, 0., epsilon = 1e-9);
        assert_abs_diff_eq!(center.y().value, 0., epsilon = 1e-9);
    }

    #[test]
    fn rounded_end_of_a_bar() {
        // the cylinder touches the sides of the bar where they end
        let bar = cuboid([-1., -0.5, 0.], [1., 0.5, 1.]);
        let end = cylinder(0.5, 0., 1.).translated(point!(1.m(), 0.m(), 0.m()));
        assert_relative_eq!(volume(&bar.add(&end)), 2. + PI / 8., max_relative = 1e-12);
        assert_relative_eq!(volume(&end.add(&bar)), 2. + PI / 8., max_relative = 1e-12);
        assert_relative_eq!(volume(&bar.intersect(&end)), PI / 8., max_relative = 1e-12);
        assert_relative_eq!(volume(&end.intersect(&bar)), PI / 8., max_relative = 1e-12);
        assert_relative_eq!(
            volume(&bar.subtract(&end)),
            2. - PI / 8.,
            max_relative = 1e-12
        );
        assert_relative_eq!(volume(&end.subtract(&bar)), PI / 8., max_relative = 1e-12);
    }

    #[test]
    fn spheres_that_meet_at_a_right_angle() {
        let other = sphere(0.75, 0.).translated(point!(1.25.m(), 0.m(), 0.m()));
        assert_volumes_add_up(&sphere(1., 0.), &other, "");
    }

    #[test]
    fn same_round_solids_with_faces_that_end_in_different_places() {
        let ball = sphere(1., 0.);
        let turned_ball = ball.rotated_around(Axis::<3>::x(), 37.deg());
        assert_relative_eq!(
            volume(&ball.intersect(&turned_ball)),
            4. * PI / 3.,
            max_relative = 1e-12
        );
        assert_relative_eq!(
            volume(&ball.add(&turned_ball)),
            4. * PI / 3.,
            max_relative = 1e-12
        );
        assert_eq!(ball.subtract(&turned_ball), Ok(None));

        let rod = cylinder(1., -1., 1.);
        let turned_rod = rod.rotated_around(Axis::<3>::z(), 30.deg());
        assert_relative_eq!(
            volume(&rod.intersect(&turned_rod)),
            2. * PI,
            max_relative = 1e-12
        );
        assert_relative_eq!(volume(&rod.add(&turned_rod)), 2. * PI, max_relative = 1e-12);
        assert_eq!(rod.subtract(&turned_rod), Ok(None));
    }

    #[test]
    fn sphere_and_a_block_with_a_corner_inside() {
        let ball = sphere(1., 0.);
        let block = cuboid([0.25; 3], [1.25; 3]);
        assert_volumes_add_up(&ball, &block, "");
        let shared = volume(&ball.intersect(&block));
        assert!(shared > 0.05 && shared < 0.5);
    }

    #[test]
    fn volumes_add_up_for_crossings_in_many_positions() {
        let fixed = [
            ("cylinder", cylinder(1., -1., 1.)),
            ("sphere", sphere(1., 0.)),
        ];
        let moving = [
            ("thin cylinder", cylinder(0.5, -2., 2.)),
            ("cylinder", cylinder(0.75, -0.5, 1.5)),
            ("sphere", sphere(0.6, 0.)),
        ];
        let mut supported = 0;
        for (name, first) in &fixed {
            for (other_name, second) in &moving {
                for angle in [30., 90.] {
                    for x in [0., 0.8] {
                        for y in [0., 0.4] {
                            for z in [0., 0.5] {
                                let moved = second
                                    .rotated_around(Axis::<3>::x(), angle.deg())
                                    .translated(point!(x.m(), y.m(), z.m()));
                                let case =
                                    format!("{name}, {other_name} by {angle} at {x}, {y}, {z}");
                                if first.intersect(&moved) != Err(Failure::Unsupported) {
                                    supported += 1;
                                }
                                assert_volumes_add_up(first, &moved, &case);
                            }
                        }
                    }
                }
            }
        }
        assert!(supported > 80);
    }

    /// Assert that the volumes of the combinations of two solids fit together.
    fn assert_volumes_add_up(first: &Solid, second: &Solid, case: &str) {
        let (both, shared) = (first.add(second), first.intersect(second));
        let (left, right) = (first.subtract(second), second.subtract(first));
        if [&both, &shared, &left, &right].contains(&&Err(Failure::Unsupported)) {
            return;
        }
        let (size, other_size) = (
            volume(&Ok(Some(first.clone()))),
            volume(&Ok(Some(second.clone()))),
        );
        let shared = volume(&shared);
        assert!(
            shared > -1e-9 && shared < size.min(other_size) + 1e-9,
            "{case}"
        );
        assert_abs_diff_eq!(volume(&both), size + other_size - shared, epsilon = 1e-9);
        assert_abs_diff_eq!(volume(&left), size - shared, epsilon = 1e-9);
        assert_abs_diff_eq!(volume(&right), other_size - shared, epsilon = 1e-9);
    }

    #[test]
    fn volumes_add_up_for_solids_in_many_positions() {
        let fixed = [
            ("block", block()),
            ("cylinder", cylinder(1., -1., 1.)),
            ("sphere", sphere(1., 0.)),
        ];
        let moving = [
            ("block", cuboid([-0.5; 3], [0.5; 3])),
            ("cylinder", cylinder(0.5, -0.75, 0.75)),
            ("wide cylinder", cylinder(1., -0.5, 0.5)),
            ("sphere", sphere(0.75, 0.)),
            ("same sphere", sphere(1., 0.)),
        ];
        let offsets = [-1.5, -1., -0.5, 0.25, 1., 1.25];
        for (name, first) in &fixed {
            for (other_name, second) in &moving {
                for x in offsets {
                    for z in [0., 0.5, 1.] {
                        let moved = second.translated(point!(x.m(), 0.m(), z.m()));
                        let case = format!("{name} and {other_name} at {x}, 0, {z}");
                        assert_volumes_add_up(first, &moved, &case);
                    }
                }
            }
        }
    }
}
