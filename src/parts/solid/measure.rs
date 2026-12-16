use core::f64::consts::PI;
use std::ops::Mul;

use uom::si::{
    angle::radian,
    area::square_meter,
    f64::{Area, Volume},
    length::meter,
    volume::cubic_meter,
};

use crate::{
    Axis, Dir, Length, Point,
    core::{quadrature::gauss_legendre, tolerance::NEGLIGIBLE_AREA},
    faces::Surface,
};

use super::{
    Curve, EdgeUse, Segment, Solid, SolidFace, Span, angle_on_ellipse, bow::Bow, cross,
    triple_product, turned,
};

/// A volume multiplied by a coordinate of its center of mass.
type Moment = <Volume as Mul<Length>>::Output;

/// The share of a face in the volume of a `Solid` and in the position of its center of mass.
///
/// Following the divergence theorem, every face stands for the cone between itself and the
/// origin. The cones of faces that point towards the origin count negative, so everything
/// outside the solid cancels out.
struct Share {
    volume: Volume,
    moment: [Moment; 3],
}
impl Share {
    fn none() -> Self {
        let volume = Volume::new::<cubic_meter>(0.);
        Self {
            volume,
            moment: [volume * Length::new::<meter>(0.); 3],
        }
    }

    fn of(volume: Volume, center: Point<3>) -> Self {
        Self {
            volume,
            moment: [
                center.x() * volume,
                center.y() * volume,
                center.z() * volume,
            ],
        }
    }

    fn plus(self, other: Self) -> Self {
        Self {
            volume: self.volume + other.volume,
            moment: [
                self.moment[0] + other.moment[0],
                self.moment[1] + other.moment[1],
                self.moment[2] + other.moment[2],
            ],
        }
    }
}

impl Solid {
    /// Return the volume enclosed by this `Solid`.
    pub(crate) fn volume(&self) -> Volume {
        self.total_share().volume
    }

    /// Return the center of mass of this `Solid`.
    pub(crate) fn center(&self) -> Point<3> {
        let total = self.total_share();
        Point::<3>::new(total.moment.map(|moment| moment / total.volume))
    }

    fn total_share(&self) -> Share {
        self.faces
            .iter()
            .map(|face| match face.surface {
                Surface::Plane { origin, normal } => self.share_of_plane(face, origin, normal),
                Surface::Cylinder { axis, radius } => self.share_of_cylinder(face, axis, radius),
                Surface::Sphere { center, radius } => share_of_sphere(self, face, center, radius),
            })
            .fold(Share::none(), Share::plus)
    }

    /// Return the share of a flat face, which is a cone with the face as its base.
    fn share_of_plane(&self, face: &SolidFace, origin: Point<3>, normal: Dir<3>) -> Share {
        let Some((u, v)) = perpendicular_directions(normal) else {
            return Share::none();
        };
        let flatten = |point: Point<3>| {
            let offset = point - origin;
            Point::<2>::new([offset.along(u), offset.along(v)])
        };

        let areas: Vec<(Area, Point<2>)> = face
            .boundaries
            .iter()
            .flatten()
            .flat_map(|edge_use| self.flat_segments(*edge_use, normal, flatten))
            .flat_map(|segment| segment.area_contributions())
            .collect();
        let no_area = Area::new::<square_meter>(0.);
        // negative if the normal of the plane points into the solid
        let area = areas.iter().fold(no_area, |sum, (area, _)| sum + *area);
        if area.abs() < NEGLIGIBLE_AREA {
            return Share::none();
        }
        let center = areas
            .iter()
            .fold(Point::<2>::origin(), |center, (part, part_center)| {
                let share: f64 = (*part / area).into();
                center + *part_center * share
            });
        let center = origin + u * center.x() + v * center.y();

        let height = origin.along(normal);
        // the center of mass of a cone lies a quarter of the way from its base to its apex
        Share::of(height * area / 3., center * 0.75)
    }

