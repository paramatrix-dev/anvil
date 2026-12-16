use std::vec;

use cxx::UniquePtr;
use opencascade_sys::ffi;
use uom::si::angle::radian;
use uom::si::area::square_meter;
use uom::si::f64::Area;
use uom::si::length::meter;

use crate::{
    Angle, Axis, Edge, Error, Face, IntoAngle, IntoLength, Length, Part, Plane, Point, core::round,
};

/// A closed shape in 2D space.
#[derive(Debug, Clone)]
pub struct Sketch(Vec<SketchAction>);
impl Sketch {
    /// Construct an empty `Sketch` which can be used for merging with other sketches.
    ///
    /// ```rust
    /// use anvil::Sketch;
    /// use uom::si::area::square_meter;
    /// use uom::si::f64::Area;
    ///
    /// let sketch = Sketch::empty();
    /// assert_eq!(sketch.area(), Area::new::<square_meter>(0.));
    /// ```
    pub fn empty() -> Self {
        Self(vec![])
    }

    /// Return true if this `Sketch` is empty.
    pub fn is_empty(&self) -> bool {
        self.to_occt(Plane::xy()).is_err()
    }

    /// Return the area occupied by this `Sketch` in square meters.
    ///
    /// ```rust
    /// use anvil::{Rectangle, IntoLength};
    /// use uom::si::f64::Area;
    /// use uom::si::area::square_meter;
    /// use approx::assert_relative_eq;
    ///
    /// let sketch = Rectangle::from_dim(2.m(), 3.m());
    /// assert_relative_eq!(sketch.area().value, Area::new::<square_meter>(6.).value)
    /// ```
    pub fn area(&self) -> Area {
        match self.to_occt(Plane::xy()) {
            Ok(occt) => occt_area(&occt),
            Err(_) => Area::new::<square_meter>(0.),
        }
    }
    /// Return the center of mass of the `Sketch`.
    ///
    /// If the `Sketch` is empty, an `Err(Error::EmptySketch)` is returned.
    ///
    /// ```rust
    /// use anvil::{Error, IntoLength, Rectangle, Sketch, point};
    ///
    /// let centered_rect = Rectangle::from_dim(1.m(), 2.m());
    /// let moved_rect = centered_rect.move_to(point!(3.m(), 3.m()));
    /// assert_eq!(centered_rect.center(), Ok(point!(0, 0)));
    /// assert_eq!(moved_rect.center(), Ok(point!(3.m(), 3.m())));
    /// assert_eq!(Sketch::empty().center(), Err(Error::EmptySketch));
    /// ```
    pub fn center(&self) -> Result<Point<2>, Error> {
        let occt = self.to_occt(Plane::xy())?;
        let point_3d = occt_center(&occt);
        Ok(Point::<2>::new([
            round(point_3d.x().get::<meter>(), 9).m(),
            round(point_3d.y().get::<meter>(), 9).m(),
        ]))
    }

    /// Merge this `Sketch` with another.
    ///
    /// ```rust
    /// use anvil::{IntoLength, Rectangle, point};
    ///
    /// let sketch1 = Rectangle::from_corners(point!(0, 0), point!(1.m(), 2.m()));
    /// let sketch2 = Rectangle::from_corners(point!(1.m(), 0.m()), point!(2.m(), 2.m()));
    /// assert_eq!(
    ///     sketch1.add(&sketch2),
    ///     Rectangle::from_corners(point!(0, 0), point!(2.m(), 2.m()))
    /// )
    /// ```
    pub fn add(&self, other: &Self) -> Self {
        let mut new_actions = self.0.clone();
        new_actions.push(SketchAction::Add(other.clone()));
        Self(new_actions)
    }

    /// Create multiple instances of the `Sketch` spaced evenly around a point.
    ///
    /// ```rust
    /// use anvil::{IntoAngle, IntoLength, Rectangle, point};
    ///
    /// let rect = Rectangle::from_corners(point!(1.m(), 1.m()), point!(2.m(), 2.m()));
    /// assert_eq!(
    ///     rect.circular_pattern(point!(0, 0), 4),
    ///     rect
    ///         .add(&rect.rotate_around(point!(0, 0), 90.deg()))
    ///         .add(&rect.rotate_around(point!(0, 0), 180.deg()))
    ///         .add(&rect.rotate_around(point!(0, 0), 270.deg()))
    /// )
    /// ```
    pub fn circular_pattern(&self, around: Point<2>, instances: u8) -> Self {
        let angle_step = 360.deg() / instances as f64;
        let mut new_shape = self.clone();
        let mut angle = 0.rad();
        for _ in 0..instances {
            new_shape = new_shape.add(&self.rotate_around(around, angle));
            angle += angle_step;
        }
        new_shape
    }
    /// Return the `Sketch` that is created from the overlapping area between this one and another.
    ///
    /// ```rust
    /// use anvil::{Rectangle, IntoLength, point};
    ///
    /// let sketch1 = Rectangle::from_corners(point!(0, 0), point!(2.m(), 2.m()));
    /// let sketch2 = Rectangle::from_corners(point!(0, 0), point!(1.m(), 2.m()));
    /// assert_eq!(
    ///     sketch1.intersect(&sketch2),
    ///     Rectangle::from_corners(point!(0, 0), point!(1.m(), 2.m()))
    /// )
    /// ```
    pub fn intersect(&self, other: &Self) -> Self {
        let mut new_actions = self.0.clone();
        new_actions.push(SketchAction::Intersect(other.clone()));
        Self(new_actions)
    }

