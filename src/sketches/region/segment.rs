use core::f64::consts::{PI, TAU};

use crate::Edge;

use super::Vec2;

/// The distance in meters below which two points are considered to be the same.
pub(crate) const EPSILON: f64 = 1e-9;

/// A directed piece of the boundary of a `Region`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Segment {
    /// A straight line between two points.
    Line { start: Vec2, end: Vec2 },
    /// A section of a circle that spans less than a full turn.
    Arc {
        start: Vec2,
        end: Vec2,
        center: Vec2,
        counter_clockwise: bool,
    },
}
impl Segment {
    /// Convert an `Edge` into segments, where edges without length result in no segment and
    /// full circles result in two.
    pub(crate) fn from_edge(edge: &Edge) -> Vec<Self> {
        match edge {
            Edge::Line(start, end) => {
                let (start, end) = (Vec2::from(*start), Vec2::from(*end));
                if start.distance(end) < EPSILON {
                    vec![]
                } else {
                    vec![Self::Line { start, end }]
                }
            }
            Edge::Arc(start, mid, end) => {
                Self::arc_through(Vec2::from(*start), Vec2::from(*mid), Vec2::from(*end))
            }
        }
    }

    fn arc_through(start: Vec2, mid: Vec2, end: Vec2) -> Vec<Self> {
        if start.distance(end) < EPSILON {
            if start.distance(mid) < EPSILON {
                return vec![];
            }
            let center = (start + mid) * 0.5;
            return vec![
                Self::Arc {
                    start,
                    end: mid,
                    center,
                    counter_clockwise: true,
                },
                Self::Arc {
                    start: mid,
                    end: start,
                    center,
                    counter_clockwise: true,
                },
            ];
        }

        let to_mid = mid - start;
        let to_end = end - start;
        let cross = to_mid.cross(to_end);
        if cross.abs() < 1e-12 * to_mid.norm() * to_end.norm() {
            return vec![Self::Line { start, end }];
        }
        let center = start
            + Vec2::new(
                to_end.y * to_mid.dot(to_mid) - to_mid.y * to_end.dot(to_end),
                to_mid.x * to_end.dot(to_end) - to_end.x * to_mid.dot(to_mid),
            ) * (0.5 / cross);
        vec![Self::Arc {
            start,
            end,
            center,
            counter_clockwise: cross > 0.,
        }]
    }

    pub(crate) fn to_edge(self) -> Edge {
        match &self {
            Self::Line { start, end } => Edge::Line((*start).into(), (*end).into()),
            Self::Arc { start, end, .. } => {
                Edge::Arc((*start).into(), self.midpoint().into(), (*end).into())
            }
        }
    }

    pub(crate) fn start(&self) -> Vec2 {
        match self {
            Self::Line { start, .. } | Self::Arc { start, .. } => *start,
        }
    }

    pub(crate) fn end(&self) -> Vec2 {
        match self {
            Self::Line { end, .. } | Self::Arc { end, .. } => *end,
        }
    }

    pub(crate) fn with_start(mut self, new_start: Vec2) -> Self {
        match &mut self {
            Self::Line { start, .. } | Self::Arc { start, .. } => *start = new_start,
        }
        self
    }

    pub(crate) fn with_end(mut self, new_end: Vec2) -> Self {
        match &mut self {
            Self::Line { end, .. } | Self::Arc { end, .. } => *end = new_end,
        }
        self
    }

    /// Return this segment traversed in the opposite direction.
    pub(crate) fn reversed(&self) -> Self {
        match *self {
            Self::Line { start, end } => Self::Line {
                start: end,
                end: start,
            },
            Self::Arc {
                start,
                end,
                center,
                counter_clockwise,
            } => Self::Arc {
                start: end,
                end: start,
                center,
                counter_clockwise: !counter_clockwise,
            },
        }
    }