    /// Return an edge of a flat face as segments in the coordinates of its plane.
    pub(super) fn flat_segments(
        &self,
        edge_use: EdgeUse,
        plane_normal: Dir<3>,
        flatten: impl Fn(Point<3>) -> Point<2>,
    ) -> Vec<Segment> {
        let (start, end) = self.ends(edge_use);
        let (start, end) = (
            flatten(self.vertices[start.0]),
            flatten(self.vertices[end.0]),
        );
        if let Curve::Ellipse { .. } = self.edges[edge_use.edge.0].curve {
            return self
                .spans(edge_use)
                .into_iter()
                .filter_map(|span| flat_ellipse(span, &flatten))
                .collect();
        }
        match self.edges[edge_use.edge.0].curve {
            Curve::Line => vec![Segment::Line { start, end }],
            Curve::Circle { center, normal } => {
                let center = flatten(center);
                let counter_clockwise = (normal.dot(plane_normal) > 0.) != edge_use.reversed;
                let arc = |start, end| Segment::Arc {
                    start,
                    end,
                    center,
                    counter_clockwise,
                };
                if self.ends(edge_use).0 == self.ends(edge_use).1 {
                    let halfway = flatten(self.point_on_edge(edge_use.edge, 0.5));
                    vec![arc(start, halfway), arc(halfway, start)]
                } else {
                    vec![arc(start, end)]
                }
            }
            Curve::Ellipse { .. } => vec![],
        }
    }

    /// Return the share of a face on a cylinder.
    ///
    /// The face is integrated in strips that run parallel to the axis from the edges of the face
    /// to the height of the origin of the axis. Following Green's theorem, the strips of all
    /// edges cancel out everywhere except on the face itself.
    fn share_of_cylinder(&self, face: &SolidFace, axis: Axis<3>, radius: Length) -> Share {
        let outward = if face.flipped { -1. } else { 1. };
        let around_rule = gauss_legendre(8);
        let along_rule = gauss_legendre(3);
        let mut share = Share::none();

        for edge_use in face.boundaries.iter().flatten() {
            let normal = match self.edges[edge_use.edge.0].curve {
                // straight edges on a cylinder are parallel to its axis and have no strip
                Curve::Line => continue,
                Curve::Circle { normal, .. } => normal,
                // an ellipse around a cylinder turns around the axis at the same rate as its
                // angle changes
                Curve::Ellipse { major, minor, .. } => {
                    let Some(normal) = Curve::ellipse_normal(major, minor) else {
                        continue;
                    };
                    normal
                }
            };
            let turns_with_axis = (normal.dot(axis.direction) > 0.) != edge_use.reversed;
            let direction = if turns_with_axis { 1. } else { -1. };
            let sweep = self.edge_sweep(edge_use.edge).get::<radian>();
            let piece_count = (sweep / (PI / 4.)).ceil().max(1.);

            for piece in 0..piece_count as usize {
                for (position, weight) in &around_rule {
                    let t = (piece as f64 + position) / piece_count;
                    let turned = sweep * weight / piece_count * direction;

                    let on_edge = self.point_on_edge(edge_use.edge, t) - axis.origin;
                    let height = on_edge.along(axis.direction);
                    let radial = on_edge - axis.direction * height;
                    let Ok(radial_direction) = radial.direction_from(Point::<3>::origin()) else {
                        continue;
                    };
                    let normal = if face.flipped {
                        radial_direction.reversed()
                    } else {
                        radial_direction
                    };

                    for (along_position, along_weight) in &along_rule {
                        let point =
                            axis.origin + radial + axis.direction * (height * *along_position);
                        let area = radius * (height * *along_weight) * (-outward * turned);
                        let volume = point.along(normal) * area / 3.;
                        share = share.plus(Share::of(volume, point * 0.75));
                    }
                }
            }
        }
        share
    }
}