    /// Create multiple instances of the `Sketch` spaced evenly until a point.
    ///
    /// The original `Sketch` counts as the first instance and the last instance is centered at
    /// `until`.
    ///
    /// ```rust
    /// use anvil::{Rectangle, IntoLength, point};
    ///
    /// let rect = Rectangle::from_dim(1.m(), 1.m());
    /// assert_eq!(
    ///     rect.linear_pattern(point!(4.m(), 0.m()), 5),
    ///     rect
    ///         .add(&rect.move_to(point!(1.m(), 0.m())))
    ///         .add(&rect.move_to(point!(2.m(), 0.m())))
    ///         .add(&rect.move_to(point!(3.m(), 0.m())))
    ///         .add(&rect.move_to(point!(4.m(), 0.m())))
    /// )
    /// ```
    pub fn linear_pattern(&self, until: Point<2>, instances: u8) -> Self {
        if instances < 2 {
            return self.clone();
        }
        let start = match self.center() {
            Ok(p) => p,
            Err(_) => return self.clone(),
        };
        let axis = match Axis::<2>::between(start, until) {
            Ok(axis) => axis,
            Err(_) => return self.clone(),
        };

        let len_step = start.distance_to(until) / (instances - 1) as f64;
        let mut new_sketch = self.clone();
        for instance in 1..instances {
            new_sketch = new_sketch.add(&self.move_to(axis.point_at(len_step * instance as f64)));
        }
        new_sketch
    }
    /// Return a clone of this `Sketch` moved by a specified amount in each axis.
    ///
    /// ```rust
    /// use anvil::{Circle, IntoLength, point};
    ///
    /// let circle = Circle::from_radius(1.m());
    /// let moved_circle = circle
    ///     .move_by(1.m(), 0.m())
    ///     .move_by(0.m(), 2.m());
    /// assert_eq!(
    ///     moved_circle.center(),
    ///     Ok(point!(1.m(), 2.m()))
    /// )
    /// ```
    pub fn move_by(&self, dx: Length, dy: Length) -> Self {
        let center = match self.center() {
            Ok(c) => c,
            Err(_) => return self.clone(),
        };
        self.move_to(center + Point::<2>::new([dx, dy]))
    }
    /// Return a clone of this `Sketch` with the center moved to a specified point.
    ///
    /// ```rust
    /// use anvil::{IntoLength, Rectangle, point};
    ///
    /// let rect = Rectangle::from_dim(1.m(), 1.m());
    /// let moved_rect = rect.move_to(point!(2.m(), 2.m()));
    /// assert_eq!(rect.center(), Ok(point!(0, 0)));
    /// assert_eq!(moved_rect.center(), Ok(point!(2.m(), 2.m())));
    /// ```
    pub fn move_to(&self, loc: Point<2>) -> Self {
        let mut new_actions = self.0.clone();
        new_actions.push(SketchAction::MoveTo(loc));
        Self(new_actions)
    }
    /// Return a clone of this `Sketch` rotated around its center.
    ///
    /// Positive angle values result in a counter-clockwise rotation.
    ///
    /// ```rust
    /// use anvil::{IntoAngle, IntoLength, Rectangle, point};
    ///
    /// let sketch = Rectangle::from_dim(1.m(), 2.m()).move_to(point!(1.m(), 1.m()));
    /// assert_eq!(
    ///     sketch.rotate(90.deg()),
    ///     Rectangle::from_dim(2.m(), 1.m()).move_to(point!(1.m(), 1.m()))
    /// )
    /// ```
    pub fn rotate(&self, angle: Angle) -> Self {
        match self.center() {
            Ok(center) => self.rotate_around(center, angle),
            Err(_) => self.clone(),
        }
    }
    /// Return a clone of this `Sketch` rotated around its center.
    ///
    /// Positive angle values result in a counter-clockwise rotation.
    ///
    /// ```rust
    /// use anvil::{IntoAngle, IntoLength, Rectangle, point};
    ///
    /// let sketch = Rectangle::from_corners(point!(0, 0), point!(1.m(), 1.m()));
    /// assert_eq!(
    ///     sketch.rotate_around(point!(0, 0), 90.deg()),
    ///     Rectangle::from_corners(point!(0, 0), point!(-1.m(), 1.m()))
    /// )
    /// ```
    pub fn rotate_around(&self, point: Point<2>, angle: Angle) -> Self {
        let mut new_actions = self.0.clone();
        new_actions.push(SketchAction::RotateAround(point, angle));
        Self(new_actions)
    }
    /// Return a clone of this `Sketch` with the size scaled by a factor.
    ///
    /// # Example
    /// ```rust
    /// use anvil::{Rectangle, IntoLength};
    ///
    /// let rect = Rectangle::from_dim(1.m(), 1.m());
    /// assert_eq!(
    ///     rect.scale(2.),
    ///     Rectangle::from_dim(2.m(), 2.m())
    /// )
    /// ```
    pub fn scale(&self, factor: f64) -> Self {
        let mut new_actions = self.0.clone();
        new_actions.push(SketchAction::Scale(factor));
        Self(new_actions)
    }
    /// Return a copy of this `Sketch` with the intersection of another removed.
    ///
    /// # Example
    /// ```rust
    /// use anvil::{IntoLength, Rectangle, point};
    ///
    /// let sketch1 = Rectangle::from_corners(point!(0, 0), point!(2.m(), 2.m()));
    /// let sketch2 = Rectangle::from_corners(point!(1.m(), 0.m()), point!(2.m(), 2.m()));
    /// assert_eq!(
    ///     sketch1.subtract(&sketch2),
    ///     Rectangle::from_corners(point!(0, 0), point!(1.m(), 2.m()))
    /// )
    /// ```
    pub fn subtract(&self, other: &Self) -> Self {
        let mut new_actions = self.0.clone();
        new_actions.push(SketchAction::Subtract(other.clone()));
        Self(new_actions)
    }

