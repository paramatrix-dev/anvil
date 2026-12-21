//! Flat maps of the surfaces of faces, in which the 2D kernel can work on them.

use core::f64::consts::PI;

use uom::si::{angle::radian, f64::Area, length::meter};

use crate::{
    Angle, Axis, Dir, Edge, Length, Plane, Point,
    core::tolerance::COINCIDENCE,
    faces::Surface,
    sketches::{Bend, roots},
};

use super::{
    Curve, Region, Segment, Solid, SolidFace, Span, Track, angle_on_ellipse,
    bow::Bow,
    cross,
    crossing::Crossing,
    measure::{flat_ellipse, perpendicular_directions},
    point_on_ellipse, turned,
};

/// A directed line, circle, ellipse or crossing in space.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Trace {
    Line {
        through: Point<3>,
        direction: Dir<3>,
    },
    /// A circle that runs counter-clockwise around its normal.
    Circle {
        center: Point<3>,
        normal: Dir<3>,
        radius: Length,
    },
    /// A piece of an ellipse that runs from `major` towards `minor`, between two angles from
    /// `major` as they appear when the ellipse is stretched into a circle.
    Ellipse {
        center: Point<3>,
        major: Point<3>,
        minor: Point<3>,
        from: Angle,
        to: Angle,
    },
    /// The whole curve in which a cylinder passes through another cylinder or a sphere.
    Crossing(Crossing),
}
impl Trace {
    pub(crate) fn reversed(&self) -> Self {
        match *self {
            Self::Line { through, direction } => Self::Line {
                through,
                direction: direction.reversed(),
            },
            Self::Circle {
                center,
                normal,
                radius,
            } => Self::Circle {
                center,
                normal: normal.reversed(),
                radius,
            },
            Self::Ellipse {
                center,
                major,
                minor,
                from,
                to,
            } => Self::Ellipse {
                center,
                major,
                minor: minor * -1.,
                from: -to,
                to: -from,
            },
            Self::Crossing(crossing) => Self::Crossing(crossing.reversed()),
        }
    }

    pub(crate) fn curve(&self) -> Curve {
        match *self {
            Self::Line { .. } => Curve::Line,
            Self::Circle { center, normal, .. } => Curve::Circle { center, normal },
            Self::Ellipse {
                center,
                major,
                minor,
                ..
            } => Curve::Ellipse {
                center,
                major,
                minor,
            },
            Self::Crossing(crossing) => Curve::Crossing(crossing),
        }
    }

    /// Return the pieces of an ellipse or crossing between its ends, each of which is at most
    /// half of it.
    fn halves(&self) -> Vec<Span> {
        if let Self::Crossing(crossing) = *self {
            let direction = if crossing.forward { 1. } else { -1. };
            return [(-PI, 0.), (0., PI)]
                .into_iter()
                .filter_map(|(start, end)| {
                    Some(Span {
                        start: crossing.point_at(start * direction)?,
                        end: crossing.point_at(end * direction)?,
                        curve: self.curve(),
                    })
                })
                .collect();
        }
        let Self::Ellipse {
            center,
            major,
            minor,
            from,
            to,
        } = *self
        else {
            return vec![];
        };
        let halfway = (from + to) / 2.;
        let at = |angle: Angle| point_on_ellipse(center, major, minor, angle);
        [(from, halfway), (halfway, to)]
            .into_iter()
            .map(|(start, end)| Span {
                start: at(start),
                end: at(end),
                curve: self.curve(),
            })
            .collect()
    }

    /// Return a point on a circle by its angle from an arbitrary but fixed start.
    fn point_at(center: Point<3>, normal: Dir<3>, radius: Length, angle: f64) -> Option<Point<3>> {
        let (first, second) = perpendicular_directions(normal)?;
        Some(center + first * (radius * angle.cos()) + second * (radius * angle.sin()))
    }

    /// Return an arbitrary point on this trace.
    pub(crate) fn sample(&self) -> Option<Point<3>> {
        match *self {
            Self::Line { through, .. } => Some(through),
            Self::Circle {
                center,
                normal,
                radius,
            } => Self::point_at(center, normal, radius, 0.),
            Self::Ellipse {
                center,
                major,
                minor,
                from,
                to,
            } => Some(point_on_ellipse(center, major, minor, (from + to) / 2.)),
            Self::Crossing(crossing) => crossing.point_at(0.5),
        }
    }

    /// Return the direction of this trace at one of its points.
    pub(crate) fn direction_at(&self, point: Point<3>) -> Option<Dir<3>> {
        match *self {
            Self::Line { direction, .. } => Some(direction),
            Self::Circle { center, normal, .. } => turned(normal, point - center)
                .direction_from(Point::<3>::origin())
                .ok(),
            Self::Ellipse {
                center,
                major,
                minor,
                ..
            } => {
                let angle = angle_on_ellipse(center, major, minor, point);
                (minor * angle.cos().value - major * angle.sin().value)
                    .direction_from(Point::<3>::origin())
                    .ok()
            }
            Self::Crossing(crossing) => crossing
                .velocity_at(crossing.position_of(point)?)?
                .direction_from(Point::<3>::origin())
                .ok(),
        }
    }
}

/// A flat map of a surface as it is seen from outside of a solid.
///
/// Lines and circles on the surface are lines and circles on the map, with the exception of
/// curves on cylinders that are neither parallel to the axis nor run around it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Chart {
    /// The coordinates of a plane whose normal points out of the solid.
    Plane(Plane),
    /// A cylinder rolled out flat, with the distance around the axis as the first coordinate and
    /// the distance along the axis as the second.
    ///
    /// The map is cut open opposite of the direction `toward`, which is its middle.
    Cylinder {
        axis: Axis<3>,
        radius: Length,
        toward: Dir<3>,
        /// The direction a quarter turn counter-clockwise around the axis from `toward`.
        beside: Dir<3>,
        flipped: bool,
    },
    /// A sphere projected from one of its points onto the plane that touches it on the opposite
    /// side, where `toward` points.
    ///
    /// The map ends at a distance of `reach` from its middle, because it would grow without
    /// limit towards the point it is projected from.
    Sphere {
        center: Point<3>,
        radius: Length,
        toward: Dir<3>,
        right: Dir<3>,
        up: Dir<3>,
        flipped: bool,
        reach: Length,
    },
}

