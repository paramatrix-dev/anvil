use core::f64::consts::TAU;

use uom::si::{angle::radian, area::square_meter, f64::Area, length::meter};

use crate::{
    Angle, Dir, Edge, IntoAngle, Length, Point,
    core::tolerance::{COINCIDENCE, NEGLIGIBLE_AREA},
};

use super::bent::{quadrature, roots, velocity, winding};

/// A curve that is neither a line nor a circle, which segments can follow.
///
/// Positions along the curve are numbers that change smoothly with the point they stand for, at
/// a rate that is comparable to the angle by which the curve turns.
pub(crate) trait Bend: Copy + core::fmt::Debug + PartialEq {
    /// Return the point at a position along the curve.
    fn point_at(&self, position: f64) -> Point<2>;

    /// Return the position of a point on the curve or `None` if the curve does not pass through
    /// the point.
    ///
    /// If the curve passes through the point more than once, the position that is closest to
    /// another position is returned.
    fn position_of(&self, point: Point<2>, near: f64) -> Option<f64>;

    /// Return a length that is zero for points on the curve, has different signs on its two
    /// sides and is close to the distance of the point for points next to the curve.
    fn distance_to(&self, point: Point<2>) -> Length;

    /// Return the curve as it appears from the other side of its plane, in coordinates whose
    /// x-axis points the other way. Positions along the curve stay the same.
    fn seen_from_behind(&self) -> Self;
}

/// The curves next to lines and circles that the boundary of a `Sketch` can follow: none.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Straight {}
impl Bend for Straight {
    fn point_at(&self, _: f64) -> Point<2> {
        match *self {}
    }

    fn position_of(&self, _: Point<2>, _: f64) -> Option<f64> {
        match *self {}
    }

    fn distance_to(&self, _: Point<2>) -> Length {
        match *self {}
    }

    fn seen_from_behind(&self) -> Self {
        match *self {}
    }
}

/// A rectangle along the coordinate axes.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Frame {
    low: Point<2>,
    high: Point<2>,
}
impl Frame {
    /// Return true if there is a gap between this rectangle and another.
    pub(crate) fn is_apart_from(&self, other: &Self) -> bool {
        let is_beyond = |low: Point<2>, high: Point<2>| {
            low.x() - high.x() > COINCIDENCE || low.y() - high.y() > COINCIDENCE
        };
        is_beyond(self.low, other.high) || is_beyond(other.low, self.high)
    }
}

/// A directed piece of the boundary of a `Region`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Segment<B: Bend = Straight> {
    /// A straight line between two points.
    Line { start: Point<2>, end: Point<2> },
    /// A section of a circle that spans less than a full turn.
    Arc {
        start: Point<2>,
        end: Point<2>,
        center: Point<2>,
        counter_clockwise: bool,
    },
    /// A section of another kind of curve between two positions along it.
    Bent {
        start: Point<2>,
        end: Point<2>,
        bend: B,
        from: f64,
        to: f64,
    },
}
impl Segment {
    pub(crate) fn to_edge(self) -> Edge {
        match self {
            Self::Line { start, end } => Edge::Line(start, end),
            Self::Arc { start, end, .. } => Edge::Arc(start, self.midpoint(), end),
            Self::Bent { bend, .. } => match bend {},
        }
    }

    pub(crate) fn translated(&self, displacement: Point<2>) -> Self {
        self.mapped(|point| point + displacement)
    }

    /// Return this segment rotated counter-clockwise around a point.
    pub(crate) fn rotated(&self, around: Point<2>, angle: Angle) -> Self {
        self.mapped(|point| around + (point - around).rotated(angle))
    }

    /// Return this segment scaled by a factor relative to a fixed point.
    pub(crate) fn scaled(&self, fixed_point: Point<2>, factor: f64) -> Self {
        self.mapped(|point| fixed_point + (point - fixed_point) * factor)
    }

    /// Apply a transformation that preserves angles and orientation to all points.
    fn mapped(&self, map: impl Fn(Point<2>) -> Point<2>) -> Self {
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
            Self::Bent { bend, .. } => match bend {},
        }
    }
}

impl<B: Bend> Segment<B> {
    /// Convert an `Edge` into segments, where edges without length result in no segment and
    /// full circles result in two.
    pub(crate) fn from_edge(edge: &Edge) -> Vec<Self> {
        match *edge {
            Edge::Line(start, end) => {
                if start.is_close_to(end) {
                    vec![]
                } else {
                    vec![Self::Line { start, end }]
                }
            }
            Edge::Arc(start, mid, end) => Self::arc_through(start, mid, end),
        }
    }