    /// Convert this `Sketch` into a `Part` by linearly extruding it.
    ///
    /// # Example
    /// ```rust
    /// use anvil::{Cuboid, IntoLength, Rectangle, Plane, point};
    ///
    /// let sketch = Rectangle::from_corners(point!(0, 0), point!(1.m(), 2.m()));
    /// assert_eq!(
    ///     sketch.extrude(Plane::xy(), 3.m()),
    ///     Ok(Cuboid::from_corners(point!(0, 0, 0), point!(1.m(), 2.m(), 3.m())))
    /// );
    /// ```
    pub fn extrude(&self, plane: Plane, thickness: Length) -> Result<Part, Error> {
        if thickness == Length::new::<meter>(0.) {
            return Err(Error::EmptySketch);
        }

        let shape = self.to_occt(plane)?;
        let mut make_solid = ffi::BRepPrimAPI_MakePrism_ctor(
            &shape,
            &(plane.normal() * thickness).to_occt_vec(),
            false,
            true,
        );

        Ok(Part::from_solid(crate::backend::Solid::from_occt(
            make_solid.pin_mut().Shape(),
        )))
    }

    /// Try to convert this `Sketch` into a `Face`.
    ///
    /// If the `Sketch` is empty, an `Err(Error::EmptySketch)` is returned. If it consists of
    /// multiple areas that do not touch, an `Err(Error::DisjointSketch)` is returned.
    pub fn to_face(self, plane: Plane) -> Result<Face, Error> {
        let shape = self.to_occt(plane)?;
        let mut unifier = ffi::ShapeUpgrade_UnifySameDomain_ctor(&shape, true, true, false);
        unifier.pin_mut().Build();

        let mut explorer =
            ffi::TopExp_Explorer_ctor(unifier.Shape(), ffi::TopAbs_ShapeEnum::TopAbs_FACE);
        if !explorer.More() {
            return Err(Error::EmptySketch);
        }
        let face = Face::from_occt(ffi::TopoDS_cast_to_face(explorer.Current()));
        explorer.pin_mut().Next();
        if explorer.More() {
            return Err(Error::DisjointSketch);
        }
        Ok(face)
    }

    pub(crate) fn from_edges(edges: Vec<Edge>) -> Self {
        Self(vec![SketchAction::AddEdges(edges)])
    }

    pub(crate) fn to_occt(&self, plane: Plane) -> Result<UniquePtr<ffi::TopoDS_Shape>, Error> {
        let mut occt = None;
        for action in &self.0 {
            occt = action.apply(occt, plane);
        }

        match occt {
            Some(face) => Ok(face),
            None => Err(Error::EmptySketch),
        }
    }
}

impl PartialEq for Sketch {
    fn eq(&self, other: &Self) -> bool {
        if self.center() != other.center() {
            return false;
        }

        match self.intersect(other).to_occt(Plane::xy()) {
            Ok(intersection) => {
                let intersection_area = occt_area(&intersection);
                (intersection_area - self.area()).abs() < intersection_area * 1e-7
                    && (intersection_area - other.area()).abs() < intersection_area * 1e-7
            }
            Err(_) => self.is_empty() && other.is_empty(),
        }
    }
}