/// Return a piece of an ellipse on a plane in the coordinates of the plane.
pub(super) fn flat_ellipse(span: Span, flatten: impl Fn(Point<3>) -> Point<2>) -> Option<Segment> {
    let Curve::Ellipse {
        center,
        major,
        minor,
    } = span.curve
    else {
        return None;
    };
    let from = angle_on_ellipse(center, major, minor, span.start).get::<radian>();
    Some(Segment::Bent {
        start: flatten(span.start),
        end: flatten(span.end),
        bend: Bow::Ellipse {
            center: flatten(center),
            major: flatten(center + major) - flatten(center),
            minor: flatten(center + minor) - flatten(center),
        },
        from,
        to: from + span.sweep().get::<radian>(),
    })
}

/// Return the share of a face on a sphere.
///
/// The cone between the face and the center of the sphere follows from the area of the face.
/// The cone between the face and the origin differs from it by the volume between the boundary
/// of the face, the center and the origin, so integrals along the boundary are sufficient.
fn share_of_sphere(solid: &Solid, face: &SolidFace, center: Point<3>, radius: Length) -> Share {
    // locations on the boundary relative to the center, each with the step along the boundary
    // it stands for
    let rule = gauss_legendre(8);
    let mut steps: Vec<(Point<3>, Point<3>)> = vec![];
    for span in face
        .boundaries
        .iter()
        .flatten()
        .flat_map(|u| solid.spans(*u))
    {
        let Curve::Circle {
            center: middle,
            normal,
        } = span.curve
        else {
            continue;
        };
        let sweep = span.sweep().get::<radian>();
        let piece_count = (sweep / (PI / 4.)).ceil().max(1.);
        for piece in 0..piece_count as usize {
            for (position, weight) in &rule {
                let point = span.point_at((piece as f64 + position) / piece_count);
                let step = turned(normal, point - middle) * (sweep * weight / piece_count);
                steps.push((point - center, step));
            }
        }
    }

    let no_area = Area::new::<square_meter>(0.);
    // the sum of the outward normals over the face
    let leaning = steps.iter().fold([no_area; 3], |sum, (offset, step)| {
        let part = cross(*offset, *step);
        [0, 1, 2].map(|i| sum[i] + part[i] / 2.)
    });
    let Ok(toward) = Dir::<3>::try_from(leaning.map(|component| component.value)) else {
        return Share::none();
    };
    // the middle of the face, which is as far away as possible from the location on the sphere
    // where the integral of the area is not defined
    let toward = if face.flipped {
        toward.reversed()
    } else {
        toward
    };
    // negative if the normals of the sphere point into the solid
    let area = steps.iter().fold(no_area, |sum, (offset, step)| {
        let closeness: f64 = (offset.along(toward) / radius).into();
        sum + triple_product(toward * radius, *offset, direction_of(*step)) * step.norm()
            / (radius * (1. + closeness))
    });

    let dot = |a: Point<3>, b: [Area; 3]| a.x() * b[0] + a.y() * b[1] + a.z() * b[2];
    let center_offset = center - Point::<3>::origin();
    let tilt = dot(center_offset, leaning);
    let volume = (radius * area + tilt) / 3.;

    let zero = volume * Length::new::<meter>(0.);
    let boundary_moment = steps.iter().fold([zero; 3], |sum, (offset, step)| {
        let part = dot(center_offset, cross(*offset, *step));
        [
            sum[0] + offset.x() * part,
            sum[1] + offset.y() * part,
            sum[2] + offset.z() * part,
        ]
    });
    let coordinates = [center.x(), center.y(), center.z()];
    Share {
        volume,
        moment: [0, 1, 2].map(|i| {
            coordinates[i] * (radius * area / 3. + tilt / 4.)
                + radius * radius * leaning[i] / 4.
                + boundary_moment[i] / 12.
        }),
    }
}

/// Return the direction of a displacement or an arbitrary direction if it has no length.
fn direction_of(displacement: Point<3>) -> Dir<3> {
    displacement
        .direction_from(Point::<3>::origin())
        .unwrap_or(Axis::<3>::z().direction)
}

