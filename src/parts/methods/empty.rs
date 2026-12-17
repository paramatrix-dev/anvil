use crate::Part;

impl Part {
    /// Construct an empty `Part` which can be used for merging with other parts.
    ///
    /// ```rust
    /// use anvil::Part;
    /// use uom::si::volume::cubic_meter;
    /// use uom::si::f64::Volume;
    ///
    /// let part = Part::empty();
    /// assert_eq!(part.volume(), Volume::new::<cubic_meter>(0.));
    /// ```
    pub fn empty() -> Self {
        Self { inner: None }
    }

    /// Return true if this `Part` is empty.
    ///
    /// ```rust
    /// use anvil::{Cube, IntoLength, Part};
    ///
    /// let cube = Cube::from_size(1.m());
    /// assert!(!cube.is_empty());
    /// assert!(cube.subtract(&cube)?.is_empty());
    /// # Ok::<(), anvil::Error>(())
    /// ```
    pub fn is_empty(&self) -> bool {
        self.inner.is_none()
    }
}

#[cfg(test)]
mod tests {
    use crate::{Cube, IntoLength, Part};

    #[test]
    fn empty_part_is_empty() {
        assert!(Part::empty().is_empty())
    }

    #[test]
    fn small_part_is_not_empty() {
        assert!(!Cube::from_size(0.5.mm()).is_empty())
    }
}