fn edges_to_occt(edges: &[Edge], plane: Plane) -> Result<UniquePtr<ffi::TopoDS_Shape>, Error> {
    let occt_edges: Vec<UniquePtr<ffi::TopoDS_Edge>> = edges
        .iter()
        .filter_map(|edge| edge.to_occt(plane))
        .collect();

    if occt_edges.is_empty() {
        return Err(Error::EmptySketch);
    }

    let mut make_wire = ffi::BRepBuilderAPI_MakeWire_ctor();
    for edge in occt_edges {
        make_wire.pin_mut().add_edge(&edge)
    }
    let wire = ffi::TopoDS_Wire_to_owned(make_wire.pin_mut().Wire());

    let make_face = ffi::BRepBuilderAPI_MakeFace_wire(&wire, false);
    let face = make_face.Face();
    Ok(ffi::TopoDS_Shape_to_owned(ffi::cast_face_to_shape(face)))
}

/// Return the shape only if it contains at least one face.
fn non_empty(occt: UniquePtr<ffi::TopoDS_Shape>) -> Option<UniquePtr<ffi::TopoDS_Shape>> {
    let has_face = ffi::TopExp_Explorer_ctor(&occt, ffi::TopAbs_ShapeEnum::TopAbs_FACE).More();
    if has_face { Some(occt) } else { None }
}

fn occt_area(occt: &ffi::TopoDS_Shape) -> Area {
    let mut gprops = ffi::GProp_GProps_ctor();
    ffi::BRepGProp_SurfaceProperties(occt, gprops.pin_mut());
    Area::new::<square_meter>(gprops.Mass())
}

fn occt_center(occt: &ffi::TopoDS_Shape) -> Point<3> {
    let mut gprops = ffi::GProp_GProps_ctor();
    ffi::BRepGProp_SurfaceProperties(occt, gprops.pin_mut());

    let centre_of_mass = ffi::GProp_GProps_CentreOfMass(&gprops);
    Point::<3>::new([
        centre_of_mass.X().m(),
        centre_of_mass.Y().m(),
        centre_of_mass.Z().m(),
    ])
}

#[derive(Debug, PartialEq, Clone)]
enum SketchAction {
    Add(Sketch),
    AddEdges(Vec<Edge>),
    Intersect(Sketch),
    MoveTo(Point<2>),
    RotateAround(Point<2>, Angle),
    Scale(f64),
    Subtract(Sketch),
}
impl SketchAction {
    pub fn apply(
        &self,
        sketch: Option<UniquePtr<ffi::TopoDS_Shape>>,
        plane: Plane,
    ) -> Option<UniquePtr<ffi::TopoDS_Shape>> {
        match self {
            SketchAction::Add(other) => match (sketch, other.to_occt(plane).ok()) {
                (None, None) => None,
                (None, Some(other)) => Some(other),
                (Some(sketch), None) => Some(sketch),
                (Some(self_shape), Some(other_shape)) => {
                    let mut operation = ffi::BRepAlgoAPI_Fuse_ctor(&self_shape, &other_shape);
                    Some(ffi::TopoDS_Shape_to_owned(operation.pin_mut().Shape()))
                }
            },
            SketchAction::AddEdges(edges) => edges_to_occt(edges, plane).ok(),
            SketchAction::Intersect(other) => match (sketch, other.to_occt(plane).ok()) {
                (Some(self_shape), Some(other_shape)) => {
                    let mut operation = ffi::BRepAlgoAPI_Common_ctor(&self_shape, &other_shape);
                    non_empty(ffi::TopoDS_Shape_to_owned(operation.pin_mut().Shape()))
                }
                _ => None,
            },
            SketchAction::MoveTo(loc) => match sketch {
                Some(shape) => {
                    let move_vec = (loc.to_3d(plane) - occt_center(&shape)).to_occt_vec();
                    let mut transform = ffi::new_transform();
                    transform.pin_mut().set_translation_vec(&move_vec);
                    let mut operation =
                        ffi::BRepBuilderAPI_Transform_ctor(&shape, &transform, false);
                    Some(ffi::TopoDS_Shape_to_owned(operation.pin_mut().Shape()))
                }
                None => None,
            },
            SketchAction::RotateAround(point, angle) => match sketch {
                Some(shape) => {
                    let mut transform = ffi::new_transform();
                    transform.pin_mut().SetRotation(
                        &Axis::<3> {
                            origin: point.to_3d(plane),
                            direction: plane.normal(),
                        }
                        .to_occt_ax1(),
                        angle.get::<radian>(),
                    );
                    let mut operation =
                        ffi::BRepBuilderAPI_Transform_ctor(&shape, &transform, false);
                    let new_shape = ffi::TopoDS_Shape_to_owned(operation.pin_mut().Shape());
                    Some(new_shape)
                }
                None => None,
            },
            SketchAction::Scale(factor) => match sketch {
                Some(shape) => {
                    let mut transform = ffi::new_transform();
                    transform
                        .pin_mut()
                        .SetScale(&occt_center(&shape).to_occt_point(), *factor);
                    let mut operation =
                        ffi::BRepBuilderAPI_Transform_ctor(&shape, &transform, false);
                    let new_shape = ffi::TopoDS_Shape_to_owned(operation.pin_mut().Shape());
                    Some(new_shape)
                }
                None => None,
            },
            SketchAction::Subtract(other) => match (sketch, other.to_occt(plane).ok()) {
                (None, None) => None,
                (None, Some(_)) => None,
                (Some(sketch), None) => Some(sketch),
                (Some(self_shape), Some(other_shape)) => {
                    let mut operation = ffi::BRepAlgoAPI_Cut_ctor(&self_shape, &other_shape);
                    non_empty(ffi::TopoDS_Shape_to_owned(operation.pin_mut().Shape()))
                }
            },
        }
    }
}