/// Return two directions that are perpendicular to a direction and to each other, so that the
/// three of them form a right-handed coordinate system with the given direction as its z-axis.
pub(super) fn perpendicular_directions(normal: Dir<3>) -> Option<(Dir<3>, Dir<3>)> {
    let [x, y, z] = normal.components();
    let helper = if x.abs() < 0.9 {
        [1., 0., 0.]
    } else {
        [0., 1., 0.]
    };
    let cross = |a: [f64; 3], b: [f64; 3]| {
        [
            a[1] * b[2] - a[2] * b[1],
            a[2] * b[0] - a[0] * b[2],
            a[0] * b[1] - a[1] * b[0],
        ]
    };
    let u = Dir::<3>::try_from(cross(helper, [x, y, z])).ok()?;
    let v = Dir::<3>::try_from(cross([x, y, z], u.components())).ok()?;
    Some((u, v))
}

#[cfg(test)]
pub(super) mod tests {
    use core::f64::consts::PI;

    use approx::{assert_abs_diff_eq, assert_relative_eq};
    use uom::si::volume::cubic_meter;

    use super::super::{EdgeId, SolidEdge, VertexId};
    use super::*;
    use crate::{Axis, IntoAngle, IntoLength, dir, point};

    fn volume(solid: &Solid) -> f64 {
        solid.volume().get::<cubic_meter>()
    }

    fn cuboid() -> Solid {
        Solid::cuboid(point!(1.m(), 1.m(), 1.m()), 1.m(), 2.m(), 3.m()).unwrap()
    }

    /// The half of a sphere around the origin that lies above the xy-plane.
    pub(in crate::parts::solid) fn dome(radius: f64) -> Solid {
        let center = Point::<3>::origin();
        let arc = |start, end| SolidEdge {
            start: VertexId(start),
            end: VertexId(end),
            curve: Curve::Circle {
                center,
                normal: dir!(0, 0, 1),
            },
        };
        let edge_use = |edge, reversed| EdgeUse {
            edge: EdgeId(edge),
            reversed,
        };
        Solid::new(
            vec![
                point!(radius.m(), 0.m(), 0.m()),
                point!(-radius.m(), 0.m(), 0.m()),
            ],
            vec![arc(0, 1), arc(1, 0)],
            vec![
                SolidFace {
                    surface: Surface::Sphere {
                        center,
                        radius: radius.m(),
                    },
                    flipped: false,
                    boundaries: vec![vec![edge_use(0, false), edge_use(1, false)]],
                },
                SolidFace {
                    surface: Surface::Plane {
                        origin: center,
                        normal: dir!(0, 0, -1),
                    },
                    flipped: false,
                    boundaries: vec![vec![edge_use(1, true), edge_use(0, true)]],
                },
            ],
        )
        .unwrap()
    }