impl Chart {
    pub(crate) fn surface(&self) -> Surface {
        match *self {
            Self::Plane(plane) => Surface::Plane {
                origin: plane.origin(),
                normal: plane.normal(),
            },
            Self::Cylinder { axis, radius, .. } => Surface::Cylinder { axis, radius },
            Self::Sphere { center, radius, .. } => Surface::Sphere { center, radius },
        }
    }

    /// Return true if the normals of the surface point into the solid.
    pub(crate) fn flipped(&self) -> bool {
        match *self {
            Self::Plane(_) => false,
            Self::Cylinder { flipped, .. } | Self::Sphere { flipped, .. } => flipped,
        }
    }

    /// Return the direction that points out of the solid at a point on the surface.
    pub(crate) fn outward_at(&self, point: Point<3>) -> Option<Dir<3>> {
        let normal = self.surface().normal_at(point)?;
        Some(if self.flipped() {
            normal.reversed()
        } else {
            normal
        })
    }

    /// Return the map of the same surface as it is seen from inside of the solid, which is
    /// mirrored along the first coordinate.
    pub(crate) fn seen_from_behind(&self) -> Option<Self> {
        Some(match *self {
            Self::Plane(plane) => {
                Self::Plane(Plane::new(plane.origin(), plane.x().reversed(), plane.y()).ok()?)
            }
            Self::Cylinder {
                axis,
                radius,
                toward,
                beside,
                flipped,
            } => Self::Cylinder {
                axis,
                radius,
                toward,
                beside,
                flipped: !flipped,
            },
            Self::Sphere {
                center,
                radius,
                toward,
                right,
                up,
                flipped,
                reach,
            } => Self::Sphere {
                center,
                radius,
                toward,
                right,
                up,
                flipped: !flipped,
                reach,
            },
        })
    }

    /// Return the coordinates of a point on the surface.
    pub(crate) fn flatten(&self, point: Point<3>) -> Point<2> {
        match *self {
            Self::Plane(plane) => point.to_2d(plane),
            Self::Cylinder {
                axis,
                radius,
                toward,
                beside,
                flipped,
            } => {
                let offset = point - axis.origin;
                let angle = offset.along(beside).atan2(offset.along(toward));
                let around = radius * angle.get::<radian>();
                Point::<2>::new([
                    if flipped { -around } else { around },
                    offset.along(axis.direction),
                ])
            }
            Self::Sphere {
                center,
                radius,
                toward,
                right,
                up,
                flipped,
                ..
            } => {
                let from_pole = point - (center - toward * radius);
                let stretch: f64 = (radius * 2. / from_pole.along(toward)).into();
                let on_plane = from_pole * stretch;
                let across = on_plane.along(right);
                Point::<2>::new([if flipped { -across } else { across }, on_plane.along(up)])
            }
        }
    }

    /// Return the point on the surface at the given coordinates.
    pub(crate) fn lift(&self, point: Point<2>) -> Point<3> {
        match *self {
            Self::Plane(plane) => point.to_3d(plane),
            Self::Cylinder {
                axis,
                radius,
                toward,
                beside,
                flipped,
            } => {
                let angle: f64 = (point.x() / radius).into();
                let angle = if flipped { -angle } else { angle };
                axis.origin
                    + axis.direction * point.y()
                    + toward * (radius * angle.cos())
                    + beside * (radius * angle.sin())
            }
            Self::Sphere {
                center,
                radius,
                toward,
                right,
                up,
                flipped,
                ..
            } => {
                let across = if flipped { -point.x() } else { point.x() };
                let from_pole = toward * (radius * 2.) + right * across + up * point.y();
                let diameter_squared = radius * radius * 4.;
                let shrink: f64 = (diameter_squared / (diameter_squared + point.dot(point))).into();
                center - toward * radius + from_pole * shrink
            }
        }
    }

    /// Return a line, circle or ellipse on the surface as it appears on the map or `None` if it
    /// is another kind of curve there.
    ///
    /// An ellipse that crosses the line where the map of a cylinder is cut open is divided
    /// there.
    pub(crate) fn tracks_of(&self, trace: Trace) -> Option<Vec<Track>> {
        if let Trace::Ellipse { .. } | Trace::Crossing(_) = trace {
            let tracks: Vec<Track> = trace
                .halves()
                .into_iter()
                .flat_map(|half| self.segments_of(half))
                .filter_map(|segment| match segment {
                    Segment::Bent { bend, from, to, .. } => Some(Track::Bent { bend, from, to }),
                    _ => None,
                })
                .collect();
            // a crossing may lie beyond the ends of the map of one of its surfaces as a whole
            let may_be_hidden =
                matches!(trace, Trace::Crossing(_)) && !matches!(self, Self::Plane(_));
            return (may_be_hidden || !tracks.is_empty()).then_some(tracks);
        }
        self.track_of(trace).map(|track| vec![track])
    }