#[cfg(test)]
mod tests {
    use core::f64::consts::PI;

    use approx::assert_relative_eq;
    use uom::si::volume::cubic_meter;

    use crate::{
        Cuboid, Cylinder, IntoLength, Path, Point, Rectangle, Square, dir, point,
        sketches::primitives::Circle,
    };

    use super::*;

    fn area(sketch: &Sketch) -> f64 {
        sketch.area().get::<square_meter>()
    }

    fn volume(part: &Part) -> f64 {
        part.volume().get::<cubic_meter>()
    }

    /// A 2m x 2m square with a half circle attached on the left and right, centered at the origin.
    fn stadium() -> Sketch {
        Path::at(point!(1.m(), 1.m()))
            .arc_by(-1.m(), 180.deg())
            .line_by(-2.m(), 0.m())
            .arc_by(-1.m(), 180.deg())
            .close()
    }

    #[test]
    fn eq_both_rectangles() {
        assert_eq!(
            Rectangle::from_dim(1.m(), 1.m()),
            Rectangle::from_dim(1.m(), 1.m()),
        )
    }

    #[test]
    fn ne_both_rectangles() {
        assert_ne!(
            Rectangle::from_dim(1.m(), 1.m()),
            Rectangle::from_dim(1.m(), 1.1.m()),
        )
    }

    #[test]
    fn eq_both_rectangles_not_at_origin() {
        assert_eq!(
            Rectangle::from_dim(1.m(), 1.m()).move_to(point!(2.m(), 2.m())),
            Rectangle::from_dim(1.m(), 1.m()).move_to(point!(2.m(), 2.m())),
        )
    }

    #[test]
    fn ne_both_rectangles_not_at_origin() {
        assert_ne!(
            Rectangle::from_dim(1.m(), 1.m()).move_to(point!(2.m(), 2.m())),
            Rectangle::from_dim(1.m(), 1.m()).move_to(point!(3.m(), 3.m())),
        )
    }

    #[test]
    fn eq_both_rectangles_rotated() {
        assert_eq!(
            Rectangle::from_dim(1.m(), 1.m()).rotate(45.deg()),
            Rectangle::from_dim(1.m(), 1.m()).rotate(45.deg()),
        )
    }

    #[test]
    fn ne_both_rectangles_rotated() {
        assert_ne!(
            Rectangle::from_dim(1.m(), 1.m()).rotate(45.deg()),
            Rectangle::from_dim(1.m(), 1.m()).rotate(90.deg()),
        )
    }

    #[test]
    fn ne_different_sketches() {
        assert_ne!(
            Rectangle::from_dim(1.m(), 1.m()).move_to(point!(2.m(), 2.m())),
            Circle::from_radius(1.m()).move_to(point!(2.m(), 2.m())),
        )
    }

    #[test]
    fn intersect_non_overlapping() {
        let sketch1 = Rectangle::from_corners(point!(1.m(), 1.m()), point!(2.m(), 2.m()));
        let sketch2 = Rectangle::from_corners(point!(-1.m(), -1.m()), point!(-2.m(), -2.m()));
        assert!(sketch1.intersect(&sketch2).to_occt(Plane::xy()).is_err())
    }

    #[test]
    fn extrude_empty_sketch() {
        let sketch = Sketch::empty();
        assert_eq!(sketch.extrude(Plane::xy(), 5.m()), Err(Error::EmptySketch))
    }

    #[test]
    fn extrude_zero_thickness() {
        let sketch = Rectangle::from_dim(1.m(), 2.m());
        assert_eq!(
            sketch.extrude(Plane::xy(), Length::new::<meter>(0.)),
            Err(Error::EmptySketch)
        )
    }

