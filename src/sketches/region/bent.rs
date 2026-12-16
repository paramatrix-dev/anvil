//! Numerical methods for curves that are only known by the points along them.

use crate::Point;

/// The number of steps in which a function is searched for places where its sign changes.
const STEPS: usize = 48;

/// The positions and weights of the Gauss-Legendre quadrature with eight points on the interval
/// from -1 to 1.
const GAUSS_LEGENDRE: [(f64, f64); 8] = [
    (-0.960_289_856_497_536_3, 0.101_228_536_290_376_26),
    (-0.796_666_477_413_626_7, 0.222_381_034_453_374_48),
    (-0.525_532_409_916_329, 0.313_706_645_877_887_3),
    (-0.183_434_642_495_649_8, 0.362_683_783_378_362),
    (0.183_434_642_495_649_8, 0.362_683_783_378_362),
    (0.525_532_409_916_329, 0.313_706_645_877_887_3),
    (0.796_666_477_413_626_7, 0.222_381_034_453_374_48),
    (0.960_289_856_497_536_3, 0.101_228_536_290_376_26),
];

/// Return the positions between two limits where a smooth function is zero, in rising order.
///
/// Places where the function only touches zero count if it gets closer to zero than the
/// tolerance.
pub(crate) fn roots(function: impl Fn(f64) -> f64, from: f64, to: f64, tolerance: f64) -> Vec<f64> {
    let (low, high) = (from.min(to), from.max(to));
    if high <= low {
        return vec![];
    }
    let position = |step: usize| low + (high - low) * (step as f64 / STEPS as f64);
    // values this close to zero are not told apart from it, because their signs are left to
    // rounding errors
    let settled = |value: f64| {
        if value.abs() <= tolerance * 1e-3 {
            0.
        } else {
            value
        }
    };
    let values: Vec<f64> = (0..=STEPS)
        .map(|step| settled(function(position(step))))
        .collect();

    let mut found = vec![];
    for step in 0..STEPS {
        if values[step] * values[step + 1] < 0. {
            found.push(crossing(&function, position(step), position(step + 1)));
        }
    }
    for step in (0..=STEPS).filter(|step| values[*step] == 0.) {
        found.push(position(step));
        // the function may cross zero once more right next to a step that hits zero exactly
        for other in [step.checked_sub(1), (step < STEPS).then_some(step + 1)] {
            let Some(other) = other else {
                continue;
            };
            let beside = position(step) + (position(other) - position(step)) * 1e-6;
            if settled(function(beside)) * values[other] < 0. {
                found.push(crossing(&function, beside, position(other)));
            }
        }
    }

    // between steps, the function may dip through zero and return or only touch it
    for step in 0..=STEPS {
        let (before, after) = (step.saturating_sub(1), (step + 1).min(STEPS));
        let is_closest = values[step].abs() <= values[before].abs()
            && values[step].abs() <= values[after].abs()
            && values[before] * values[step] >= 0.
            && values[step] * values[after] >= 0.;
        if !is_closest || values[step] == 0. {
            continue;
        }
        let sign = values[step].signum();
        let (lowest, value) = minimum(
            |position| function(position) * sign,
            position(before),
            position(after),
        );
        if settled(value) < 0. {
            found.push(crossing(&function, position(before), lowest));
            found.push(crossing(&function, lowest, position(after)));
        } else if value <= tolerance {
            found.push(lowest);
        }
    }

    found.sort_by(f64::total_cmp);
    found.dedup_by(|a, b| (*a - *b).abs() <= (high - low) * 1e-12);
    // where the function hardly gets beyond zero between two positions, it only touches it
    let mut merged: Vec<f64> = vec![];
    for position in found {
        match merged.last_mut() {
            Some(last) if function((*last + position) / 2.).abs() <= tolerance => {
                *last = (*last + position) / 2.;
            }
            _ => merged.push(position),
        }
    }
    // the same holds between a position and a limit
    let is_at = |limit: f64, position: f64| {
        function((limit + position) / 2.).abs() <= tolerance && function(limit).abs() <= tolerance
    };
    if let Some(first) = merged.first_mut()
        && is_at(low, *first)
    {
        *first = low;
    }
    if let Some(last) = merged.last_mut()
        && is_at(high, *last)
    {
        *last = high;
    }
    merged.dedup();
    merged
}