    fn track_of(&self, trace: Trace) -> Option<Track> {
        match (*self, trace) {
            (_, Trace::Ellipse { .. } | Trace::Crossing(_)) => None,
            (Self::Plane(plane), Trace::Line { through, direction }) => Some(Track::Line {
                through: through.to_2d(plane),
                direction: Dir::<2>::try_from([direction.dot(plane.x()), direction.dot(plane.y())])
                    .ok()?,
            }),
            (
                Self::Plane(plane),
                Trace::Circle {
                    center,
                    normal,
                    radius,
                },
            ) => Some(Track::Circle {
                center: center.to_2d(plane),
                radius,
                counter_clockwise: normal.dot(plane.normal()) > 0.,
            }),
            (Self::Cylinder { axis, .. }, Trace::Line { through, direction }) => {
                let upward = direction.dot(axis.direction) > 0.;
                Some(Track::Line {
                    through: self.flatten(through),
                    direction: Dir::<2>::try_from([0., if upward { 1. } else { -1. }]).ok()?,
                })
            }
            (Self::Cylinder { axis, flipped, .. }, Trace::Circle { center, normal, .. }) => {
                let with_map = (normal.dot(axis.direction) > 0.) != flipped;
                let zero = Length::new::<meter>(0.);
                Some(Track::Line {
                    through: Point::<2>::new([zero, (center - axis.origin).along(axis.direction)]),
                    direction: Dir::<2>::try_from([if with_map { 1. } else { -1. }, 0.]).ok()?,
                })
            }
            (Self::Sphere { .. }, Trace::Line { .. }) => None,
            (
                Self::Sphere {
                    center: middle,
                    radius: size,
                    toward,
                    ..
                },
                Trace::Circle {
                    center,
                    normal,
                    radius,
                },
            ) => {
                let (first, second) = perpendicular_directions(normal)?;
                // the angle at which the circle is furthest away from where the map has no end
                let furthest = second.dot(toward).atan2(first.dot(toward));
                let at = |angle: f64| {
                    Trace::point_at(center, normal, radius, furthest + angle)
                        .map(|point| self.flatten(point))
                };
                let pole = middle - toward * size;
                if (pole - center).along(normal).abs() < COINCIDENCE {
                    let (before, after) = (at(-PI / 2.)?, at(PI / 2.)?);
                    return Some(Track::Line {
                        through: before,
                        direction: after.direction_from(before).ok()?,
                    });
                }
                let (start, halfway, end) = (at(0.)?, at(PI * 2. / 3.)?, at(PI * 4. / 3.)?);
                match Segment::from_edge(&Edge::Arc(start, halfway, end))[..] {
                    [
                        Segment::Arc {
                            center,
                            counter_clockwise,
                            ..
                        },
                    ] => Some(Track::Circle {
                        center,
                        radius: start.distance_to(center),
                        counter_clockwise,
                    }),
                    _ => Some(Track::Line {
                        through: start,
                        direction: end.direction_from(start).ok()?,
                    }),
                }
            }
        }
    }

    /// Return a piece of a line or circle on the surface as it appears on the map, without what
    /// lies beyond the ends of the map.
    ///
    /// Pieces that cross the line where the map of a cylinder is cut open are divided there.
    pub(crate) fn segments_of(&self, span: Span) -> Vec<Segment> {
        match (*self, span.curve) {
            (Self::Plane(plane), Curve::Line) => vec![Segment::Line {
                start: span.start.to_2d(plane),
                end: span.end.to_2d(plane),
            }],
            (Self::Plane(plane), Curve::Circle { center, normal }) => vec![Segment::Arc {
                start: span.start.to_2d(plane),
                end: span.end.to_2d(plane),
                center: center.to_2d(plane),
                counter_clockwise: normal.dot(plane.normal()) > 0.,
            }],
            (Self::Cylinder { radius, .. }, Curve::Line) => {
                let (start, end) = (self.flatten(span.start), self.flatten(span.end));
                let edge = radius * PI;
                let around = if start.x().abs() > edge - COINCIDENCE {
                    // on the cut, the piece belongs to the end of the map it has on its right
                    if end.y() > start.y() { edge } else { -edge }
                } else {
                    start.x()
                };
                vec![Segment::Line {
                    start: Point::<2>::new([around, start.y()]),
                    end: Point::<2>::new([around, end.y()]),
                }]
            }
            (
                Self::Cylinder {
                    axis,
                    radius,
                    flipped,
                    ..
                },
                Curve::Circle { normal, .. },
            ) => {
                let start = self.flatten(span.start);
                let edge = radius * PI;
                let direction = if (normal.dot(axis.direction) > 0.) != flipped {
                    1.
                } else {
                    -1.
                };
                let from = if start.x().abs() > edge - COINCIDENCE {
                    edge * -direction
                } else {
                    start.x()
                };
                let to = from + radius * span.sweep().get::<radian>() * direction;
                let line = |from: Length, to: Length| Segment::Line {
                    start: Point::<2>::new([from, start.y()]),
                    end: Point::<2>::new([to, start.y()]),
                };
                let pieces = if to.abs() > edge + COINCIDENCE {
                    vec![
                        line(from, edge * direction),
                        line(edge * -direction, to - edge * (2. * direction)),
                    ]
                } else if to.abs() > edge - COINCIDENCE {
                    vec![line(from, edge * direction)]
                } else {
                    vec![line(from, to)]
                };
                pieces
                    .into_iter()
                    .filter(|piece| piece.length() > COINCIDENCE)
                    .collect()
            }
            (Self::Plane(plane), Curve::Ellipse { .. }) => {
                flat_ellipse(span, |point| point.to_2d(plane))
                    .into_iter()
                    .collect()
            }
            (
                Self::Cylinder {
                    axis,
                    radius,
                    toward,
                    beside,
                    flipped,
                },
                Curve::Ellipse {
                    center,
                    major,
                    minor,
                },
            ) => {
                let Some(normal) = Curve::ellipse_normal(major, minor) else {
                    return vec![];
                };
                let steepness = normal.dot(axis.direction);
                if steepness.abs() < 1e-9 {
                    return vec![];
                }
                let side = if flipped { -1. } else { 1. };
                let bend = Bow::Wave {
                    radius,
                    middle: (center - axis.origin).along(normal) / steepness,
                    cosine: radius * (-toward.dot(normal) / steepness),
                    sine: radius * (-beside.dot(normal) / steepness * side),
                    mirrored: false,
                };
                // the direction in which the first coordinate changes along the ellipse
                let direction = steepness.signum() * side;
                let (start, end) = (self.flatten(span.start), self.flatten(span.end));
                let tolerance: f64 = (COINCIDENCE / radius).into();
                let mut from: f64 = (start.x() / radius).into();
                if from.abs() > PI - tolerance {
                    // on the cut, the piece starts at the end of the map it leads away from
                    from = -PI * direction;
                }
                let to = from + span.sweep().get::<radian>() * direction;
                let piece = |from: f64, to: f64, start: Length, end: Length| Segment::Bent {
                    start: Point::<2>::new([radius * from, start]),
                    end: Point::<2>::new([radius * to, end]),
                    bend,
                    from,
                    to,
                };
                let pieces = if to.abs() > PI + tolerance {
                    let edge = PI * direction;
                    let on_cut = bend.point_at(edge).y();
                    vec![
                        piece(from, edge, start.y(), on_cut),
                        piece(-edge, to - edge * 2., on_cut, end.y()),
                    ]
                } else if to.abs() > PI - tolerance {
                    vec![piece(from, PI * direction, start.y(), end.y())]
                } else {
                    vec![piece(from, to, start.y(), end.y())]
                };
                pieces
                    .into_iter()
                    .filter(|piece| piece.length() > COINCIDENCE)
                    .collect()
            }
            (Self::Sphere { .. }, Curve::Ellipse { .. }) => vec![],
            (Self::Plane(_), Curve::Crossing(_)) => vec![],
            (_, Curve::Crossing(crossing)) => self.crossing_segments(span, crossing),
            (Self::Sphere { .. }, Curve::Line) => vec![],
            (Self::Sphere { .. }, Curve::Circle { .. }) => self
                .within_reach(span)
                .into_iter()
                .flat_map(|piece| {
                    Segment::from_edge(&Edge::Arc(
                        self.flatten(piece.start),
                        self.flatten(piece.point_at(0.5)),
                        self.flatten(piece.end),
                    ))
                })
                .collect(),
        }
    }