    #[test]
    fn extrude_cube_different_plane() {
        let sketch = Path::at(point!(0, 0))
            .line_to(point!(1.m(), 0.m()))
            .line_to(point!(1.m(), 2.m()))
            .line_to(point!(0.m(), 2.m()))
            .close();
        assert_eq!(
            sketch.extrude(Plane::xz(), Length::new::<meter>(-3.)),
            Ok(Cuboid::from_corners(
                Point::<3>::origin(),
                point!(1.m(), 3.m(), 2.m())
            ))
        )
    }

    #[test]
    fn extrude_cylinder() {
        let sketch = Circle::from_radius(1.m());
        assert_eq!(
            sketch.extrude(Plane::xy(), 2.m()),
            Ok(Cylinder::from_radius(1.m(), 2.m()).move_to(point!(0.m(), 0.m(), 1.m())))
        )
    }
    #[test]
    fn winding_direction_does_not_matter() {
        let counter_clockwise = Path::at(point!(0, 0))
            .line_to(point!(1.m(), 0.m()))
            .line_to(point!(1.m(), 2.m()))
            .line_to(point!(0.m(), 2.m()))
            .close();
        let clockwise = Path::at(point!(0, 0))
            .line_to(point!(0.m(), 2.m()))
            .line_to(point!(1.m(), 2.m()))
            .line_to(point!(1.m(), 0.m()))
            .close();
        assert_relative_eq!(area(&counter_clockwise), 2., max_relative = 1e-9);
        assert_relative_eq!(area(&clockwise), 2., max_relative = 1e-9);
        assert_eq!(counter_clockwise, clockwise);

        let counter_clockwise_part = counter_clockwise.extrude(Plane::xy(), 1.m()).unwrap();
        let clockwise_part = clockwise.extrude(Plane::xy(), 1.m()).unwrap();
        assert_relative_eq!(volume(&counter_clockwise_part), 2., max_relative = 1e-9);
        assert_relative_eq!(volume(&clockwise_part), 2., max_relative = 1e-9);
        assert_eq!(counter_clockwise_part, clockwise_part);
    }

    #[test]
    fn area_with_arcs() {
        assert_relative_eq!(area(&stadium()), 4. + PI, max_relative = 1e-9)
    }

    #[test]
    fn area_of_profile_with_lines_and_arcs() {
        // profile of examples/01_hinge.rs
        let sketch = Path::at(point!(0, 0))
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
        let base = 16.;
        let fillets = 2. * (1. - PI / 4.);
        let web = 7. * 2.5;
        let half_disc = PI * 3.5 * 3.5 / 2.;
        assert_relative_eq!(
            area(&sketch),
            base + fillets + web + half_disc,
            max_relative = 1e-9
        )
    }

    #[test]
    fn add_overlapping() {
        let square = Square::from_size(1.m());
        let sketch = square.add(&square.move_to(point!(0.5.m(), 0.5.m())));
        assert_relative_eq!(area(&sketch), 1.75, max_relative = 1e-9)
    }

    #[test]
    fn add_disjoint_and_extrude() {
        let square = Square::from_size(1.m());
        let sketch = square.add(&square.move_to(point!(3.m(), 0.m())));
        assert_relative_eq!(area(&sketch), 2., max_relative = 1e-9);

        let part = sketch.extrude(Plane::xy(), 2.m()).unwrap();
        assert_relative_eq!(volume(&part), 4., max_relative = 1e-9);
        assert_eq!(part.faces().len(), 12);
    }

    #[test]
    fn subtract_makes_hole() {
        let sketch = Square::from_size(2.m()).subtract(&Circle::from_radius(0.5.m()));
        assert_relative_eq!(area(&sketch), 4. - PI / 4., max_relative = 1e-9);
        assert_eq!(
            sketch.extrude(Plane::xy(), 1.m()),
            Ok(
                Cuboid::from_corners(point!(-1.m(), -1.m(), 0.m()), point!(1.m(), 1.m(), 1.m()))
                    .subtract(&Cylinder::from_radius(0.5.m(), 4.m()))
            )
        )
    }

    #[test]
    fn intersect_circles_is_lens() {
        let circle = Circle::from_radius(1.m());
        let lens = circle.intersect(&circle.move_to(point!(1.m(), 0.m())));
        assert_relative_eq!(
            area(&lens),
            2. * PI / 3. - f64::sqrt(3.) / 2.,
            max_relative = 1e-9
        )
    }

    #[test]
    fn intersect_touching_on_edge() {
        let sketch1 = Rectangle::from_corners(point!(0, 0), point!(1.m(), 1.m()));
        let sketch2 = Rectangle::from_corners(point!(1.m(), 0.m()), point!(2.m(), 1.m()));
        assert!(sketch1.intersect(&sketch2).is_empty())
    }

    #[test]
    fn move_to_twice() {
        assert_eq!(
            Square::from_size(1.m())
                .move_to(point!(3.m(), 0.m()))
                .move_to(point!(0.m(), 2.m())),
            Square::from_size(1.m()).move_to(point!(0.m(), 2.m()))
        )
    }

