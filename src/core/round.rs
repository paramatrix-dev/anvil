/// Round a number to a certain number of digits after the decimal point.
pub(crate) fn round(x: f64, n_digits: u8) -> f64 {
    let factor = 10f64.powi(n_digits.into());
    (x * factor).round() / factor
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rounds_to_digits_after_decimal_point() {
        assert_eq!(round(1.23456, 2), 1.23);
        assert_eq!(round(-0.5000000001, 9), -0.5);
        assert_eq!(round(1e-17, 9), 0.);
    }
}