    /// A rod around the z-axis that stands on the xy-plane and ends in a tilted plane, which
    /// is at the height `low` above the lowest value of x and `high` above the highest.
    pub(in crate::parts::solid) fn slanted_rod(radius: f64, low: f64, high: f64) -> Solid {
        let (middle, slope) = ((low + high) / 2., (high - low) / (2. * radius));
        let center = Point::<3>::origin();
        let top_center = point!(0.m(), 0.m(), middle.m());
        let edge = |start, end, curve| SolidEdge {
            start: VertexId(start),
            end: VertexId(end),
            curve,
        };
        let arc = Curve::Circle {
            center,
            normal: dir!(0, 0, 1),
        };
        let ellipse = Curve::ellipse(
            top_center,
            point!(radius.m(), 0.m(), (slope * radius).m()),
            point!(0.m(), radius.m(), 0.m()),
        );
        let used = |edge, reversed| EdgeUse {
            edge: EdgeId(edge),
            reversed,
        };
        let wall = |boundary| SolidFace {
            surface: Surface::Cylinder {
                axis: Axis::<3>::z(),
                radius: radius.m(),
            },
            flipped: false,
            boundaries: vec![boundary],
        };
        Solid::new(
            vec![
                point!(radius.m(), 0.m(), 0.m()),
                point!(-radius.m(), 0.m(), 0.m()),
                point!(radius.m(), 0.m(), high.m()),
                point!(-radius.m(), 0.m(), low.m()),
            ],
            vec![
                edge(0, 1, arc),
                edge(1, 0, arc),
                edge(0, 2, Curve::Line),
                edge(1, 3, Curve::Line),
                edge(2, 3, ellipse),
                edge(3, 2, ellipse),
            ],
            vec![
                SolidFace {
                    surface: Surface::Plane {
                        origin: center,
                        normal: dir!(0, 0, -1),
                    },
                    flipped: false,
                    boundaries: vec![vec![used(1, true), used(0, true)]],
                },
                SolidFace {
                    surface: Surface::Plane {
                        origin: top_center,
                        normal: Dir::<3>::try_from([-slope, 0., 1.]).unwrap(),
                    },
                    flipped: false,
                    boundaries: vec![vec![used(4, false), used(5, false)]],
                },
                wall(vec![
                    used(0, false),
                    used(3, false),
                    used(4, true),
                    used(2, true),
                ]),
                wall(vec![
                    used(1, false),
                    used(2, false),
                    used(5, true),
                    used(3, true),
                ]),
            ],
        )
        .unwrap()
    }

    #[test]
    fn volume_and_center_of_a_slanted_rod() {
        let rod = slanted_rod(2., 1., 4.);
        assert_relative_eq!(volume(&rod), PI * 4. * 2.5, max_relative = 1e-11);
        let expected = point!(
            (0.75 * 4. / 10.).m(),
            0.m(),
            (1.25 + 0.75 * 0.75 * 4. / 20.).m()
        );
        assert_abs_diff_eq!(rod.center(), expected, epsilon = 1e-11);
    }

    #[test]
    fn slanted_rod_away_from_the_origin() {
        let axis = Axis::<3>::new(point!(1.m(), -1.m(), 0.5.m()), dir!(3, 2, 1));
        let rod = slanted_rod(2., 1., 4.)
            .rotated_around(axis, 77.deg())
            .translated(point!(5.m(), -3.m(), 2.m()))
            .scaled(point!(1.m(), 1.m(), 1.m()), -0.5);
        assert_relative_eq!(volume(&rod), PI * 4. * 2.5 / 8., max_relative = 1e-10);
        let center = point!(
            (0.75 * 4. / 10.).m(),
            0.m(),
            (1.25 + 0.75 * 0.75 * 4. / 20.).m()
        );
        let moved = center.rotated_around(axis, 77.deg()) + point!(5.m(), -3.m(), 2.m());
        let expected = point!(1.m(), 1.m(), 1.m()) + (moved - point!(1.m(), 1.m(), 1.m())) * -0.5;
        assert_abs_diff_eq!(rod.center(), expected, epsilon = 1e-10);
    }

    #[test]
    fn volume_and_center_of_half_a_sphere() {
        let dome = dome(2.);
        assert_relative_eq!(volume(&dome), 2. / 3. * PI * 8., max_relative = 1e-12);
        assert_abs_diff_eq!(
            dome.center(),
            point!(0.m(), 0.m(), 0.75.m()),
            epsilon = 1e-12
        );
    }

    #[test]
    fn half_a_sphere_away_from_the_origin() {
        let dome = dome(2.)
            .rotated_around(Axis::<3>::x(), 90.deg())
            .translated(point!(3.m(), -4.m(), 5.m()));
        assert_relative_eq!(volume(&dome), 2. / 3. * PI * 8., max_relative = 1e-12);
        assert_abs_diff_eq!(
            dome.center(),
            point!(3.m(), -4.75.m(), 5.m()),
            epsilon = 1e-11
        );
    }