    #[test]
    fn extrude_on_yz_plane() {
        let sketch = Rectangle::from_corners(point!(0, 0), point!(1.m(), 2.m()));
        assert_eq!(
            sketch.extrude(Plane::yz(), 3.m()),
            Ok(Cuboid::from_corners(
                Point::<3>::origin(),
                point!(3.m(), 1.m(), 2.m())
            ))
        )
    }

    #[test]
    fn extrude_negative_thickness() {
        let sketch = Rectangle::from_corners(point!(0, 0), point!(1.m(), 2.m()));
        assert_eq!(
            sketch.extrude(Plane::xy(), -3.m()),
            Ok(Cuboid::from_corners(
                Point::<3>::origin(),
                point!(1.m(), 2.m(), -3.m())
            ))
        )
    }

    #[test]
    fn extrude_on_offset_plane() {
        let plane = Plane::new(point!(1.m(), 1.m(), 1.m()), dir!(0, 1, 0), dir!(0, 0, 1)).unwrap();
        let sketch = Rectangle::from_corners(point!(0, 0), point!(1.m(), 2.m()));
        assert_eq!(
            sketch.extrude(plane, 3.m()),
            Ok(Cuboid::from_corners(
                point!(1.m(), 1.m(), 1.m()),
                point!(4.m(), 2.m(), 3.m())
            ))
        )
    }

    #[test]
    fn extrude_on_tilted_plane() {
        let plane = Plane::new(Point::<3>::origin(), dir!(1, 0, 0), dir!(0, 1, 1)).unwrap();
        assert_eq!(
            Circle::from_radius(1.m()).extrude(plane, 2.m()),
            Ok(Cylinder::from_radius(1.m(), 2.m())
                .move_to(point!(0.m(), 0.m(), 1.m()))
                .rotate_around(Axis::<3>::x(), 45.deg()))
        )
    }

    #[test]
    fn extrude_transformed_sketch_with_arcs() {
        let part = stadium()
            .rotate(90.deg())
            .move_to(point!(5.m(), 0.m()))
            .extrude(Plane::xy(), 2.m())
            .unwrap();
        assert_relative_eq!(volume(&part), 2. * (4. + PI), max_relative = 1e-9);
        assert_eq!(part.faces().len(), 6);
        assert_eq!(part.center(), Ok(point!(5.m(), 0.m(), 1.m())));
    }

    #[test]
    fn empty_sketch_stays_empty() {
        let empty = Sketch::empty();
        let square = Square::from_size(1.m());
        assert!(empty.is_empty());
        assert_eq!(empty.center(), Err(Error::EmptySketch));
        assert_eq!(empty.add(&square), square);
        assert_eq!(square.add(&empty), square);
        assert_eq!(square.subtract(&empty), square);
        assert!(empty.subtract(&square).is_empty());
        assert!(square.intersect(&empty).is_empty());
        assert!(empty.move_to(point!(1.m(), 1.m())).is_empty());
        assert!(empty.rotate(90.deg()).is_empty());
        assert!(empty.scale(2.).is_empty());
        assert!(empty.to_face(Plane::xy()).is_err());
    }
    #[test]
    fn center_of_sketch_not_at_origin() {
        let sketch = Rectangle::from_corners(point!(0, 0), point!(1.m(), 2.m()));
        assert_relative_eq!(sketch.center().unwrap(), point!(0.5.m(), 1.m()))
    }

    #[test]
    fn center_of_semicircle() {
        let sketch = Path::at(point!(-1.m(), 0.m()))
            .arc_points(point!(0.m(), 1.m()), point!(1.m(), 0.m()))
            .close();
        assert_relative_eq!(
            sketch.center().unwrap(),
            point!(0.m(), (4. / (3. * PI)).m()),
            epsilon = 1e-9
        )
    }

    #[test]
    fn center_of_l_shape() {
        let sketch = Rectangle::from_corners(point!(0, 0), point!(2.m(), 1.m())).add(
            &Rectangle::from_corners(point!(0.m(), 1.m()), point!(1.m(), 2.m())),
        );
        assert_relative_eq!(
            sketch.center().unwrap(),
            point!((2.5 / 3.).m(), (2.5 / 3.).m()),
            max_relative = 1e-9
        )
    }
    #[test]
    fn scale_sketch_not_at_origin_stays_in_plane() {
        let sketch = Square::from_size(1.m())
            .move_to(point!(3.m(), 0.m()))
            .scale(2.);
        assert_eq!(
            sketch.extrude(Plane::xy(), 1.m()),
            Ok(Cuboid::from_corners(
                point!(2.m(), -1.m(), 0.m()),
                point!(4.m(), 1.m(), 1.m())
            ))
        )
    }

