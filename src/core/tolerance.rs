//! The limits below which differences between quantities are treated as numerical noise.

use uom::lib::marker::PhantomData;
use uom::si::f64::Area;

use crate::{Angle, Length};

/// The distance below which two points are considered to be the same.
pub(crate) const COINCIDENCE: Length = Length {
    dimension: PhantomData,
    units: PhantomData,
    value: 1e-9,
};

/// The area below which a shape is considered to be empty.
pub(crate) const NEGLIGIBLE_AREA: Area = Area {
    dimension: PhantomData,
    units: PhantomData,
    value: 1e-18,
};

/// The angle below which two directions are considered to be parallel.
pub(crate) const PARALLELISM: Angle = Angle {
    dimension: PhantomData,
    units: PhantomData,
    value: 1e-12,
};