    #[test]
    fn mirrored_half_of_a_sphere() {
        let dome = dome(1.).scaled(point!(0.m(), 0.m(), 1.m()), -1.);
        assert_relative_eq!(volume(&dome), 2. / 3. * PI, max_relative = 1e-12);
        assert_abs_diff_eq!(
            dome.center(),
            point!(0.m(), 0.m(), 1.625.m()),
            epsilon = 1e-12
        );
    }

    #[test]
    fn volume_of_cuboid() {
        assert_relative_eq!(volume(&cuboid()), 6.);
    }

    #[test]
    fn center_of_cuboid() {
        assert_abs_diff_eq!(
            cuboid().center(),
            point!(1.5.m(), 2.m(), 2.5.m()),
            epsilon = 1e-12
        );
    }

    #[test]
    fn volume_of_cylinder() {
        let cylinder = Solid::cylinder(1.m(), 2.m()).unwrap();
        assert_relative_eq!(volume(&cylinder), 2. * PI, max_relative = 1e-13);
    }

    #[test]
    fn center_of_cylinder() {
        let cylinder = Solid::cylinder(1.m(), 2.m()).unwrap();
        assert_abs_diff_eq!(cylinder.center(), point!(0, 0, 0), epsilon = 1e-12);
    }

    #[test]
    fn cylinder_away_from_origin_on_tilted_axis() {
        let axis = Axis::<3>::new(point!(1.m(), 0.m(), 0.m()), dir!(1, 1, 0));
        let cylinder = Solid::cylinder(1.m(), 2.m())
            .unwrap()
            .translated(point!(3.m(), 4.m(), 5.m()))
            .rotated_around(axis, 50.deg());
        let expected_center = point!(3.m(), 4.m(), 5.m()).rotated_around(axis, 50.deg());
        assert_relative_eq!(volume(&cylinder), 2. * PI, max_relative = 1e-12);
        assert_abs_diff_eq!(cylinder.center(), expected_center, epsilon = 1e-11);
    }

    #[test]
    fn volume_of_sphere() {
        let sphere = Solid::sphere(2.m()).unwrap();
        assert_relative_eq!(volume(&sphere), 32. / 3. * PI, max_relative = 1e-14);
    }

    #[test]
    fn center_of_moved_sphere() {
        let sphere = Solid::sphere(2.m())
            .unwrap()
            .translated(point!(1.m(), 2.m(), 3.m()));
        assert_abs_diff_eq!(
            sphere.center(),
            point!(1.m(), 2.m(), 3.m()),
            epsilon = 1e-12
        );
    }

    #[test]
    fn scaling_changes_volume_cubically() {
        let cylinder = Solid::cylinder(1.m(), 2.m())
            .unwrap()
            .scaled(point!(1.m(), 1.m(), 1.m()), 2.);
        assert_relative_eq!(volume(&cylinder), 16. * PI, max_relative = 1e-12);
        assert_abs_diff_eq!(
            cylinder.center(),
            point!(-1.m(), -1.m(), -1.m()),
            epsilon = 1e-11
        );
    }

    #[test]
    fn mirrored_solids_keep_a_positive_volume() {
        let mirrored_cuboid = cuboid().scaled(point!(0, 0, 0), -1.);
        assert_relative_eq!(volume(&mirrored_cuboid), 6.);
        assert_abs_diff_eq!(
            mirrored_cuboid.center(),
            point!(-1.5.m(), -2.m(), -2.5.m()),
            epsilon = 1e-12
        );

        let mirrored_cylinder = Solid::cylinder(1.m(), 2.m())
            .unwrap()
            .translated(point!(0.m(), 3.m(), 0.m()))
            .scaled(point!(0, 0, 0), -1.);
        assert_relative_eq!(volume(&mirrored_cylinder), 2. * PI, max_relative = 1e-12);
        assert_abs_diff_eq!(
            mirrored_cylinder.center(),
            point!(0.m(), -3.m(), 0.m()),
            epsilon = 1e-11
        );
    }
}