    #[test]
    fn scale_keeps_center_and_scales_area() {
        let sketch = stadium().move_to(point!(3.m(), 1.m()));
        assert_eq!(sketch.scale(2.).center(), sketch.center());
        assert_relative_eq!(area(&sketch.scale(2.)), 4. * (4. + PI), max_relative = 1e-9);
    }
    #[test]
    fn move_to_sketch_not_at_origin() {
        assert_eq!(
            Rectangle::from_corners(point!(0, 0), point!(1.m(), 1.m())).move_to(point!(0, 0)),
            Square::from_size(1.m())
        )
    }

    #[test]
    fn move_to_after_rotate_keeps_rotation() {
        assert_eq!(
            Rectangle::from_dim(1.m(), 2.m())
                .rotate(90.deg())
                .move_to(point!(3.m(), 0.m())),
            Rectangle::from_dim(2.m(), 1.m()).move_to(point!(3.m(), 0.m()))
        )
    }

    #[test]
    fn move_to_on_offset_plane() {
        let plane = Plane::new(point!(1.m(), 1.m(), 1.m()), dir!(0, 1, 0), dir!(0, 0, 1)).unwrap();
        let sketch = Rectangle::from_corners(point!(0, 0), point!(1.m(), 2.m()))
            .move_to(point!(1.5.m(), 2.m()));
        assert_eq!(
            sketch.extrude(plane, 3.m()),
            Ok(Cuboid::from_corners(
                point!(1.m(), 2.m(), 2.m()),
                point!(4.m(), 3.m(), 4.m())
            ))
        )
    }
    #[test]
    fn rotate_symmetric_sketch_by_half_turn() {
        let sketch = stadium().move_to(point!(3.m(), 1.m()));
        assert_relative_eq!(area(&sketch.rotate(33.deg())), 4. + PI, max_relative = 1e-9);
        assert_eq!(sketch.rotate(180.deg()), sketch);
        assert_eq!(
            sketch.rotate_around(point!(0, 0), 180.deg()),
            stadium().move_to(point!(-3.m(), -1.m()))
        );
    }

    #[test]
    fn ne_same_center_without_overlap() {
        let ring = Circle::from_radius(2.m()).subtract(&Circle::from_radius(1.m()));
        let disc = Circle::from_radius(0.5.m());
        assert_ne!(ring, disc)
    }

    #[test]
    fn subtract_everything() {
        let square = Square::from_size(1.m());
        let difference = square.subtract(&square);
        assert_eq!(area(&difference), 0.);
        assert!(difference.is_empty());
        assert_eq!(difference, Sketch::empty());
        assert_eq!(
            difference.extrude(Plane::xy(), 1.m()),
            Err(Error::EmptySketch)
        );
    }

    #[test]
    fn linear_pattern_instances_do_not_overlap() {
        let square = Square::from_size(1.m());
        let pattern = square.linear_pattern(point!(6.m(), 0.m()), 4);
        assert_relative_eq!(area(&pattern), 4., max_relative = 1e-9);
        assert_eq!(
            pattern,
            square
                .add(&square.move_to(point!(2.m(), 0.m())))
                .add(&square.move_to(point!(4.m(), 0.m())))
                .add(&square.move_to(point!(6.m(), 0.m())))
        )
    }

    #[test]
    fn linear_pattern_single_instance() {
        let square = Square::from_size(1.m());
        assert_eq!(square.linear_pattern(point!(6.m(), 0.m()), 1), square)
    }

    #[test]
    fn circular_pattern_instances_do_not_overlap() {
        let square = Square::from_size(1.m()).move_to(point!(2.5.m(), 0.m()));
        let pattern = square.circular_pattern(point!(0, 0), 12);
        assert_relative_eq!(area(&pattern), 12., max_relative = 1e-9)
    }
    #[test]
    fn to_face_with_hole() {
        let sketch = Square::from_size(2.m()).subtract(&Circle::from_radius(0.5.m()));
        assert!(sketch.to_face(Plane::xy()).is_ok())
    }

    #[test]
    fn to_face_merged_sketches() {
        let sketch = Rectangle::from_corners(point!(0, 0), point!(1.m(), 1.m())).add(
            &Rectangle::from_corners(point!(1.m(), 0.m()), point!(2.m(), 1.m())),
        );
        assert!(sketch.to_face(Plane::xy()).is_ok())
    }

    #[test]
    fn to_face_disjoint_sketches() {
        let square = Square::from_size(1.m());
        let sketch = square.add(&square.move_to(point!(3.m(), 0.m())));
        assert!(matches!(
            sketch.to_face(Plane::xy()),
            Err(Error::DisjointSketch)
        ))
    }
    #[test]
    fn ne_small_sketches() {
        assert_ne!(Square::from_size(0.1.mm()), Square::from_size(0.2.mm()))
    }

    #[test]
    fn eq_small_sketches() {
        assert_eq!(Square::from_size(0.1.mm()), Square::from_size(0.1.mm()))
    }
}