    /// Return a piece of a crossing on one of its surfaces as it appears on the map of the
    /// surface, without what lies beyond the ends of the map.
    fn crossing_segments(&self, span: Span, crossing: Crossing) -> Vec<Segment> {
        let Some(from) = crossing.position_of(span.start) else {
            return vec![];
        };
        let direction = if crossing.forward { 1. } else { -1. };
        let to = from + span.sweep().get::<radian>() * direction;
        let point_at = |position: f64| crossing.point_at(position).unwrap_or(span.start);

        // how far the curve is beyond the end of the map, which also is zero in the middle of
        // the map of a cylinder
        let beyond = |position: f64| match *self {
            Self::Plane(_) => -1.,
            Self::Cylinder { axis, beside, .. } => {
                (point_at(position) - axis.origin).along(beside).value
            }
            Self::Sphere {
                center,
                radius,
                toward,
                reach,
                ..
            } => {
                let slope: f64 = (reach / (radius * 2.)).into();
                let end_height = radius * ((1. - slope * slope) / (1. + slope * slope));
                (end_height - (point_at(position) - center).along(toward)).value
            }
        };
        let is_in_the_middle = |position: f64| match *self {
            Self::Cylinder { axis, toward, .. } => {
                (point_at(position) - axis.origin).along(toward).value > 0.
            }
            _ => false,
        };
        let mut cuts: Vec<f64> = roots(beyond, from, to, COINCIDENCE.value)
            .into_iter()
            .filter(|position| !is_in_the_middle(*position))
            .collect();
        cuts.extend([from, to]);
        cuts.sort_by(f64::total_cmp);
        cuts.dedup_by(|a, b| (*a - *b).abs() < 1e-12);
        if to < from {
            cuts.reverse();
        }

        let mut pieces = vec![];
        for pair in cuts.windows(2) {
            if let Self::Sphere { .. } = *self {
                // where a piece only touches the end of the map, it is neither inside nor
                // outside
                let clearest = [0.25, 0.5, 0.75]
                    .map(|share| beyond(pair[0] + (pair[1] - pair[0]) * share))
                    .into_iter()
                    .max_by(|a, b| a.abs().total_cmp(&b.abs()));
                if clearest.is_some_and(|beyond| beyond >= 0.) {
                    continue;
                }
            }
            self.divide_crossing(crossing, pair[0], pair[1], 6, &mut pieces);
        }
        pieces
            .into_iter()
            .filter(|piece| piece.length() > COINCIDENCE)
            .collect()
    }

    /// Add a piece of a crossing between two positions to the pieces on this map, in parts
    /// that are short enough to be told apart from their copies a full turn around a cylinder.
    fn divide_crossing(
        &self,
        crossing: Crossing,
        from: f64,
        to: f64,
        depth: usize,
        pieces: &mut Vec<Segment>,
    ) {
        let middle = (from + to) / 2.;
        let flat_at = |position: f64| crossing.point_at(position).map(|point| self.flatten(point));
        let around = match (*self, flat_at(middle)) {
            (Self::Cylinder { radius, .. }, Some(flat)) => {
                let around: f64 = (flat.x() / radius).into();
                // the angle around the axis the piece turns by
                let turn: f64 = (0..8)
                    .filter_map(|step| {
                        let at = |step: usize| flat_at(from + (to - from) * (step as f64 / 8.));
                        let change: f64 = ((at(step + 1)?.x() - at(step)?.x()) / radius).into();
                        Some(((change + PI).rem_euclid(2. * PI) - PI).abs())
                    })
                    .sum();
                if turn > 1.5 && depth > 0 {
                    self.divide_crossing(crossing, from, middle, depth - 1, pieces);
                    self.divide_crossing(crossing, middle, to, depth - 1, pieces);
                    return;
                }
                around
            }
            _ => 0.,
        };
        let bend = Bow::Crossing {
            crossing,
            chart: *self,
            around,
        };
        pieces.push(Segment::Bent {
            start: bend.point_at(from),
            end: bend.point_at(to),
            bend,
            from,
            to,
        });
    }

    /// Return the parts of a piece of a circle that lie on the map of a sphere.
    fn within_reach(&self, span: Span) -> Vec<Span> {
        let (
            Self::Sphere {
                center: middle,
                radius,
                toward,
                reach,
                ..
            },
            Curve::Circle { center, normal },
        ) = (*self, span.curve)
        else {
            return vec![span];
        };
        // the map ends at a circle on the sphere, which lies in a plane at this height
        let slope: f64 = (reach / (radius * 2.)).into();
        let end_height = radius * ((1. - slope * slope) / (1. + slope * slope));
        let from_center = span.start - center;
        let cosine_part = from_center.along(toward);
        let sine_part = turned(normal, from_center).along(toward);
        let constant_part = (center - middle).along(toward) - end_height;
        let height_at =
            |angle: f64| cosine_part * angle.cos() + sine_part * angle.sin() + constant_part;

        let sweep = span.sweep().get::<radian>();
        let mut cuts = vec![0.];
        let amplitude = (cosine_part * cosine_part + sine_part * sine_part).sqrt();
        // a circle that only touches the end of the map does not cross it
        if amplitude > constant_part.abs() + COINCIDENCE {
            let base = sine_part.atan2(cosine_part).get::<radian>();
            let ratio: f64 = (-constant_part / amplitude).into();
            let mut crossings: Vec<f64> = [base + ratio.acos(), base - ratio.acos()]
                .into_iter()
                .map(|angle| angle.rem_euclid(2. * PI))
                .filter(|angle| *angle > 0. && *angle < sweep)
                .collect();
            crossings.sort_by(f64::total_cmp);
            cuts.extend(crossings);
        }
        cuts.push(sweep);

        cuts.windows(2)
            .filter(|pair| {
                // where a piece only touches the end of the map, it is neither inside nor outside
                let clearest = [0.25, 0.5, 0.75]
                    .map(|share| height_at(pair[0] + (pair[1] - pair[0]) * share))
                    .into_iter()
                    .max_by(|a, b| a.abs().value.total_cmp(&b.abs().value));
                clearest.is_some_and(|height| height > Length::new::<meter>(0.))
            })
            .map(|pair| Span {
                start: span.point_at(pair[0] / sweep),
                end: span.point_at(pair[1] / sweep),
                curve: span.curve,
            })
            .filter(|piece| !piece.start.is_close_to(piece.end))
            .collect()
    }

