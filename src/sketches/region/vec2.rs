use std::ops::{Add, Mul, Neg, Sub};

use uom::si::length::meter;

use crate::{Length, Point};

/// A point or vector in 2D space with coordinates in meters.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Vec2 {
    pub(crate) x: f64,
    pub(crate) y: f64,
}
impl Vec2 {
    pub(crate) const fn new(x: f64, y: f64) -> Self {
        Self { x, y }
    }

    pub(crate) fn dot(self, other: Self) -> f64 {
        self.x * other.x + self.y * other.y
    }

    /// Return the z-component of the cross product, which is positive if `other` points to the
    /// left of `self`.
    pub(crate) fn cross(self, other: Self) -> f64 {
        self.x * other.y - self.y * other.x
    }

    pub(crate) fn norm(self) -> f64 {
        self.x.hypot(self.y)
    }

    pub(crate) fn distance(self, other: Self) -> f64 {
        (self - other).norm()
    }

    /// Return the counter-clockwise angle of this vector to the x-axis in radians.
    pub(crate) fn angle(self) -> f64 {
        self.y.atan2(self.x)
    }

    /// Return this vector rotated counter-clockwise by an angle in radians.
    pub(crate) fn rotated(self, angle: f64) -> Self {
        let (sin, cos) = angle.sin_cos();
        Self::new(self.x * cos - self.y * sin, self.x * sin + self.y * cos)
    }

    /// Return this vector rotated counter-clockwise by a quarter turn.
    pub(crate) fn perpendicular(self) -> Self {
        Self::new(-self.y, self.x)
    }
}

impl From<Point<2>> for Vec2 {
    fn from(point: Point<2>) -> Self {
        Self::new(point.x().get::<meter>(), point.y().get::<meter>())
    }
}
impl From<Vec2> for Point<2> {
    fn from(vector: Vec2) -> Self {
        Point::<2>::new([
            Length::new::<meter>(vector.x),
            Length::new::<meter>(vector.y),
        ])
    }
}

impl Add for Vec2 {
    type Output = Self;
    fn add(self, other: Self) -> Self {
        Self::new(self.x + other.x, self.y + other.y)
    }
}
impl Sub for Vec2 {
    type Output = Self;
    fn sub(self, other: Self) -> Self {
        Self::new(self.x - other.x, self.y - other.y)
    }
}
impl Mul<f64> for Vec2 {
    type Output = Self;
    fn mul(self, factor: f64) -> Self {
        Self::new(self.x * factor, self.y * factor)
    }
}
impl Neg for Vec2 {
    type Output = Self;
    fn neg(self) -> Self {
        Self::new(-self.x, -self.y)
    }
}