/// Return the position between two positions with values of different signs where a function
/// is zero.
fn crossing(function: &impl Fn(f64) -> f64, from: f64, to: f64) -> f64 {
    let (mut low, mut high) = (from.min(to), from.max(to));
    let rises = function(high) > 0.;
    for _ in 0..100 {
        let middle = (low + high) / 2.;
        if middle <= low || middle >= high {
            break;
        }
        if (function(middle) > 0.) == rises {
            high = middle;
        } else {
            low = middle;
        }
    }
    (low + high) / 2.
}

/// Return the position between two limits where a smooth function with a single valley is
/// lowest, together with its value there.
fn minimum(function: impl Fn(f64) -> f64, from: f64, to: f64) -> (f64, f64) {
    // the values around the lowest position hardly differ, so it is found where the function
    // stops falling instead, which is where values at a distance to both sides are the same
    let stops_falling_at = |reach: f64| {
        let rise = |position: f64| function(position + reach) - function(position - reach);
        let (mut low, mut high) = (from + reach, to - reach);
        if rise(low) >= 0. {
            return None;
        }
        if rise(high) <= 0. {
            return None;
        }
        for _ in 0..100 {
            let middle = (low + high) / 2.;
            if middle <= low || middle >= high {
                break;
            }
            if rise(middle) > 0. {
                high = middle;
            } else {
                low = middle;
            }
        }
        Some((low + high) / 2.)
    };
    let reach = (to - from) * 1e-3;
    let rise = |position: f64| function(position + reach) - function(position - reach);
    if rise(from + reach) >= 0. {
        return (from, function(from));
    }
    if rise(to - reach) <= 0. {
        return (to, function(to));
    }
    // a valley that is steeper on one side shifts the result by a distance that grows with the
    // square of the reach, which is removed with the help of a second, shorter reach
    let lowest = match (stops_falling_at(reach), stops_falling_at(reach / 2.)) {
        (Some(wide), Some(narrow)) => (narrow * 4. - wide) / 3.,
        (Some(only), None) | (None, Some(only)) => only,
        (None, None) => (from + to) / 2.,
    }
    .clamp(from, to);
    (lowest, function(lowest))
}

/// Return the positions between two limits and the weights with which the values of a smooth
/// function at these positions add up to its integral.
pub(super) fn quadrature(from: f64, to: f64) -> impl Iterator<Item = (f64, f64)> {
    const PANELS: usize = 16;
    let width = (to - from) / PANELS as f64;
    (0..PANELS).flat_map(move |panel| {
        let middle = from + width * (panel as f64 + 0.5);
        GAUSS_LEGENDRE
            .iter()
            .map(move |(position, weight)| (middle + position * width / 2., weight * width / 2.))
    })
}

/// Return how fast a point moves when the position along its curve changes.
pub(super) fn velocity(point_at: impl Fn(f64) -> Point<2>, position: f64) -> Point<2> {
    const STEP: f64 = 1e-3;
    let near = point_at(position + STEP) - point_at(position - STEP);
    let far = point_at(position + 2. * STEP) - point_at(position - 2. * STEP);
    (near * 8. - far) * (1. / (12. * STEP))
}

/// Return the angle in radians by which a curve winds around a point that does not lie on it,
/// between two positions along the curve.
pub(super) fn winding(
    point_at: &impl Fn(f64) -> Point<2>,
    from: f64,
    to: f64,
    around: Point<2>,
) -> f64 {
    const PIECES: usize = 8;
    (0..PIECES)
        .map(|piece| {
            let start = from + (to - from) * (piece as f64 / PIECES as f64);
            let end = from + (to - from) * ((piece + 1) as f64 / PIECES as f64);
            winding_of_piece(
                point_at,
                (start, point_at(start)),
                (end, point_at(end)),
                around,
                48,
            )
        })
        .sum()
}

fn winding_of_piece(
    point_at: &impl Fn(f64) -> Point<2>,
    start: (f64, Point<2>),
    end: (f64, Point<2>),
    around: Point<2>,
    depth: usize,
) -> f64 {
    let middle = ((start.0 + end.0) / 2., point_at((start.0 + end.0) / 2.));
    // a piece that is small compared to its distance can not wind around the point, so it
    // turns by the same angle as the line between its ends
    let size = start.1.distance_to(middle.1) + middle.1.distance_to(end.1);
    if depth == 0 || around.distance_to(middle.1) > size * 2. {
        let (to_start, to_end) = (start.1 - around, end.1 - around);
        return to_start
            .cross(to_end)
            .value
            .atan2(to_start.dot(to_end).value);
    }
    winding_of_piece(point_at, start, middle, around, depth - 1)
        + winding_of_piece(point_at, middle, end, around, depth - 1)
}