    /// Return a piece of a boundary on the map as the piece of a line, circle or ellipse it
    /// stands for or `None` if it stands for another kind of curve.
    pub(crate) fn span_of(&self, segment: Segment) -> Option<Span> {
        let (start, end) = (self.lift(segment.start()), self.lift(segment.end()));
        let curve = match (*self, segment) {
            (
                Self::Plane(plane),
                Segment::Bent {
                    bend:
                        Bow::Ellipse {
                            center,
                            major,
                            minor,
                        },
                    from,
                    to,
                    ..
                },
            ) => {
                let lifted = |displacement: Point<2>| {
                    plane.x() * displacement.x() + plane.y() * displacement.y()
                };
                Curve::Ellipse {
                    center: center.to_3d(plane),
                    major: lifted(major),
                    minor: lifted(minor) * (to - from).signum(),
                }
            }
            (
                Self::Cylinder {
                    axis,
                    radius,
                    toward,
                    beside,
                    flipped,
                },
                Segment::Bent {
                    bend:
                        Bow::Wave {
                            middle,
                            cosine,
                            sine,
                            mirrored,
                            ..
                        },
                    from,
                    to,
                    ..
                },
            ) => {
                // the angle around the axis rises with the position along the wave unless the
                // map is seen from inside or mirrored
                let side = if flipped != mirrored { -1. } else { 1. };
                Curve::ellipse(
                    axis.origin + axis.direction * middle,
                    toward * radius + axis.direction * cosine,
                    (beside * radius + axis.direction * (sine * side))
                        * (side * (to - from).signum()),
                )
            }
            (
                Self::Cylinder { .. } | Self::Sphere { .. },
                Segment::Bent {
                    bend: Bow::Crossing { crossing, .. },
                    from,
                    to,
                    ..
                },
            ) => Curve::Crossing(Crossing {
                forward: to > from,
                ..crossing
            }),
            (_, Segment::Bent { .. }) => return None,
            (Self::Plane(_), Segment::Line { .. }) => Curve::Line,
            (
                Self::Plane(plane),
                Segment::Arc {
                    center,
                    counter_clockwise,
                    ..
                },
            ) => Curve::Circle {
                center: center.to_3d(plane),
                normal: if counter_clockwise {
                    plane.normal()
                } else {
                    plane.normal().reversed()
                },
            },
            (Self::Cylinder { axis, flipped, .. }, Segment::Line { start, end }) => {
                let across = end.x() - start.x();
                if across.abs() < COINCIDENCE {
                    Curve::Line
                } else if (end.y() - start.y()).abs() < COINCIDENCE {
                    let with_axis = across.is_sign_positive() != flipped;
                    Curve::Circle {
                        center: axis.origin + axis.direction * start.y(),
                        normal: if with_axis {
                            axis.direction
                        } else {
                            axis.direction.reversed()
                        },
                    }
                } else {
                    return None;
                }
            }
            (Self::Cylinder { .. }, Segment::Arc { .. }) => return None,
            (Self::Sphere { center, .. }, _) => {
                // the circle through three points on a sphere
                let halfway = self.lift(segment.midpoint());
                let normal = cross(halfway - start, end - halfway);
                let normal = Dir::<3>::try_from(normal.map(|component| component.value)).ok()?;
                Curve::Circle {
                    center: center + normal * (start - center).along(normal),
                    normal,
                }
            }
        };
        Some(Span { start, end, curve })
    }

    /// Return the pieces along the ends of the map that are missing to turn the given pieces
    /// into closed boundaries.
    ///
    /// Boundaries are counter-clockwise, so the end of the map is followed from where a piece
    /// ends on it to where the next one starts on it.
    pub(crate) fn closing(&self, pieces: &[Segment]) -> Vec<Segment> {
        match *self {
            Self::Plane(_) => vec![],
            Self::Cylinder { radius, .. } => [1., -1.]
                .into_iter()
                .flat_map(|side| {
                    let edge = radius * (PI * side);
                    let is_on_edge = |point: &Point<2>| (point.x() - edge).abs() < COINCIDENCE;
                    // the right end of the map is followed upwards and the left one downwards
                    let position = |point: &Point<2>| point.y().value * side;
                    bridge(pieces, is_on_edge, position, false, |start, end| {
                        Segment::Line { start, end }
                    })
                })
                .collect(),
            Self::Sphere { radius, reach, .. } => {
                let slope: f64 = (reach / (radius * 2.)).into();
                let slack = (reach * 1e-9 + COINCIDENCE) * (10. * (1. + slope * slope));
                let origin = Point::<2>::origin();
                let is_on_edge =
                    |point: &Point<2>| (point.distance_to(origin) - reach).abs() < slack;
                let position = |point: &Point<2>| point.angle().get::<radian>();
                bridge(pieces, is_on_edge, position, true, |start, end| {
                    Segment::Arc {
                        start,
                        end,
                        center: origin,
                        counter_clockwise: true,
                    }
                })
            }
        }
    }
}