    fn arc_through(start: Point<2>, mid: Point<2>, end: Point<2>) -> Vec<Self> {
        if start.is_close_to(end) {
            if start.is_close_to(mid) {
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
        if to_mid.is_parallel_to(to_end) {
            return vec![Self::Line { start, end }];
        }
        let cross = to_mid.cross(to_end);
        let center = start
            + Point::<2>::new([
                (to_end.y() * to_mid.dot(to_mid) - to_mid.y() * to_end.dot(to_end)) / (2. * cross),
                (to_mid.x() * to_end.dot(to_end) - to_end.x() * to_mid.dot(to_mid)) / (2. * cross),
            ]);
        vec![Self::Arc {
            start,
            end,
            center,
            counter_clockwise: cross.is_sign_positive(),
        }]
    }

    pub(crate) fn start(&self) -> Point<2> {
        match self {
            Self::Line { start, .. } | Self::Arc { start, .. } | Self::Bent { start, .. } => *start,
        }
    }

    pub(crate) fn end(&self) -> Point<2> {
        match self {
            Self::Line { end, .. } | Self::Arc { end, .. } | Self::Bent { end, .. } => *end,
        }
    }

    pub(crate) fn with_start(mut self, new_start: Point<2>) -> Self {
        match &mut self {
            Self::Line { start, .. } | Self::Arc { start, .. } => *start = new_start,
            Self::Bent {
                start,
                bend,
                from,
                to,
                ..
            } => {
                // of all positions of the point, the one within the segment
                let middle = (*from + *to) / 2.;
                *start = new_start;
                *from = bend.position_of(new_start, middle).unwrap_or(*from);
            }
        }
        self
    }

    pub(crate) fn with_end(mut self, new_end: Point<2>) -> Self {
        match &mut self {
            Self::Line { end, .. } | Self::Arc { end, .. } => *end = new_end,
            Self::Bent {
                end,
                bend,
                from,
                to,
                ..
            } => {
                let middle = (*from + *to) / 2.;
                *end = new_end;
                *to = bend.position_of(new_end, middle).unwrap_or(*to);
            }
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
            Self::Bent {
                start,
                end,
                bend,
                from,
                to,
            } => Self::Bent {
                start: end,
                end: start,
                bend,
                from: to,
                to: from,
            },
        }
    }

    /// Return the angle an arc spans, which is positive for counter-clockwise arcs.
    ///
    /// Lines span no angle and other curves are treated like them.
    pub(crate) fn sweep(&self) -> Angle {
        match *self {
            Self::Line { .. } | Self::Bent { .. } => 0.rad(),
            Self::Arc {
                start,
                end,
                center,
                counter_clockwise,
            } => {
                let mut sweep = (end - center).angle() - (start - center).angle();
                if counter_clockwise {
                    while sweep <= 0.rad() {
                        sweep += Angle::FULL_TURN;
                    }
                } else {
                    while sweep >= 0.rad() {
                        sweep -= Angle::FULL_TURN;
                    }
                }
                sweep
            }
        }
    }

    /// Return a rectangle that contains this segment.
    pub(crate) fn frame(&self) -> Frame {
        let (points, margin) = match *self {
            Self::Line { start, end } => (vec![start, end], Length::new::<meter>(0.)),
            Self::Arc { start, center, .. } => (vec![center], start.distance_to(center)),
            Self::Bent { .. } => {
                let points: Vec<Point<2>> = (0..=8)
                    .map(|step| self.point_at(step as f64 / 8.))
                    .collect();
                // between two points, the curve stays closer to them than they are apart
                let margin = points
                    .windows(2)
                    .map(|pair| pair[0].distance_to(pair[1]))
                    .fold(Length::new::<meter>(0.), Length::max);
                (points, margin)
            }
        };
        let pick = |choose: fn(Length, Length) -> Length, margin: Length| {
            let chosen = points.iter().fold(points[0], |chosen, point| {
                Point::<2>::new([choose(chosen.x(), point.x()), choose(chosen.y(), point.y())])
            });
            chosen + Point::<2>::new([margin, margin])
        };
        Frame {
            low: pick(Length::min, -margin),
            high: pick(Length::max, margin),
        }
    }

    pub(crate) fn length(&self) -> Length {
        match *self {
            Self::Line { start, end } => start.distance_to(end),
            Self::Arc { start, center, .. } => {
                start.distance_to(center) * self.sweep().abs().get::<radian>()
            }
            // the sum of many short lines along the curve is close enough for all uses
            Self::Bent { .. } => (0..32)
                .map(|step| {
                    let (start, end) = (step as f64 / 32., (step + 1) as f64 / 32.);
                    self.point_at(start).distance_to(self.point_at(end))
                })
                .fold(Length::new::<meter>(0.), |sum, length| sum + length),
        }
    }

    /// Return the point at a relative position along the segment, where 0 is the start and 1
    /// the end.
    pub(crate) fn point_at(&self, t: f64) -> Point<2> {
        match *self {
            Self::Line { start, end } => start + (end - start) * t,
            Self::Arc { start, center, .. } => center + (start - center).rotated(self.sweep() * t),
            Self::Bent {
                start,
                end,
                bend,
                from,
                to,
            } => {
                if t <= 0. {
                    start
                } else if t >= 1. {
                    end
                } else {
                    bend.point_at(from + (to - from) * t)
                }
            }
        }
    }

    pub(crate) fn midpoint(&self) -> Point<2> {
        self.point_at(0.5)
    }

    /// Return the direction of travel at a relative position or `None` if the segment is too
    /// short to have one.
    pub(crate) fn tangent_at(&self, t: f64) -> Option<Dir<2>> {
        match *self {
            Self::Line { start, end } => end.direction_from(start).ok(),
            Self::Arc {
                center,
                counter_clockwise,
                ..
            } => {
                let radial = self.point_at(t).direction_from(center).ok()?;
                if counter_clockwise {
                    Some(radial.perpendicular())
                } else {
                    Some(radial.perpendicular().perpendicular().perpendicular())
                }
            }
            Self::Bent { bend, from, to, .. } => {
                // the direction between points shortly before and after, which are all taken
                // from the segment itself at its ends
                const STEP: f64 = 1e-3;
                let position = |steps: f64| bend.point_at(from + (to - from) * (t + steps * STEP));
                let travel = if t < STEP {
                    position(1.) * 4. - position(0.) * 3. - position(2.)
                } else if t > 1. - STEP {
                    position(0.) * 3. - position(-1.) * 4. + position(-2.)
                } else {
                    position(1.) - position(-1.)
                };
                Dir::<2>::try_from([travel.x().value, travel.y().value]).ok()
            }
        }
    }

    /// Return the relative position of a point along the segment or `None` if the point does not
    /// lie on it.
    pub(crate) fn parameter_of(&self, point: Point<2>) -> Option<f64> {
        match *self {
            Self::Line { start, end } => {
                let direction = end - start;
                let length = direction.norm();
                let offset = (direction.cross(point - start) / length).abs();
                let t: f64 = (direction.dot(point - start) / (length * length)).into();
                let tolerance: f64 = (COINCIDENCE / length).into();
                if offset <= COINCIDENCE && t >= -tolerance && t <= 1. + tolerance {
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
                let radius = start.distance_to(center);
                if (point.distance_to(center) - radius).abs() > COINCIDENCE {
                    return None;
                }
                let mut angle = (point - center).angle() - (start - center).angle();
                if !counter_clockwise {
                    angle = -angle;
                }
                let angle = angle.get::<radian>().rem_euclid(TAU);
                let sweep = self.sweep().abs().get::<radian>();
                let tolerance: f64 = (COINCIDENCE / radius).into();
                if angle <= sweep + tolerance {
                    Some((angle / sweep).clamp(0., 1.))
                } else if angle >= TAU - tolerance {
                    Some(0.)
                } else {
                    None
                }
            }
            Self::Bent {
                start,
                end,
                bend,
                from,
                to,
            } => {
                if point.distance_to(start) <= COINCIDENCE {
                    return Some(0.);
                }
                if point.distance_to(end) <= COINCIDENCE {
                    return Some(1.);
                }
                let position = bend.position_of(point, (from + to) / 2.)?;
                let t = (position - from) / (to - from);
                (t > 0. && t < 1.).then_some(t)
            }
        }
    }

    pub(crate) fn contains(&self, point: Point<2>) -> bool {
        self.parameter_of(point).is_some()
    }

    /// Return the pieces this segment is divided into by the given points.
    ///
    /// Points that do not lie on the segment or coincide with its ends are ignored.
    pub(crate) fn split_at(&self, points: &[Point<2>]) -> Vec<Self> {
        let length = self.length();
        let mut cuts: Vec<(f64, Point<2>)> = points
            .iter()
            .filter_map(|point| self.parameter_of(*point).map(|t| (t, *point)))
            .collect();
        cuts.sort_by(|a, b| a.0.total_cmp(&b.0));

        let mut pieces = vec![];
        let mut piece_start = (0., self.start());
        for (t, point) in cuts {
            let too_close_to_previous = length * (t - piece_start.0) < COINCIDENCE;
            let too_close_to_end = length * (1. - t) < COINCIDENCE;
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
    pub(crate) fn intersection_candidates(&self, other: &Self) -> Vec<Point<2>> {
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
            ) => line_circle(start, end, center, s.distance_to(center)),
            (
                Self::Arc { start, center, .. },
                Self::Arc {
                    start: s,
                    center: c,
                    ..
                },
            ) => circle_circle(center, start.distance_to(center), c, s.distance_to(c)),
            (
                Self::Bent { bend, from, to, .. },
                Self::Bent {
                    bend: other_bend, ..
                },
            ) => {
                let distance = |position: f64| other_bend.distance_to(bend.point_at(position));
                let shares_curve = (0..=8)
                    .map(|step| distance(from + (to - from) * (step as f64 / 8.)))
                    .all(|distance| distance.abs() <= COINCIDENCE);
                if shares_curve {
                    return vec![];
                }
                roots(
                    |position| distance(position).value,
                    from,
                    to,
                    COINCIDENCE.value,
                )
                .into_iter()
                .map(|position| bend.point_at(position))
                .collect()
            }
            (Self::Bent { bend, from, to, .. }, straight)
            | (straight, Self::Bent { bend, from, to, .. }) => {
                let distance = |position: f64| {
                    let point = bend.point_at(position);
                    match straight {
                        Self::Arc { start, center, .. } => {
                            point.distance_to(center) - start.distance_to(center)
                        }
                        _ => {
                            let along = straight.end() - straight.start();
                            along.cross(point - straight.start()) / along.norm()
                        }
                    }
                };
                roots(
                    |position| distance(position).value,
                    from,
                    to,
                    COINCIDENCE.value,
                )
                .into_iter()
                .map(|position| bend.point_at(position))
                .collect()
            }
        }
    }

    /// Return the signed areas this segment contributes to the closed loop it belongs to, each
    /// with its center of mass.
    ///
    /// Summed over a counter-clockwise loop, the areas result in the enclosed area.
    pub(crate) fn area_contributions(&self) -> Vec<(Area, Point<2>)> {
        if let Self::Bent { bend, from, to, .. } = *self {
            // thin triangles between the origin and short pieces of the curve
            return quadrature(from, to)
                .map(|(position, weight)| {
                    let point = bend.point_at(position);
                    let travel = velocity(|position| bend.point_at(position), position) * weight;
                    (point.cross(travel) / 2., point * (2. / 3.))
                })
                .collect();
        }
        let (start, end) = (self.start(), self.end());
        // the triangle between the origin and the ends of the segment
        let mut contributions = vec![(start.cross(end) / 2., (start + end) / 3.)];

        if let Self::Arc {
            center,
            counter_clockwise,
            ..
        } = *self
        {
            // the area between the chord and the arc
            let radius = start.distance_to(center);
            let sweep = self.sweep().abs().get::<radian>();
            let shape_factor = sweep - sweep.sin();
            let cap_area = radius * radius / 2. * shape_factor;
            let to_arc_middle = self.midpoint().direction_from(center);
            if let (true, Ok(to_arc_middle)) = (cap_area.value > 0., to_arc_middle) {
                let centroid_distance =
                    radius * (4. * (sweep / 2.).sin().powi(3) / (3. * shape_factor));
                let sign = if counter_clockwise { 1. } else { -1. };
                contributions.push((cap_area * sign, center + to_arc_middle * centroid_distance));
            }
        }
        contributions
    }

    /// Return the signed angle by which this segment winds around a point that does not lie on
    /// it.
    pub(crate) fn winding_angle(&self, point: Point<2>) -> Angle {
        let to_start = self.start() - point;
        let to_end = self.end() - point;
        let chord_angle = to_start.cross(to_end).atan2(to_start.dot(to_end));
        match *self {
            Self::Line { .. } => chord_angle,
            Self::Bent { bend, from, to, .. } => Angle::new::<radian>(winding(
                &|position| bend.point_at(position),
                from,
                to,
                point,
            )),
            Self::Arc {
                start,
                end,
                center,
                counter_clockwise,
            } => {
                let full_turn = if counter_clockwise {
                    Angle::FULL_TURN
                } else {
                    -Angle::FULL_TURN
                };
                let no_area = Area::new::<square_meter>(0.);
                let is_on_chord = to_start.cross(to_end).abs() < NEGLIGIBLE_AREA
                    && to_start.dot(to_end) < no_area;
                if is_on_chord {
                    // the sign of the chord angle is arbitrary here
                    return full_turn / 2.;
                }

                let inside_circle = point.distance_to(center) < start.distance_to(center);
                let side_of_chord = (end - start).cross(point - start);
                let between_chord_and_arc = if counter_clockwise {
                    side_of_chord < no_area
                } else {
                    side_of_chord > no_area
                };
                if inside_circle && between_chord_and_arc {
                    chord_angle + full_turn
                } else {
                    chord_angle
                }
            }
        }
    }

    /// Return this segment mirrored at the y-axis and traversed in the opposite direction, so
    /// that whatever was on its left stays on its left.
    pub(crate) fn seen_from_behind(&self) -> Self {
        let swap = |point: Point<2>| Point::<2>::new([-point.x(), point.y()]);
        match *self {
            Self::Line { start, end } => Self::Line {
                start: swap(end),
                end: swap(start),
            },
            // mirroring and reversing both turn the arc around, which cancels out
            Self::Arc {
                start,
                end,
                center,
                counter_clockwise,
            } => Self::Arc {
                start: swap(end),
                end: swap(start),
                center: swap(center),
                counter_clockwise,
            },
            Self::Bent {
                start,
                end,
                bend,
                from,
                to,
            } => Self::Bent {
                start: swap(end),
                end: swap(start),
                bend: bend.seen_from_behind(),
                from: to,
                to: from,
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
                let same_direction = direction.is_parallel_to(next_direction)
                    && direction.dot(next_direction).is_sign_positive();
                same_direction.then_some(Self::Line { start, end: e })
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
                let same_circle = center.is_close_to(c)
                    && (start.distance_to(center) - s.distance_to(c)).abs() < COINCIDENCE;
                let total_sweep = self.sweep().abs() + next.sweep().abs();
                let stays_arc = total_sweep < Angle::FULL_TURN - 1.deg();
                (same_circle && counter_clockwise == ccw && stays_arc).then_some(Self::Arc {
                    start,
                    end: e,
                    center,
                    counter_clockwise,
                })
            }
            (
                Self::Bent {
                    start,
                    bend,
                    from,
                    to,
                    ..
                },
                Self::Bent {
                    end,
                    bend: next_bend,
                    from: next_from,
                    to: next_to,
                    ..
                },
            ) => {
                let continues = bend == next_bend
                    && (next_from - to).abs() <= (to - from).abs() * 1e-9
                    && (to - from) * (next_to - next_from) > 0.;
                continues.then_some(Self::Bent {
                    start,
                    end,
                    bend,
                    from,
                    to: next_to,
                })
            }
            _ => None,
        }
    }
}

fn line_line(
    point1: Point<2>,
    direction1: Point<2>,
    point2: Point<2>,
    direction2: Point<2>,
) -> Vec<Point<2>> {
    if direction1.is_parallel_to(direction2) {
        return vec![];
    }
    let t: f64 = ((point2 - point1).cross(direction2) / direction1.cross(direction2)).into();
    vec![point1 + direction1 * t]
}

fn line_circle(start: Point<2>, end: Point<2>, center: Point<2>, radius: Length) -> Vec<Point<2>> {
    let Ok(direction) = end.direction_from(start) else {
        return vec![];
    };
    let foot = start + direction * (center - start).along(direction);
    let distance = foot.distance_to(center);
    if distance > radius + COINCIDENCE {
        vec![]
    } else if distance > radius - COINCIDENCE {
        vec![foot]
    } else {
        let half_chord = (radius * radius - distance * distance).sqrt();
        vec![
            foot + direction * half_chord,
            foot + direction * -half_chord,
        ]
    }
}

fn circle_circle(
    center1: Point<2>,
    radius1: Length,
    center2: Point<2>,
    radius2: Length,
) -> Vec<Point<2>> {
    let distance = center1.distance_to(center2);
    let Ok(direction) = center2.direction_from(center1) else {
        return vec![];
    };
    if distance < COINCIDENCE
        || distance > radius1 + radius2 + COINCIDENCE
        || distance < (radius1 - radius2).abs() - COINCIDENCE
    {
        return vec![];
    }
    let along = (distance * distance + radius1 * radius1 - radius2 * radius2) / (2. * distance);
    let foot = center1 + direction * along;
    let touches = (distance - (radius1 + radius2)).abs() <= COINCIDENCE
        || (distance - (radius1 - radius2).abs()).abs() <= COINCIDENCE;
    let half_chord_squared = radius1 * radius1 - along * along;
    if touches || half_chord_squared.value <= 0. {
        vec![foot]
    } else {
        let offset = direction.perpendicular() * half_chord_squared.sqrt();
        vec![foot + offset, foot + offset * -1.]
    }
}