#[cfg(test)]
mod tests {
    use core::f64::consts::{PI, TAU};

    use approx::{assert_abs_diff_eq, assert_relative_eq};

    use super::super::{Bend, Region, Segment, Side, Track};
    use super::*;
    use crate::{Dir, IntoLength, Length, core::tolerance::COINCIDENCE};

    /// The curve y = sin(x) in meters, where the position along it is x.
    #[derive(Clone, Copy, Debug, PartialEq)]
    struct Wave {
        is_seen_from_behind: bool,
    }
    impl Wave {
        fn x_of(&self, point: Point<2>) -> f64 {
            if self.is_seen_from_behind {
                -point.x().value
            } else {
                point.x().value
            }
        }
    }
    impl Bend for Wave {
        fn point_at(&self, position: f64) -> Point<2> {
            let x = if self.is_seen_from_behind {
                -position
            } else {
                position
            };
            p(x, position.sin())
        }

        fn position_of(&self, point: Point<2>, _: f64) -> Option<f64> {
            (self.distance_to(point).abs() <= COINCIDENCE).then_some(self.x_of(point))
        }

        fn distance_to(&self, point: Point<2>) -> Length {
            let x = self.x_of(point);
            (point.y() - x.sin().m()) / (1. + x.cos() * x.cos()).sqrt()
        }

        fn seen_from_behind(&self) -> Self {
            Self {
                is_seen_from_behind: !self.is_seen_from_behind,
            }
        }
    }

    const WAVE: Wave = Wave {
        is_seen_from_behind: false,
    };

    fn p(x: f64, y: f64) -> Point<2> {
        Point::<2>::new([x.m(), y.m()])
    }

    fn line(from: (f64, f64), to: (f64, f64)) -> Segment<Wave> {
        Segment::Line {
            start: p(from.0, from.1),
            end: p(to.0, to.1),
        }
    }

    fn wave(from: f64, to: f64) -> Segment<Wave> {
        Segment::Bent {
            start: WAVE.point_at(from),
            end: WAVE.point_at(to),
            bend: WAVE,
            from,
            to,
        }
    }

    /// The area between the x-axis and the first arch of the wave.
    fn arch() -> Region<Wave> {
        Region::from_pieces(vec![line((0., 0.), (PI, 0.)), wave(PI, 0.)]).unwrap()
    }

    fn rectangle(low: (f64, f64), high: (f64, f64)) -> Region<Wave> {
        Region::from_pieces(vec![
            line(low, (high.0, low.1)),
            line((high.0, low.1), high),
            line(high, (low.0, high.1)),
            line((low.0, high.1), low),
        ])
        .unwrap()
    }

    fn area(region: &Option<Region<Wave>>) -> f64 {
        region.as_ref().map_or(0., |region| region.area().value)
    }

    #[test]
    fn area_and_center_below_a_curve() {
        assert_relative_eq!(arch().area().value, 2., max_relative = 1e-11);
        assert_relative_eq!(arch().center().x().value, PI / 2., max_relative = 1e-11);
        assert_relative_eq!(arch().center().y().value, PI / 8., max_relative = 1e-11);
    }

    #[test]
    fn points_next_to_a_curve_are_on_the_right_side() {
        assert!(arch().contains(p(1.5, 0.5)));
        assert!(!arch().contains(p(1.5, 1.5)));
        assert!(!arch().contains(p(4., 0.5)));
        assert!(arch().contains(p(1., 1f64.sin() - 1e-7)));
        assert!(!arch().contains(p(1., 1f64.sin() + 1e-7)));
    }

    #[test]
    fn curve_is_cut_by_lines() {
        let low = rectangle((0., 0.), (PI, 0.5));
        let expected = 2. - 3f64.sqrt() + PI / 3.;
        assert_relative_eq!(
            area(&arch().intersect(&low)),
            expected,
            max_relative = 1e-11
        );
        assert_relative_eq!(
            area(&low.intersect(&arch())),
            expected,
            max_relative = 1e-11
        );
        assert_relative_eq!(
            area(&arch().subtract(&low)),
            2. - expected,
            max_relative = 1e-11
        );
        assert_relative_eq!(
            area(&arch().add(&low)),
            PI / 2. + 2. - expected,
            max_relative = 1e-11
        );
    }