/// Return the direction of the sum of the outward directions over a face in square meters, or
/// `None` if it is too small to be more than a rounding error, like for a face that runs all
/// the way around its surface.
fn significant_direction(leaning: [f64; 3], radius: Length) -> Option<Dir<3>> {
    let size = leaning
        .iter()
        .map(|component| component * component)
        .sum::<f64>()
        .sqrt();
    if size < radius.value * radius.value * 1e-9 {
        return None;
    }
    Dir::<3>::try_from(leaning).ok()
}

/// Connect every end of a piece on the end of a map to the next start of a piece on it.
fn bridge(
    pieces: &[Segment],
    is_on_edge: impl Fn(&Point<2>) -> bool,
    position: impl Fn(&Point<2>) -> f64,
    wraps_around: bool,
    connection: impl Fn(Point<2>, Point<2>) -> Segment,
) -> Vec<Segment> {
    let on_edge = |points: Vec<Point<2>>| {
        let mut points: Vec<(f64, Point<2>)> = points
            .into_iter()
            .filter(&is_on_edge)
            .map(|point| (position(&point), point))
            .collect();
        points.sort_by(|a, b| a.0.total_cmp(&b.0));
        points
    };
    let leaving = on_edge(pieces.iter().map(Segment::end).collect());
    let mut entering = on_edge(pieces.iter().map(Segment::start).collect());

    let mut connections = vec![];
    for (left_at, end) in leaving {
        let next = entering
            .iter()
            .position(|(entered_at, start)| *entered_at >= left_at || start.is_close_to(end))
            .or(if wraps_around && !entering.is_empty() {
                Some(0)
            } else {
                None
            });
        if let Some(index) = next {
            let (_, start) = entering.remove(index);
            if !start.is_close_to(end) {
                connections.push(connection(end, start));
            }
        }
    }
    connections
}

impl Solid {
    /// Return the map of the surface of a face, with the face in its middle.
    ///
    /// Faces on cylinders and spheres must not reach further than a quarter turn from their
    /// middle. `None` is returned for closed surfaces without a boundary.
    pub(crate) fn chart_of(&self, face: &SolidFace) -> Option<Chart> {
        match face.surface {
            Surface::Plane { origin, normal } => {
                let outward = if face.flipped {
                    normal.reversed()
                } else {
                    normal
                };
                let (x, y) = perpendicular_directions(outward)?;
                Some(Chart::Plane(Plane::new(origin, x, y).ok()?))
            }
            Surface::Cylinder { axis, radius } => {
                let [x, y, z] = self
                    .leaning(face, axis.origin)
                    .map(|component| component.value);
                let [a, b, c] = axis.direction.components();
                let along = x * a + y * b + z * c;
                let across = [x - a * along, y - b * along, z - c * along];
                let toward = significant_direction(across, radius)?;
                let toward = if face.flipped {
                    toward.reversed()
                } else {
                    toward
                };
                Some(Chart::Cylinder {
                    axis,
                    radius,
                    toward,
                    beside: axis.direction.perpendicular_to(toward)?,
                    flipped: face.flipped,
                })
            }
            Surface::Sphere { center, radius } => {
                let leaning = self.leaning(face, center).map(|component| component.value);
                let toward = significant_direction(leaning, radius)?;
                let toward = if face.flipped {
                    toward.reversed()
                } else {
                    toward
                };
                let (right, up) = perpendicular_directions(toward)?;
                Some(Chart::Sphere {
                    center,
                    radius,
                    toward,
                    right,
                    up,
                    flipped: face.flipped,
                    // almost without limit
                    reach: radius * 1e6,
                })
            }
        }
    }

    /// Return the sum of the directions that point out of the solid over the area of a face,
    /// which follows from its boundary alone.
    fn leaning(&self, face: &SolidFace, reference: Point<3>) -> [Area; 3] {
        let mut total = cross(Point::<3>::origin(), Point::<3>::origin());
        for span in face
            .boundaries
            .iter()
            .flatten()
            .flat_map(|u| self.spans(*u))
        {
            let part = match span.curve {
                Curve::Line => cross(span.start - reference, span.end - reference),
                Curve::Circle { center, normal } => {
                    let radius = span.start.distance_to(center);
                    let turn = radius * radius * span.sweep().get::<radian>();
                    let shift = cross(center - reference, span.end - span.start);
                    let [x, y, z] = normal.components();
                    [
                        shift[0] + turn * x,
                        shift[1] + turn * y,
                        shift[2] + turn * z,
                    ]
                }
                Curve::Ellipse {
                    center,
                    major,
                    minor,
                } => {
                    let turn = cross(major, minor);
                    let sweep = span.sweep().get::<radian>();
                    let shift = cross(center - reference, span.end - span.start);
                    [0, 1, 2].map(|i| shift[i] + turn[i] * sweep)
                }
                Curve::Crossing(_) => {
                    let at = |step: usize| span.point_at(step as f64 / 32.) - reference;
                    (0..32).fold(cross(reference, reference), |sum, step| {
                        let part = cross(at(step), at(step + 1));
                        [0, 1, 2].map(|i| sum[i] + part[i])
                    })
                }
            };
            total = [0, 1, 2].map(|i| total[i] + part[i] / 2.);
        }
        total
    }

    /// Return the map of the surface of a face and the area of the face on it.
    pub(crate) fn face_region(&self, face: &SolidFace) -> Option<(Chart, Region)> {
        let chart = self.chart_of(face)?;
        let boundaries = face
            .boundaries
            .iter()
            .map(|boundary| {
                boundary
                    .iter()
                    .flat_map(|edge_use| self.spans(*edge_use))
                    .flat_map(|span| chart.segments_of(span))
                    .collect()
            })
            .collect();
        let region = Region::from_boundaries(boundaries)?;
        match chart {
            Chart::Sphere {
                center,
                radius,
                toward,
                right,
                up,
                flipped,
                ..
            } => Some((
                Chart::Sphere {
                    center,
                    radius,
                    toward,
                    right,
                    up,
                    flipped,
                    // the map only has to cover the face and what is right next to it
                    reach: region.extent() * 2.,
                },
                region,
            )),
            _ => Some((chart, region)),
        }
    }
}

#[cfg(test)]
mod tests {
    use core::f64::consts::PI;