    /// Return the angle an arc spans in radians, which is positive for counter-clockwise arcs.
    ///
    /// Lines span no angle.
    pub(crate) fn sweep(&self) -> f64 {
        match *self {
            Self::Line { .. } => 0.,
            Self::Arc {
                start,
                end,
                center,
                counter_clockwise,
            } => {
                let mut sweep = (end - center).angle() - (start - center).angle();
                if counter_clockwise {
                    while sweep <= 0. {
                        sweep += TAU;
                    }
                } else {
                    while sweep >= 0. {
                        sweep -= TAU;
                    }
                }
                sweep
            }
        }
    }

    pub(crate) fn length(&self) -> f64 {
        match *self {
            Self::Line { start, end } => start.distance(end),
            Self::Arc { start, center, .. } => start.distance(center) * self.sweep().abs(),
        }
    }

    /// Return the point at a relative position along the segment, where 0 is the start and 1
    /// the end.
    pub(crate) fn point_at(&self, t: f64) -> Vec2 {
        match *self {
            Self::Line { start, end } => start + (end - start) * t,
            Self::Arc { start, center, .. } => center + (start - center).rotated(self.sweep() * t),
        }
    }

    pub(crate) fn midpoint(&self) -> Vec2 {
        self.point_at(0.5)
    }

    /// Return the unit vector pointing in the direction of travel at a relative position.
    pub(crate) fn tangent_at(&self, t: f64) -> Vec2 {
        match *self {
            Self::Line { start, end } => (end - start) * (1. / start.distance(end)),
            Self::Arc {
                center,
                counter_clockwise,
                ..
            } => {
                let radial = self.point_at(t) - center;
                let radial = radial * (1. / radial.norm());
                if counter_clockwise {
                    radial.perpendicular()
                } else {
                    -radial.perpendicular()
                }
            }
        }
    }

    /// Return the relative position of a point along the segment or `None` if the point does not
    /// lie on it.
    pub(crate) fn parameter_of(&self, point: Vec2) -> Option<f64> {
        match *self {
            Self::Line { start, end } => {
                let direction = end - start;
                let length = direction.norm();
                let offset = direction.cross(point - start).abs() / length;
                let t = direction.dot(point - start) / (length * length);
                let tolerance = EPSILON / length;
                if offset <= EPSILON && t >= -tolerance && t <= 1. + tolerance {
                    Some(t.clamp(0., 1.))
                } else {
                    None
                }
            }
            Self::Arc {
                start,
                center,
                counter_clockwise,
                ..
            } => {
                let radius = start.distance(center);
                if (point.distance(center) - radius).abs() > EPSILON {
                    return None;
                }
                let mut angle = (point - center).angle() - (start - center).angle();
                if !counter_clockwise {
                    angle = -angle;
                }
                let angle = angle.rem_euclid(TAU);
                let sweep = self.sweep().abs();
                let tolerance = EPSILON / radius;
                if angle <= sweep + tolerance {
                    Some((angle / sweep).clamp(0., 1.))
                } else if angle >= TAU - tolerance {
                    Some(0.)
                } else {
                    None
                }
            }
        }
    }

    pub(crate) fn contains(&self, point: Vec2) -> bool {
        self.parameter_of(point).is_some()
    }

    /// Return the pieces this segment is divided into by the given points.
    ///
    /// Points that do not lie on the segment or coincide with its ends are ignored.
    pub(crate) fn split_at(&self, points: &[Vec2]) -> Vec<Self> {
        let length = self.length();
        let mut cuts: Vec<(f64, Vec2)> = points
            .iter()
            .filter_map(|point| self.parameter_of(*point).map(|t| (t, *point)))
            .collect();
        cuts.sort_by(|a, b| a.0.total_cmp(&b.0));

        let mut pieces = vec![];
        let mut piece_start = (0., self.start());
        for (t, point) in cuts {
            let too_close_to_previous = (t - piece_start.0) * length < EPSILON;
            let too_close_to_end = (1. - t) * length < EPSILON;
            if too_close_to_previous || too_close_to_end {
                continue;
            }
            pieces.push(self.with_start(piece_start.1).with_end(point));
            piece_start = (t, point);
        }
        pieces.push(self.with_start(piece_start.1));
        pieces
    }