    #[test]
    fn curve_is_cut_by_arcs() {
        let center = p(PI / 2., 0.);
        let arc = |start: Point<2>, end: Point<2>| Segment::Arc {
            start,
            end,
            center,
            counter_clockwise: true,
        };
        let (right, left) = (p(PI / 2. + 0.8, 0.), p(PI / 2. - 0.8, 0.));
        let disc = Region::from_pieces(vec![arc(right, left), arc(left, right)]).unwrap();
        // the disc reaches below the x-axis but not above the top of the arch
        assert_relative_eq!(
            area(&arch().intersect(&disc)),
            PI * 0.8 * 0.8 / 2.,
            max_relative = 1e-11
        );
        let wide = Region::from_pieces(vec![
            arc(p(PI / 2. + 1.2, 0.), p(PI / 2. - 1.2, 0.)),
            arc(p(PI / 2. - 1.2, 0.), p(PI / 2. + 1.2, 0.)),
        ])
        .unwrap();
        // the disc leaves out the ends of the arch
        let shared = 1.846_455_578_368_187_5;
        assert_relative_eq!(area(&arch().intersect(&wide)), shared, max_relative = 1e-11);
        assert_relative_eq!(
            area(&arch().subtract(&wide)),
            2. - shared,
            max_relative = 1e-10
        );
    }

    #[test]
    fn curves_that_lie_on_each_other_do_not_cross() {
        let left = Region::from_pieces(vec![
            line((0., 0.), (2., 0.)),
            line((2., 0.), (2., 2f64.sin())),
            wave(2., 0.),
        ])
        .unwrap();
        let right = Region::from_pieces(vec![
            line((1., 0.), (PI, 0.)),
            wave(PI, 1.),
            line((1., 1f64.sin()), (1., 0.)),
        ])
        .unwrap();
        let shared = 1f64.cos() - 2f64.cos();
        assert_relative_eq!(area(&left.intersect(&right)), shared, max_relative = 1e-11);
        assert_relative_eq!(area(&left.add(&right)), 2., max_relative = 1e-11);
        assert_relative_eq!(
            area(&arch().subtract(&left)),
            1. + 2f64.cos(),
            max_relative = 1e-11
        );
        assert_eq!(arch().subtract(&arch()), None);
        assert_relative_eq!(area(&arch().add(&arch())), 2., max_relative = 1e-11);
    }

    #[test]
    fn area_that_only_touches_a_curve() {
        let above = rectangle((0., 1.), (PI, 2.));
        assert_eq!(arch().intersect(&above), None);
        assert_relative_eq!(area(&arch().subtract(&above)), 2., max_relative = 1e-11);
        assert_relative_eq!(area(&arch().add(&above)), 2. + PI, max_relative = 1e-11);
    }

    #[test]
    fn pieces_of_the_same_curve_are_merged() {
        let region = Region::from_pieces(vec![
            wave(PI, 2.),
            line((0., 0.), (PI, 0.)),
            wave(1., 0.),
            wave(2., 1.),
        ])
        .unwrap();
        assert_eq!(region.segments().count(), 2);
        assert_relative_eq!(region.area().value, 2., max_relative = 1e-11);
    }

    #[test]
    fn line_is_clipped_by_a_curve() {
        let track = Track::Line {
            through: p(0., 0.5),
            direction: Dir::<2>::try_from([1., 0.]).unwrap(),
        };
        let pieces = arch().clip(track, Side::Left);
        assert_eq!(pieces.len(), 1);
        assert_relative_eq!(pieces[0].start().x().value, PI / 6., max_relative = 1e-11);
        assert_relative_eq!(
            pieces[0].end().x().value,
            5. * PI / 6.,
            max_relative = 1e-11
        );
    }

    #[test]
    fn curve_is_clipped_by_lines() {
        let track = Track::Bent {
            bend: WAVE,
            from: 0.,
            to: PI,
        };
        let pieces = rectangle((1., -1.), (2., 2.)).clip(track, Side::Left);
        let ends: Vec<f64> = pieces
            .iter()
            .flat_map(|piece| [piece.start().x().value, piece.end().x().value])
            .collect();
        assert_eq!(ends.len(), 4);
        for (end, expected) in ends.iter().zip([1., PI / 2., PI / 2., 2.]) {
            assert_relative_eq!(*end, expected, max_relative = 1e-11);
        }
    }

    #[test]
    fn curve_along_the_boundary_is_clipped_on_the_inner_side() {
        let forward = Track::Bent {
            bend: WAVE,
            from: 0.,
            to: PI,
        };
        let backward = Track::Bent {
            bend: WAVE,
            from: PI,
            to: 0.,
        };
        // the arch is on the right of its curve in the direction of rising positions
        assert_eq!(arch().clip(forward, Side::Left), vec![]);
        assert_eq!(arch().clip(forward, Side::Right).len(), 2);
        assert_eq!(arch().clip(backward, Side::Left).len(), 2);
        assert_eq!(arch().clip(backward, Side::Right), vec![]);
    }