    use approx::{assert_abs_diff_eq, assert_relative_eq};
    use uom::si::area::square_meter;

    use super::super::measure::tests::{dome, slanted_rod};
    use super::*;
    use crate::{Angle, IntoLength, dir, point, sketches};

    fn disc(radius: f64) -> Vec<Edge> {
        vec![
            Edge::Arc(
                point!(radius.m(), 0.m()),
                point!(0.m(), radius.m()),
                point!(-radius.m(), 0.m()),
            ),
            Edge::Arc(
                point!(-radius.m(), 0.m()),
                point!(0.m(), -radius.m()),
                point!(radius.m(), 0.m()),
            ),
        ]
    }

    fn square(size: f64) -> Vec<Edge> {
        let corners = [
            point!(-size.m(), -size.m()),
            point!(size.m(), -size.m()),
            point!(size.m(), size.m()),
            point!(-size.m(), size.m()),
        ];
        (0..4)
            .map(|i| Edge::Line(corners[i], corners[(i + 1) % 4]))
            .collect()
    }

    fn rod() -> Solid {
        let area = sketches::Area {
            boundary: disc(1.),
            holes: vec![],
        };
        Solid::extrusion(&[area], Plane::xy(), 3.m()).unwrap()
    }

    fn drilled_block() -> Solid {
        let mut hole = disc(1.);
        hole.reverse();
        let hole = hole
            .iter()
            .map(|edge| match *edge {
                Edge::Arc(start, mid, end) => Edge::Arc(end, mid, start),
                Edge::Line(start, end) => Edge::Line(end, start),
            })
            .collect();
        let area = sketches::Area {
            boundary: square(2.),
            holes: vec![hole],
        };
        Solid::extrusion(&[area], Plane::xy(), 3.m()).unwrap()
    }

    fn curved_faces(solid: &Solid) -> Vec<(Chart, Region)> {
        solid
            .faces()
            .iter()
            .filter(|face| !matches!(face.surface, Surface::Plane { .. }))
            .map(|face| solid.face_region(face).unwrap())
            .collect()
    }

    #[test]
    fn half_of_a_cylinder_is_a_rectangle() {
        let faces = curved_faces(&rod());
        assert_eq!(faces.len(), 2);
        for (chart, region) in faces {
            assert_relative_eq!(region.area().get::<square_meter>(), 3. * PI);
            assert_abs_diff_eq!(region.center(), point!(0.m(), 1.5.m()), epsilon = 1e-12);
            assert!(!chart.flipped());
        }
    }

    #[test]
    fn wall_of_a_hole_is_seen_from_inside() {
        let faces = curved_faces(&drilled_block());
        assert_eq!(faces.len(), 2);
        for (chart, region) in faces {
            assert_relative_eq!(region.area().get::<square_meter>(), 3. * PI);
            assert!(chart.flipped());
            let middle = chart.lift(region.center());
            let outward = chart.outward_at(middle).unwrap();
            let Chart::Cylinder { toward, .. } = chart else {
                panic!("not a cylinder");
            };
            assert_abs_diff_eq!(outward, toward.reversed(), epsilon = 1e-12);
        }
    }

    #[test]
    fn half_of_a_sphere_is_a_disc() {
        let dome = dome(1.);
        let (chart, region) = dome.face_region(&dome.faces()[0]).unwrap();
        assert_relative_eq!(region.area().get::<square_meter>(), 4. * PI);
        assert_abs_diff_eq!(region.center(), point!(0, 0), epsilon = 1e-12);
        let Chart::Sphere { toward, reach, .. } = chart else {
            panic!("not a sphere");
        };
        assert_abs_diff_eq!(toward, dir!(0, 0, 1));
        assert_relative_eq!(reach.value, 4.);
    }

    #[test]
    fn points_keep_their_place_when_flattened_and_lifted() {
        let dome = dome(1.).translated(point!(1.m(), 2.m(), 3.m()));
        let on_dome = point!(1.6.m(), 2.m(), 3.8.m());
        let on_rod = point!(0.6.m(), -0.8.m(), 2.m());
        let on_wall = point!(-0.8.m(), 0.6.m(), 1.m());
        let cases = [
            (dome.face_region(&dome.faces()[0]).unwrap().0, on_dome),
            (curved_faces(&rod())[0].0, on_rod),
            (curved_faces(&rod())[1].0, on_rod),
            (curved_faces(&drilled_block())[0].0, on_wall),
            (curved_faces(&drilled_block())[1].0, on_wall),
        ];
        for (chart, point) in cases {
            assert_abs_diff_eq!(chart.lift(chart.flatten(point)), point, epsilon = 1e-12);
            let behind = chart.seen_from_behind().unwrap();
            assert_abs_diff_eq!(behind.lift(behind.flatten(point)), point, epsilon = 1e-12);
            assert_relative_eq!(
                behind.flatten(point).x().value,
                -chart.flatten(point).x().value
            );
        }
    }

    #[test]
    fn circle_around_a_cylinder_is_divided_where_the_map_is_cut_open() {
        let (chart, _) = curved_faces(&rod())[0];
        let Chart::Cylinder { toward, .. } = chart else {
            panic!("not a cylinder");
        };
        let start = Point::<3>::origin() + toward * 1.m();
        let span = Span {
            start,
            end: start.rotated_around(Axis::<3>::z(), Angle::HALF_TURN * 1.5),
            curve: Curve::Circle {
                center: Point::<3>::origin(),
                normal: dir!(0, 0, 1),
            },
        };
        let pieces = chart.segments_of(span);
        assert_eq!(pieces.len(), 2);
        assert_abs_diff_eq!(pieces[0].start(), point!(0, 0), epsilon = 1e-12);
        assert_abs_diff_eq!(pieces[0].end(), point!(PI.m(), 0.m()), epsilon = 1e-12);
        assert_abs_diff_eq!(pieces[1].start(), point!(-PI.m(), 0.m()), epsilon = 1e-12);
        assert_abs_diff_eq!(
            pieces[1].end(),
            point!((-PI / 2.).m(), 0.m()),
            epsilon = 1e-12
        );
        // the ends of the map are connected from where a piece leaves to where one enters
        assert_eq!(chart.closing(&pieces), vec![]);
        let back = Segment::Line {
            start: point!(PI.m(), 2.m()),
            end: point!(0.m(), 2.m()),
        };
        assert_eq!(
            chart.closing(&[pieces[0], back]),
            vec![Segment::Line {
                start: pieces[0].end(),
                end: back.start()
            }]
        );
    }

