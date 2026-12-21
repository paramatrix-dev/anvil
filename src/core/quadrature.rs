//! Numerical integration.

use core::f64::consts::PI;

/// Return the positions and weights of the Gauss-Legendre quadrature on the range from 0 to 1.
///
/// Summing a function at the positions multiplied by the weights results in its integral, which
/// is exact for polynomials up to a degree of `2 * count - 1`.
pub(crate) fn gauss_legendre(count: usize) -> Vec<(f64, f64)> {
    (0..count)
        .map(|index| {
            // find a root of the Legendre polynomial with Newton's method
            let mut x = (PI * (index as f64 + 0.75) / (count as f64 + 0.5)).cos();
            let mut derivative = 1.;
            for _ in 0..100 {
                let (mut previous, mut current) = (1., x);
                for degree in 2..=count {
                    let next = ((2 * degree - 1) as f64 * x * current
                        - (degree - 1) as f64 * previous)
                        / degree as f64;
                    (previous, current) = (current, next);
                }
                if count == 0 {
                    current = 1.;
                }
                derivative = count as f64 * (x * current - previous) / (x * x - 1.);
                let step = current / derivative;
                x -= step;
                if step.abs() < 1e-16 {
                    break;
                }
            }
            let weight = 2. / ((1. - x * x) * derivative * derivative);
            ((x + 1.) / 2., weight / 2.)
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use approx::assert_relative_eq;

    use super::*;

    fn integrate(count: usize, function: impl Fn(f64) -> f64) -> f64 {
        gauss_legendre(count)
            .iter()
            .map(|(position, weight)| function(*position) * weight)
            .sum()
    }

    #[test]
    fn weights_sum_up_to_the_length_of_the_range() {
        for count in 1..10 {
            assert_relative_eq!(integrate(count, |_| 1.), 1., max_relative = 1e-14);
        }
    }

    #[test]
    fn one_point_is_the_midpoint_rule() {
        let rule = gauss_legendre(1);
        assert_relative_eq!(rule[0].0, 0.5);
        assert_relative_eq!(rule[0].1, 1.);
    }

    #[test]
    fn polynomials_are_integrated_exactly() {
        assert_relative_eq!(integrate(2, |x| x.powi(3)), 1. / 4., max_relative = 1e-14);
        assert_relative_eq!(integrate(3, |x| x.powi(5)), 1. / 6., max_relative = 1e-14);
        assert_relative_eq!(integrate(8, |x| x.powi(15)), 1. / 16., max_relative = 1e-13);
    }

    #[test]
    fn smooth_functions_converge_quickly() {
        assert_relative_eq!(
            integrate(8, f64::sin),
            1. - 1f64.cos(),
            max_relative = 1e-14
        );
    }
}