    #[test]
    fn seen_from_behind_keeps_the_area_on_the_left() {
        let behind = arch().seen_from_behind();
        assert_relative_eq!(behind.area().value, 2., max_relative = 1e-11);
        assert!(behind.contains(p(-1.5, 0.5)));
        assert!(!behind.contains(p(1.5, 0.5)));
    }

    #[test]
    fn roots_where_the_sign_changes() {
        let found = roots(f64::sin, 1., 7., 1e-9);
        assert_eq!(found.len(), 2);
        assert_relative_eq!(found[0], core::f64::consts::PI, max_relative = 1e-12);
        assert_relative_eq!(found[1], TAU, max_relative = 1e-12);
    }

    #[test]
    fn roots_at_the_limits() {
        assert_eq!(roots(|x| x * (x - 1.), 0., 1., 1e-9), vec![0., 1.]);
    }

    #[test]
    fn roots_between_two_steps() {
        let found = roots(|x| (x - 0.5) * (x - 0.5001), 0., 1., 1e-12);
        assert_eq!(found.len(), 2);
        assert_relative_eq!(found[0], 0.5, max_relative = 1e-9);
        assert_relative_eq!(found[1], 0.5001, max_relative = 1e-9);
    }

    #[test]
    fn roots_where_zero_is_only_touched() {
        let found = roots(|x| (x - 0.3) * (x - 0.3), 0., 1., 1e-9);
        assert_eq!(found.len(), 1);
        assert_relative_eq!(found[0], 0.3, max_relative = 1e-12);
        let found = roots(|x| 1. - (x - 0.7).cos(), 0., 1., 1e-9);
        assert_eq!(found.len(), 1);
        assert_relative_eq!(found[0], 0.7, max_relative = 1e-11);
        assert_eq!(
            roots(|x| (x - 0.3) * (x - 0.3) + 1e-6, 0., 1., 1e-9),
            vec![]
        );
    }

    #[test]
    fn roots_that_are_almost_the_same_count_once() {
        let found = roots(|x| (x - 0.3) * (x - 0.3) - 1e-12, 0., 1., 1e-9);
        assert_eq!(found.len(), 1);
        assert_relative_eq!(found[0], 0.3, max_relative = 1e-9);
    }

    #[test]
    fn roots_next_to_a_limit_where_the_function_is_almost_zero_are_at_the_limit() {
        let found = roots(|x| x * x - 1e-12, 0., 1., 1e-9);
        assert_eq!(found, vec![0.]);
        let found = roots(|x| (x - 1.) * (x - 1.) - 1e-12, 0., 1., 1e-9);
        assert_eq!(found, vec![1.]);
    }

    #[test]
    fn roots_where_a_step_only_touches_zero_up_to_rounding_errors() {
        // the function touches zero at a quarter of the way and is hardly negative there
        let found = roots(|x| (x - 0.75) * (x - 0.75) - 1e-17, 0., 3., 1e-9);
        assert_eq!(found, vec![0.75]);
    }

    #[test]
    fn roots_where_zero_is_touched_from_a_valley_with_a_steeper_side() {
        let touching = |x: f64| (x - 0.3) * (x - 0.3) * (1. + 40. * (x - 0.3));
        let found = roots(touching, 0.29, 1., 1e-9);
        assert_eq!(found.len(), 1);
        assert_abs_diff_eq!(found[0], 0.3, epsilon = 1e-11);
    }

    #[test]
    fn roots_where_zero_is_only_passed_by_a_rounding_error() {
        let found = roots(|x| 1e-17 - (x - 0.3) * (x - 0.3), 0., 1., 1e-9);
        assert_eq!(found.len(), 1);
        assert_abs_diff_eq!(found[0], 0.3, epsilon = 1e-11);
    }

    #[test]
    fn roots_in_falling_order_of_limits() {
        assert_eq!(roots(|x| x - 0.25, 1., 0., 1e-9).len(), 1);
    }

    #[test]
    fn quadrature_integrates_smooth_functions() {
        let integral: f64 = quadrature(0., 3.).map(|(x, weight)| x.cos() * weight).sum();
        assert_relative_eq!(integral, 3f64.sin(), max_relative = 1e-14);
    }
}