    #[test]
    fn circles_on_a_sphere_stay_circles() {
        let dome = dome(1.);
        let (chart, _) = dome.face_region(&dome.faces()[0]).unwrap();
        let circle = |center: Point<3>, normal: Dir<3>, radius: f64| Trace::Circle {
            center,
            normal,
            radius: radius.m(),
        };
        // a circle of latitude is centered on the map
        let latitude = chart.track_of(circle(point!(0.m(), 0.m(), 0.6.m()), dir!(0, 0, 1), 0.8));
        let Some(Track::Circle {
            center,
            radius,
            counter_clockwise: true,
        }) = latitude
        else {
            panic!("not a counter-clockwise circle");
        };
        assert_abs_diff_eq!(center, point!(0, 0), epsilon = 1e-12);
        assert_relative_eq!(radius.value, 1., max_relative = 1e-12);
        // a circle through the point the map is projected from is a line
        let meridian = chart.track_of(circle(point!(0, 0, 0), dir!(0, 1, 0), 1.));
        assert!(matches!(meridian, Some(Track::Line { .. })));
        // pieces of it end where the map ends
        let span = Span {
            start: point!(1.m(), 0.m(), 0.m()),
            end: point!(-1.m(), 0.m(), 0.m()),
            curve: Curve::Circle {
                center: point!(0, 0, 0),
                normal: dir!(0, 1, 0),
            },
        };
        let pieces = chart.segments_of(span);
        assert_eq!(pieces.len(), 2);
        for piece in pieces {
            assert_relative_eq!(piece.length().value, 2., max_relative = 1e-12);
            assert!(matches!(piece, Segment::Line { .. }));
        }
    }

    #[test]
    fn pieces_keep_their_place_when_flattened_and_lifted() {
        let dome = dome(1.);
        let (chart, _) = dome.face_region(&dome.faces()[0]).unwrap();
        let span = Span {
            start: point!(0.8.m(), 0.m(), 0.6.m()),
            end: point!(0.m(), 0.8.m(), 0.6.m()),
            curve: Curve::Circle {
                center: point!(0.m(), 0.m(), 0.6.m()),
                normal: dir!(0, 0, 1),
            },
        };
        let [segment] = chart.segments_of(span)[..] else {
            panic!("more than one piece");
        };
        let lifted = chart.span_of(segment).unwrap();
        assert_abs_diff_eq!(lifted.start, span.start, epsilon = 1e-12);
        assert_abs_diff_eq!(lifted.end, span.end, epsilon = 1e-12);
        assert_abs_diff_eq!(lifted.point_at(0.5), span.point_at(0.5), epsilon = 1e-12);
    }

    #[test]
    fn faces_that_end_in_an_ellipse() {
        let rod = slanted_rod(1., 1., 3.);
        let areas: Vec<f64> = rod
            .faces()
            .iter()
            .map(|face| {
                rod.face_region(face)
                    .unwrap()
                    .1
                    .area()
                    .get::<square_meter>()
            })
            .collect();
        let expected = [PI, PI * 2f64.sqrt(), 2. * PI, 2. * PI];
        for (area, expected) in areas.iter().zip(expected) {
            assert_relative_eq!(*area, expected, max_relative = 1e-11);
        }
    }

    #[test]
    fn ellipses_keep_their_place_when_flattened_and_lifted() {
        let rod = slanted_rod(1., 1., 3.).rotated_around(
            Axis::<3>::new(point!(1.m(), 0.m(), 2.m()), dir!(1, 2, 3)),
            Angle::HALF_TURN / 3.,
        );
        for face in rod.faces() {
            let (chart, region) = rod.face_region(face).unwrap();
            let behind = chart.seen_from_behind().unwrap();
            for segment in region.segments() {
                let span = chart.span_of(*segment).unwrap();
                let on_segment = chart.lift(segment.point_at(0.3));
                assert_abs_diff_eq!(span.point_at(0.3), on_segment, epsilon = 1e-12);
                assert!(face.surface.contains(span.point_at(0.3)));

                let reversed = behind.span_of(segment.seen_from_behind()).unwrap();
                assert_abs_diff_eq!(reversed.point_at(0.7), on_segment, epsilon = 1e-12);

                let again = chart.segments_of(span);
                assert_eq!(again.len(), 1);
                assert_abs_diff_eq!(
                    again[0].point_at(0.3),
                    segment.point_at(0.3),
                    epsilon = 1e-12
                );
            }
        }
    }

    #[test]
    fn ellipse_around_a_cylinder_is_divided_where_the_map_is_cut_open() {
        let rod = slanted_rod(1., 1., 3.);
        let (chart, _) = rod.face_region(&rod.faces()[2]).unwrap();
        let Curve::Ellipse {
            center,
            major,
            minor,
        } = rod.edges()[4].curve
        else {
            panic!("not an ellipse");
        };
        let whole = Trace::Ellipse {
            center,
            major,
            minor,
            from: Angle::HALF_TURN / 4.,
            to: Angle::HALF_TURN * 2.25,
        };
        for trace in [whole, whole.reversed()] {
            let tracks = chart.tracks_of(trace).unwrap();
            assert_eq!(tracks.len(), 3);
            let mut turned = 0.;
            for track in tracks {
                let Track::Bent { bend, from, to } = track else {
                    panic!("not a curve");
                };
                assert!(from.abs() <= PI + 1e-12 && to.abs() <= PI + 1e-12);
                let on_surface = chart.lift(bend.point_at((from + to) / 2.));
                let angle = angle_on_ellipse(center, major, minor, on_surface);
                let on_ellipse = point_on_ellipse(center, major, minor, angle);
                assert_abs_diff_eq!(on_surface, on_ellipse, epsilon = 1e-12);
                turned += to - from;
            }
            // the wall is seen from outside, where the ellipse of the rod runs to the left
            let expected = if trace == whole { 2. * PI } else { -2. * PI };
            assert_relative_eq!(turned, expected, max_relative = 1e-12);
        }
    }
}