    /// Return the points where the infinite line or full circle of this segment crosses or
    /// touches the one of another segment.
    ///
    /// The points do not necessarily lie on the segments themselves. Overlapping lines and
    /// circles result in no points.
    pub(crate) fn intersection_candidates(&self, other: &Self) -> Vec<Vec2> {
        match (*self, *other) {
            (Self::Line { start, end }, Self::Line { start: s, end: e }) => {
                line_line(start, end - start, s, e - s)
            }
            (
                Self::Line { start, end },
                Self::Arc {
                    start: s, center, ..
                },
            )
            | (
                Self::Arc {
                    start: s, center, ..
                },
                Self::Line { start, end },
            ) => line_circle(start, end - start, center, s.distance(center)),
            (
                Self::Arc { start, center, .. },
                Self::Arc {
                    start: s,
                    center: c,
                    ..
                },
            ) => circle_circle(center, start.distance(center), c, s.distance(c)),
        }
    }

    /// Return the contribution of this segment to the area and the first moments of area of the
    /// closed loop it belongs to.
    ///
    /// Summed over a counter-clockwise loop, the first value is the enclosed area and the second
    /// is the area multiplied with its centroid.
    pub(crate) fn area_and_moment(&self) -> (f64, Vec2) {
        let (start, end) = (self.start(), self.end());
        let chord_cross = start.cross(end);
        let chord_area = chord_cross / 2.;
        let chord_moment = (start + end) * (chord_cross / 6.);
        match *self {
            Self::Line { .. } => (chord_area, chord_moment),
            Self::Arc {
                center,
                counter_clockwise,
                ..
            } => {
                // the area between the chord and the arc
                let radius = start.distance(center);
                let sweep = self.sweep().abs();
                let cap_area = radius * radius / 2. * (sweep - sweep.sin());
                if cap_area < f64::MIN_POSITIVE {
                    return (chord_area, chord_moment);
                }
                let centroid_distance =
                    4. * radius * (sweep / 2.).sin().powi(3) / (3. * (sweep - sweep.sin()));
                let to_arc_middle = (self.midpoint() - center) * (1. / radius);
                let cap_centroid = center + to_arc_middle * centroid_distance;
                let sign = if counter_clockwise { 1. } else { -1. };
                (
                    chord_area + sign * cap_area,
                    chord_moment + cap_centroid * (sign * cap_area),
                )
            }
        }
    }

    /// Return the signed angle in radians by which this segment winds around a point that does
    /// not lie on it.
    pub(crate) fn winding_angle(&self, point: Vec2) -> f64 {
        let to_start = self.start() - point;
        let to_end = self.end() - point;
        let chord_angle = to_start.cross(to_end).atan2(to_start.dot(to_end));
        match *self {
            Self::Line { .. } => chord_angle,
            Self::Arc {
                start,
                end,
                center,
                counter_clockwise,
            } => {
                let full_turn = if counter_clockwise { TAU } else { -TAU };
                let is_on_chord = to_start.cross(to_end).abs()
                    < 1e-14 * to_start.norm() * to_end.norm()
                    && to_start.dot(to_end) < 0.;
                if is_on_chord {
                    // the sign of the chord angle is arbitrary here
                    return full_turn / 2.;
                }

                let inside_circle = point.distance(center) < start.distance(center);
                let side_of_chord = (end - start).cross(point - start);
                let between_chord_and_arc = if counter_clockwise {
                    side_of_chord < 0.
                } else {
                    side_of_chord > 0.
                };
                if inside_circle && between_chord_and_arc {
                    chord_angle + full_turn
                } else {
                    chord_angle
                }
            }
        }
    }

    pub(crate) fn translated(&self, vector: Vec2) -> Self {
        self.mapped(|point| point + vector)
    }

    /// Return this segment rotated counter-clockwise around a point by an angle in radians.
    pub(crate) fn rotated(&self, around: Vec2, angle: f64) -> Self {
        self.mapped(|point| around + (point - around).rotated(angle))
    }

