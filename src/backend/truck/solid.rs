use std::{
    fs::{self, File},
    path::Path,
};

use truck_meshalgo::prelude::*;
use truck_modeling::{Rad, builder};
use truck_polymesh::stl;
use truck_stepio::out::{CompleteStepDisplay, StepModel};
use uom::si::{angle::radian, f64::Volume, length::meter, volume::cubic_meter};

use crate::{Angle, Axis, Length, Point};

use super::{Surface, convert};

/// One or more bodies in 3D space that enclose a volume.
#[derive(Clone)]
pub(crate) struct Solid(pub(super) truck_modeling::Solid);
impl Solid {
    /// Construct an axis-aligned cuboid from its minimum corner and its positive dimensions.
    pub(crate) fn cuboid(corner: Point<3>, dx: Length, dy: Length, dz: Length) -> Option<Self> {
        let (dx, dy, dz) = (dx.get::<meter>(), dy.get::<meter>(), dz.get::<meter>());
        if dx <= 0. || dy <= 0. || dz <= 0. {
            return None;
        }
        let vertex = builder::vertex(convert::point(corner));
        let edge = builder::tsweep(&vertex, Vector3::new(dx, 0., 0.));
        let face = builder::tsweep(&edge, Vector3::new(0., dy, 0.));
        Some(Self(builder::tsweep(&face, Vector3::new(0., 0., dz))))
    }

    /// Construct a cylinder around the z-axis that is centered at the origin.
    pub(crate) fn cylinder(radius: Length, height: Length) -> Option<Self> {
        let (radius, height) = (radius.get::<meter>(), height.get::<meter>());
        if radius <= 0. || height <= 0. {
            return None;
        }
        let bottom_center = Point3::new(0., 0., -height / 2.);
        let vertex = builder::vertex(Point3::new(radius, 0., -height / 2.));
        let circle = builder::rsweep(&vertex, bottom_center, Vector3::unit_z(), FULL_TURN);
        let disk = builder::try_attach_plane(&[circle]).ok()?;
        Some(Self(builder::tsweep(&disk, Vector3::new(0., 0., height))))
    }

    /// Construct a sphere that is centered at the origin.
    pub(crate) fn sphere(radius: Length) -> Option<Self> {
        let radius = radius.get::<meter>();
        if radius <= 0. {
            return None;
        }
        let north_pole = builder::vertex(Point3::new(0., 0., radius));
        let meridian: truck_modeling::Wire = builder::rsweep(
            &north_pole,
            Point3::origin(),
            Vector3::unit_y(),
            Rad(std::f64::consts::PI),
        );
        let shell = builder::cone(&meridian, Vector3::unit_z(), FULL_TURN);
        truck_modeling::Solid::try_new(vec![shell]).ok().map(Self)
    }

    /// Return the union of this `Solid` and another.
    pub(crate) fn add(&self, _other: &Self) -> Option<Self> {
        None
    }

    /// Return this `Solid` without the volume it shares with another.
    pub(crate) fn subtract(&self, _other: &Self) -> Option<Self> {
        None
    }

    /// Return the volume this `Solid` shares with another.
    pub(crate) fn intersect(&self, _other: &Self) -> Option<Self> {
        None
    }

    /// Return this `Solid` moved by a vector.
    pub(crate) fn move_by(&self, vector: Point<3>) -> Self {
        Self(builder::translated(&self.0, convert::vector(vector)))
    }

    /// Return this `Solid` rotated around an axis following the right-hand-rule.
    pub(crate) fn rotate_around(&self, axis: Axis<3>, angle: Angle) -> Self {
        Self(builder::rotated(
            &self.0,
            convert::point(axis.origin),
            convert::direction(axis.direction).normalize(),
            Rad(angle.get::<radian>()),
        ))
    }

    /// Return this `Solid` scaled by a factor relative to a fixed point.
    pub(crate) fn scale(&self, fixed_point: Point<3>, factor: f64) -> Self {
        let mut scaled = builder::scaled(
            &self.0,
            convert::point(fixed_point),
            Vector3::new(factor, factor, factor),
        );
        if factor < 0. {
            // mirroring turns the solid inside out
            scaled.not();
        }
        Self(scaled)
    }

    /// Return the volume enclosed by this `Solid`.
    ///
    /// The volume is measured on a mesh, so it is only an approximation for curved solids.
    pub(crate) fn volume(&self) -> Volume {
        Volume::new::<cubic_meter>(self.polygon(MEASURING_TOLERANCE).volume())
    }

    /// Return the center of mass of this `Solid`.
    ///
    /// The center is measured on a mesh, so it is only an approximation for curved solids.
    pub(crate) fn center(&self) -> Point<3> {
        let center = self.polygon(MEASURING_TOLERANCE).center_of_gravity();
        convert::from_point(Point3::from_homogeneous(center))
    }

    /// Write this `Solid` to an STL file in meters and return true if that was successful.
    pub(crate) fn write_stl(&self, path: &Path, tolerance: f64) -> bool {
        let Ok(mut file) = File::create(path) else {
            return false;
        };
        stl::write(&self.polygon(tolerance), &mut file, stl::StlType::Binary).is_ok()
    }

    /// Write this `Solid` to a STEP file and return true if that was successful.
    ///
    /// STEP files are interpreted in millimeters, while the coordinates are written as they are.
    pub(crate) fn write_step(&self, path: &Path) -> bool {
        let compressed = self.0.compress();
        let step = CompleteStepDisplay::new(StepModel::from(&compressed), Default::default());
        fs::write(path, step.to_string()).is_ok()
    }

    /// Return the surfaces that bound this `Solid`.
    pub(crate) fn faces(&self) -> Vec<Surface> {
        self.0.face_iter().cloned().map(Surface).collect()
    }

    fn polygon(&self, tolerance: f64) -> PolygonMesh {
        self.0.triangulation(tolerance).to_polygon()
    }
}

/// An angle that is guaranteed to close a rotational sweep.
const FULL_TURN: Rad<f64> = Rad(7.);

/// The maximum deviation in meters of the mesh that volumes and centers are measured on.
const MEASURING_TOLERANCE: f64 = 1e-4;