    /// Return this segment scaled by a factor relative to a fixed point.
    pub(crate) fn scaled(&self, fixed_point: Vec2, factor: f64) -> Self {
        self.mapped(|point| fixed_point + (point - fixed_point) * factor)
    }

    /// Apply a transformation that preserves angles and orientation to all points.
    fn mapped(&self, map: impl Fn(Vec2) -> Vec2) -> Self {
        match *self {
            Self::Line { start, end } => Self::Line {
                start: map(start),
                end: map(end),
            },
            Self::Arc {
                start,
                end,
                center,
                counter_clockwise,
            } => Self::Arc {
                start: map(start),
                end: map(end),
                center: map(center),
                counter_clockwise,
            },
        }
    }

    /// Return the segment that results from appending another one, if both lie on the same line
    /// or circle and continue in the same direction.
    pub(crate) fn merged_with(&self, next: &Self) -> Option<Self> {
        match (*self, *next) {
            (Self::Line { start, end }, Self::Line { start: s, end: e }) => {
                let direction = end - start;
                let next_direction = e - s;
                let is_collinear = direction.cross(next_direction).abs()
                    < 1e-12 * direction.norm() * next_direction.norm();
                if is_collinear && direction.dot(next_direction) > 0. {
                    Some(Self::Line { start, end: e })
                } else {
                    None
                }
            }
            (
                Self::Arc {
                    start,
                    center,
                    counter_clockwise,
                    ..
                },
                Self::Arc {
                    start: s,
                    end: e,
                    center: c,
                    counter_clockwise: ccw,
                },
            ) => {
                let same_circle = center.distance(c) < EPSILON
                    && (start.distance(center) - s.distance(c)).abs() < EPSILON;
                let total_sweep = self.sweep().abs() + next.sweep().abs();
                if same_circle && counter_clockwise == ccw && total_sweep < TAU - PI / 180. {
                    Some(Self::Arc {
                        start,
                        end: e,
                        center,
                        counter_clockwise,
                    })
                } else {
                    None
                }
            }
            _ => None,
        }
    }
}

fn line_line(point1: Vec2, direction1: Vec2, point2: Vec2, direction2: Vec2) -> Vec<Vec2> {
    let denominator = direction1.cross(direction2);
    if denominator.abs() < 1e-12 * direction1.norm() * direction2.norm() {
        return vec![];
    }
    let t = (point2 - point1).cross(direction2) / denominator;
    vec![point1 + direction1 * t]
}

fn line_circle(point: Vec2, direction: Vec2, center: Vec2, radius: f64) -> Vec<Vec2> {
    let direction = direction * (1. / direction.norm());
    let foot = point + direction * direction.dot(center - point);
    let distance = foot.distance(center);
    if distance > radius + EPSILON {
        vec![]
    } else if distance > radius - EPSILON {
        vec![foot]
    } else {
        let half_chord = (radius * radius - distance * distance).sqrt();
        vec![
            foot + direction * half_chord,
            foot + direction * -half_chord,
        ]
    }
}

fn circle_circle(center1: Vec2, radius1: f64, center2: Vec2, radius2: f64) -> Vec<Vec2> {
    let distance = center1.distance(center2);
    if distance < EPSILON
        || distance > radius1 + radius2 + EPSILON
        || distance < (radius1 - radius2).abs() - EPSILON
    {
        return vec![];
    }
    let direction = (center2 - center1) * (1. / distance);
    let along = (distance * distance + radius1 * radius1 - radius2 * radius2) / (2. * distance);
    let foot = center1 + direction * along;
    let touches = (distance - (radius1 + radius2)).abs() <= EPSILON
        || (distance - (radius1 - radius2).abs()).abs() <= EPSILON;
    let half_chord_squared = radius1 * radius1 - along * along;
    if touches || half_chord_squared <= 0. {
        vec![foot]
    } else {
        let offset = direction.perpendicular() * half_chord_squared.sqrt();
        vec![foot + offset, foot + -offset]
    }
}
