use std::fmt::Write;

use uom::si::{length::millimeter, volume::cubic_meter};

use crate::{Axis, Dir, Length, Point, faces::Surface};

use super::{Curve, EdgeId, EdgeUse, Solid, Span, measure::perpendicular_directions};

/// The distance by which curves in a STEP file may deviate from the curves they stand for.
const ACCURACY: Length = Length {
    dimension: uom::lib::marker::PhantomData,
    units: uom::lib::marker::PhantomData,
    value: 1e-7,
};

impl Solid {
    /// Return the content of a STEP file in millimeters that describes this `Solid`.
    ///
    /// Faces are written as they are stored, so curved surfaces are divided into several faces.
    /// Curves in which cylinders pass through cylinders or spheres have no counterpart in the
    /// format and are written as splines that closely follow them.
    pub(crate) fn step(&self) -> String {
        let mut file = StepFile { entities: vec![] };
        let context = file.context();
        let origin = file.placement(
            Point::<3>::origin(),
            Dir::<3>::try_from([0., 0., 1.]).ok(),
            Dir::<3>::try_from([1., 0., 0.]).ok(),
        );

        let (bodies, voids): (Vec<Solid>, Vec<Solid>) = self
            .shells()
            .into_iter()
            .partition(|shell| shell.volume().get::<cubic_meter>() > 0.);
        // every void belongs to the smallest body around it
        let mut voids_of: Vec<Vec<&Solid>> = vec![vec![]; bodies.len()];
        for void in &voids {
            let owner = (0..bodies.len())
                .filter(|body| {
                    let inside = void
                        .vertices
                        .first()
                        .map(|point| bodies[*body].contains(*point));
                    matches!(inside, Some(Ok(true)))
                })
                .min_by(|a, b| {
                    bodies[*a]
                        .volume()
                        .value
                        .total_cmp(&bodies[*b].volume().value)
                })
                .unwrap_or(0);
            if let Some(voids) = voids_of.get_mut(owner) {
                voids.push(void);
            }
        }

        let mut items = vec![origin];
        for (body, voids) in bodies.iter().zip(&voids_of) {
            let outside = file.shell(body, false);
            items.push(if voids.is_empty() {
                file.add(format!("MANIFOLD_SOLID_BREP('',#{outside})"))
            } else {
                let inside: Vec<usize> = voids
                    .iter()
                    .map(|void| {
                        let shell = file.shell(void, true);
                        file.add(format!("ORIENTED_CLOSED_SHELL('',*,#{shell},.F.)"))
                    })
                    .collect();
                file.add(format!(
                    "BREP_WITH_VOIDS('',#{outside},({}))",
                    references(&inside)
                ))
            });
        }
        file.product(&items, context);
        file.content()
    }
}

/// The entities of a STEP file, which refer to each other by their position in the list.
struct StepFile {
    entities: Vec<String>,
}
impl StepFile {
    /// Add an entity and return the number other entities refer to it by.
    fn add(&mut self, entity: String) -> usize {
        self.entities.push(entity);
        self.entities.len()
    }

    fn content(&self) -> String {
        let mut content = String::from(
            "ISO-10303-21;\nHEADER;\nFILE_DESCRIPTION(('anvil model'),'2;1');\n\
             FILE_NAME('','',(''),(''),'anvil','anvil','');\n\
             FILE_SCHEMA(('AUTOMOTIVE_DESIGN { 1 0 10303 214 1 1 1 1 }'));\nENDSEC;\nDATA;\n",
        );
        for (index, entity) in self.entities.iter().enumerate() {
            // writing to a string can not fail
            let _ = writeln!(content, "#{} = {entity};", index + 1);
        }
        content.push_str("ENDSEC;\nEND-ISO-10303-21;\n");
        content
    }

    /// Add the units and the accuracy of the coordinates.
    fn context(&mut self) -> usize {
        let length = self.add("( LENGTH_UNIT() NAMED_UNIT(*) SI_UNIT(.MILLI.,.METRE.) )".into());
        let angle = self.add("( NAMED_UNIT(*) PLANE_ANGLE_UNIT() SI_UNIT($,.RADIAN.) )".into());
        let solid_angle =
            self.add("( NAMED_UNIT(*) SI_UNIT($,.STERADIAN.) SOLID_ANGLE_UNIT() )".into());
        let accuracy = self.add(format!(
            "UNCERTAINTY_MEASURE_WITH_UNIT(LENGTH_MEASURE({}),#{length},\
             'distance_accuracy_value','confusion accuracy')",
            real(ACCURACY.get::<millimeter>())
        ));
        self.add(format!(
            "( GEOMETRIC_REPRESENTATION_CONTEXT(3) \
             GLOBAL_UNCERTAINTY_ASSIGNED_CONTEXT((#{accuracy})) \
             GLOBAL_UNIT_ASSIGNED_CONTEXT((#{length},#{angle},#{solid_angle})) \
             REPRESENTATION_CONTEXT('Context #1','3D Context with UNIT and UNCERTAINTY') )"
        ))
    }

    /// Add the product the shapes belong to, which programs expect around every shape.
    fn product(&mut self, items: &[usize], context: usize) {
        let application = self.add(
            "APPLICATION_CONTEXT('core data for automotive mechanical design processes')".into(),
        );
        self.add(format!(
            "APPLICATION_PROTOCOL_DEFINITION('international standard','automotive_design',2000,\
             #{application})"
        ));
        let product_context = self.add(format!("PRODUCT_CONTEXT('',#{application},'mechanical')"));
        let product = self.add(format!("PRODUCT('part','part','',(#{product_context}))"));
        self.add(format!(
            "PRODUCT_RELATED_PRODUCT_CATEGORY('part',$,(#{product}))"
        ));
        let formation = self.add(format!("PRODUCT_DEFINITION_FORMATION('','',#{product})"));
        let definition_context = self.add(format!(
            "PRODUCT_DEFINITION_CONTEXT('part definition',#{application},'design')"
        ));
        let definition = self.add(format!(
            "PRODUCT_DEFINITION('design','',#{formation},#{definition_context})"
        ));
        let shape = self.add(format!("PRODUCT_DEFINITION_SHAPE('','',#{definition})"));
        let representation = self.add(format!(
            "ADVANCED_BREP_SHAPE_REPRESENTATION('',({}),#{context})",
            references(items)
        ));
        self.add(format!(
            "SHAPE_DEFINITION_REPRESENTATION(#{shape},#{representation})"
        ));
    }

    fn point(&mut self, point: Point<3>) -> usize {
        let [x, y, z] = [point.x(), point.y(), point.z()].map(|c| real(c.get::<millimeter>()));
        self.add(format!("CARTESIAN_POINT('',({x},{y},{z}))"))
    }

    fn direction(&mut self, direction: Dir<3>) -> usize {
        let [x, y, z] = direction.components().map(real);
        self.add(format!("DIRECTION('',({x},{y},{z}))"))
    }

    /// Add a coordinate system from its origin, its z-axis and its x-axis.
    ///
    /// Missing axes are replaced by the default axes.
    fn placement(
        &mut self,
        origin: Point<3>,
        axis: Option<Dir<3>>,
        reference: Option<Dir<3>>,
    ) -> usize {
        let origin = self.point(origin);
        let mut optional = |direction: Option<Dir<3>>| match direction {
            Some(direction) => format!("#{}", self.direction(direction)),
            None => String::from("$"),
        };
        let (axis, reference) = (optional(axis), optional(reference));
        self.add(format!(
            "AXIS2_PLACEMENT_3D('',#{origin},{axis},{reference})"
        ))
    }

    /// Add a coordinate system from its origin and its z-axis.
    fn placement_around(&mut self, origin: Point<3>, axis: Dir<3>) -> usize {
        let reference = perpendicular_directions(axis).map(|(first, _)| first);
        self.placement(origin, Some(axis), reference)
    }

    fn surface(&mut self, surface: Surface) -> usize {
        match surface {
            Surface::Plane { origin, normal } => {
                let placement = self.placement_around(origin, normal);
                self.add(format!("PLANE('',#{placement})"))
            }
            Surface::Cylinder { axis, radius } => {
                let placement = self.placement_around(axis.origin, axis.direction);
                let radius = real(radius.get::<millimeter>());
                self.add(format!("CYLINDRICAL_SURFACE('',#{placement},{radius})"))
            }
            Surface::Sphere { center, radius } => {
                let placement = self.placement(center, None, None);
                let radius = real(radius.get::<millimeter>());
                self.add(format!("SPHERICAL_SURFACE('',#{placement},{radius})"))
            }
        }
    }

    /// Add the curve an edge follows from its start to its end.
    fn curve(&mut self, solid: &Solid, id: EdgeId) -> usize {
        let edge = solid.edges[id.0];
        let start = solid.vertices[edge.start.0];
        match edge.curve {
            Curve::Line => {
                let direction = solid.vertices[edge.end.0]
                    .direction_from(start)
                    .unwrap_or(Axis::<3>::z().direction);
                let origin = self.point(start);
                let direction = self.direction(direction);
                let vector = self.add(format!("VECTOR('',#{direction},1.)"));
                self.add(format!("LINE('',#{origin},#{vector})"))
            }
            Curve::Circle { center, normal } => {
                let placement =
                    self.placement(center, Some(normal), start.direction_from(center).ok());
                let radius = real(start.distance_to(center).get::<millimeter>());
                self.add(format!("CIRCLE('',#{placement},{radius})"))
            }
            Curve::Ellipse {
                center,
                major,
                minor,
            } => {
                let placement = self.placement(
                    center,
                    Curve::ellipse_normal(major, minor),
                    major.direction_from(Point::<3>::origin()).ok(),
                );
                let [major, minor] = [major, minor].map(|d| real(d.norm().get::<millimeter>()));
                self.add(format!("ELLIPSE('',#{placement},{major},{minor})"))
            }
            Curve::Crossing(_) => {
                let spans = solid.spans(EdgeUse {
                    edge: id,
                    reversed: false,
                });
                self.spline(&spans)
            }
        }
    }

    /// Add a spline that follows pieces of a curve, which continue each other.
    ///
    /// The spline consists of sections that agree with the curve in where they start and end
    /// and in their directions there.
    fn spline(&mut self, spans: &[Span]) -> usize {
        let mut controls: Vec<Point<3>> = spans.first().map(|s| s.start).into_iter().collect();
        for span in spans {
            let mut sections = 4;
            while sections < 1024 && deviation(span, sections) > ACCURACY {
                sections *= 2;
            }
            for section in 0..sections {
                controls.extend_from_slice(&section_controls(span, section, sections)[1..]);
            }
        }
        let sections = controls.len() / 3;

        let points: Vec<usize> = controls.iter().map(|point| self.point(*point)).collect();
        let repeats: Vec<&str> = (0..=sections)
            .map(|knot| {
                if knot == 0 || knot == sections {
                    "4"
                } else {
                    "3"
                }
            })
            .collect();
        let knots: Vec<String> = (0..=sections).map(|knot| real(knot as f64)).collect();
        self.add(format!(
            "B_SPLINE_CURVE_WITH_KNOTS('',3,({}),.UNSPECIFIED.,.F.,.F.,({}),({}),.UNSPECIFIED.)",
            references(&points),
            repeats.join(","),
            knots.join(",")
        ))
    }

    /// Add the faces of a solid as a closed shell.
    ///
    /// The faces around a void are turned around, because the faces of a shell have to point
    /// away from the volume it encloses.
    fn shell(&mut self, solid: &Solid, is_void: bool) -> usize {
        let vertices: Vec<usize> = solid
            .vertices
            .iter()
            .map(|vertex| {
                let point = self.point(*vertex);
                self.add(format!("VERTEX_POINT('',#{point})"))
            })
            .collect();
        let edges: Vec<usize> = (0..solid.edges.len())
            .map(|index| {
                let edge = solid.edges[index];
                let curve = self.curve(solid, EdgeId(index));
                let (start, end) = (vertices[edge.start.0], vertices[edge.end.0]);
                self.add(format!("EDGE_CURVE('',#{start},#{end},#{curve},.T.)"))
            })
            .collect();

        let flag = |is_true: bool| if is_true { ".T." } else { ".F." };
        let mut faces = vec![];
        for face in &solid.faces {
            let mut bounds = vec![];
            for (index, boundary) in face.boundaries.iter().enumerate() {
                let uses: Vec<usize> = boundary
                    .iter()
                    .map(|edge_use| {
                        self.add(format!(
                            "ORIENTED_EDGE('',*,*,#{},{})",
                            edges[edge_use.edge.0],
                            flag(!edge_use.reversed)
                        ))
                    })
                    .collect();
                let edge_loop = self.add(format!("EDGE_LOOP('',({}))", references(&uses)));
                // the first boundary of a face is its outline and the others are holes
                let kind = if index == 0 {
                    "FACE_OUTER_BOUND"
                } else {
                    "FACE_BOUND"
                };
                bounds.push(self.add(format!("{kind}('',#{edge_loop},{})", flag(!is_void))));
            }
            let surface = self.surface(face.surface);
            faces.push(self.add(format!(
                "ADVANCED_FACE('',({}),#{surface},{})",
                references(&bounds),
                flag(face.flipped == is_void)
            )));
        }
        self.add(format!("CLOSED_SHELL('',({}))", references(&faces)))
    }
}

/// Return the four points that control a section of a spline along a piece of a curve.
fn section_controls(span: &Span, section: usize, sections: usize) -> [Point<3>; 4] {
    let width = 1. / sections as f64;
    let (from, to) = (section as f64 * width, (section + 1) as f64 * width);
    let (start, end) = (span.point_at(from), span.point_at(to));
    [
        start,
        start + span.travel_at(from) * (width / 3.),
        end - span.travel_at(to) * (width / 3.),
        end,
    ]
}

/// Return how far the middles of the sections of a spline are away from the curve it follows.
fn deviation(span: &Span, sections: usize) -> Length {
    (0..sections)
        .map(|section| {
            let [a, b, c, d] = section_controls(span, section, sections);
            let on_spline = (a + b * 3. + c * 3. + d) * 0.125;
            let on_curve = span.point_at((section as f64 + 0.5) / sections as f64);
            on_spline.distance_to(on_curve)
        })
        .fold(ACCURACY * 0., Length::max)
}

fn references(entities: &[usize]) -> String {
    let references: Vec<String> = entities.iter().map(|entity| format!("#{entity}")).collect();
    references.join(",")
}

/// Return a number as it is written in STEP files, which is always with a decimal point.
fn real(value: f64) -> String {
    // adding zero turns a negative zero into a positive one
    let text = format!("{:?}", value + 0.);
    match text.split_once('e') {
        Some((mantissa, exponent)) if mantissa.contains('.') => format!("{mantissa}E{exponent}"),
        Some((mantissa, exponent)) => format!("{mantissa}.E{exponent}"),
        None => text.strip_suffix('0').map_or(text.clone(), String::from),
    }
}

#[cfg(test)]
mod tests {
    use super::super::measure::tests::slanted_rod;
    use super::*;
    use crate::{Axis, IntoAngle, IntoLength, point};

    fn cube() -> Solid {
        Solid::cuboid(point!(-1.m(), -1.m(), -1.m()), 2.m(), 2.m(), 2.m()).unwrap()
    }

    fn count(content: &str, entity: &str) -> usize {
        content.matches(&format!("= {entity}(")).count()
    }

    /// Assert that every entity an entity refers to exists.
    fn assert_references_exist(content: &str) {
        let entity_count = content.lines().filter(|line| line.starts_with('#')).count();
        for line in content.lines().filter(|line| line.starts_with('#')) {
            let (_, definition) = line.split_once('=').unwrap();
            for reference in definition.split('#').skip(1) {
                let digits: String = reference.chars().take_while(char::is_ascii_digit).collect();
                let number: usize = digits.parse().unwrap();
                assert!((1..=entity_count).contains(&number), "{line}");
            }
        }
    }

    #[test]
    fn starts_and_ends_like_a_step_file() {
        let content = cube().step();
        assert!(content.starts_with("ISO-10303-21;\nHEADER;"));
        assert!(content.ends_with("ENDSEC;\nEND-ISO-10303-21;\n"));
        assert_references_exist(&content);
    }

    #[test]
    fn cube_has_six_faces_twelve_edges_and_eight_vertices() {
        let content = cube().step();
        assert_eq!(count(&content, "MANIFOLD_SOLID_BREP"), 1);
        assert_eq!(count(&content, "CLOSED_SHELL"), 1);
        assert_eq!(count(&content, "ADVANCED_FACE"), 6);
        assert_eq!(count(&content, "PLANE"), 6);
        assert_eq!(count(&content, "EDGE_CURVE"), 12);
        assert_eq!(count(&content, "ORIENTED_EDGE"), 24);
        assert_eq!(count(&content, "VERTEX_POINT"), 8);
    }

    #[test]
    fn coordinates_are_in_millimeters() {
        let content = cube().step();
        assert!(content.contains("SI_UNIT(.MILLI.,.METRE.)"));
        assert!(content.contains("CARTESIAN_POINT('',(-1000.,-1000.,-1000.))"));
        assert!(content.contains("CARTESIAN_POINT('',(1000.,1000.,1000.))"));
    }

    #[test]
    fn numbers_are_written_with_a_decimal_point() {
        assert_eq!(real(2.), "2.");
        assert_eq!(real(-0.), "0.");
        assert_eq!(real(-12.5), "-12.5");
        assert_eq!(real(1e-7), "1.E-7");
        assert_eq!(real(2.5e20), "2.5E20");
    }

    #[test]
    fn round_solids_keep_their_surfaces_and_curves() {
        let cylinder = Solid::cylinder(1.m(), 2.m()).unwrap().step();
        assert!(count(&cylinder, "CYLINDRICAL_SURFACE") > 0);
        assert!(count(&cylinder, "CIRCLE") > 0);
        assert!(cylinder.contains(",1000.)"));
        let sphere = Solid::sphere(1.m()).unwrap().step();
        assert!(count(&sphere, "SPHERICAL_SURFACE") > 0);
        assert_references_exist(&sphere);
    }

    #[test]
    fn faces_that_point_against_their_surface_are_marked() {
        let hole = Solid::cylinder(0.5.m(), 4.m()).unwrap();
        let content = cube().subtract(&hole).unwrap().unwrap().step();
        let cylinders: Vec<usize> = content
            .lines()
            .filter(|line| line.contains("CYLINDRICAL_SURFACE"))
            .map(|line| line[1..].split_once(' ').unwrap().0.parse().unwrap())
            .collect();
        assert!(!cylinders.is_empty());
        for cylinder in cylinders {
            assert!(content.contains(&format!("#{cylinder},.F.)")));
        }
    }

    #[test]
    fn holes_are_bounds_next_to_the_outline_of_a_face() {
        let hole = Solid::cylinder(0.5.m(), 4.m()).unwrap();
        let content = cube().subtract(&hole).unwrap().unwrap().step();
        let face_count = count(&content, "ADVANCED_FACE");
        assert_eq!(count(&content, "FACE_OUTER_BOUND"), face_count);
        assert_eq!(count(&content, "FACE_BOUND"), 2);
    }

    #[test]
    fn slanted_cuts_are_ellipses() {
        let content = slanted_rod(1., 1., 2.).step();
        assert!(count(&content, "ELLIPSE") > 0);
        assert_references_exist(&content);
    }

    #[test]
    fn crossings_are_splines_through_their_ends() {
        let wide = Solid::cylinder(1.m(), 4.m()).unwrap();
        let thin = Solid::cylinder(0.5.m(), 4.m())
            .unwrap()
            .rotated_around(Axis::<3>::x(), 90.deg());
        let solid = wide.subtract(&thin).unwrap().unwrap();
        let content = solid.step();
        assert!(count(&content, "B_SPLINE_CURVE_WITH_KNOTS") > 0);
        assert_references_exist(&content);
    }

    #[test]
    fn splines_stay_close_to_their_curves() {
        let wide = Solid::cylinder(1.m(), 4.m()).unwrap();
        let thin = Solid::cylinder(0.5.m(), 4.m())
            .unwrap()
            .rotated_around(Axis::<3>::x(), 90.deg());
        let solid = wide.subtract(&thin).unwrap().unwrap();
        let crossing = (0..solid.edges().len())
            .map(EdgeId)
            .find(|id| matches!(solid.edges()[id.0].curve, Curve::Crossing(_)))
            .unwrap();
        for span in solid.spans(EdgeUse {
            edge: crossing,
            reversed: false,
        }) {
            assert!(deviation(&span, 2) > deviation(&span, 64));
            assert!(deviation(&span, 1024) < ACCURACY);
        }
    }

    #[test]
    fn separate_bodies_are_separate_solids() {
        let far = cube().translated(point!(5.m(), 0.m(), 0.m()));
        let content = cube().add(&far).unwrap().unwrap().step();
        assert_eq!(count(&content, "MANIFOLD_SOLID_BREP"), 2);
        assert_eq!(count(&content, "CLOSED_SHELL"), 2);
    }

    #[test]
    fn voids_belong_to_the_body_around_them() {
        let bubble = Solid::sphere(0.5.m()).unwrap();
        let far = cube().translated(point!(5.m(), 0.m(), 0.m()));
        let solid = far.add(&cube().subtract(&bubble).unwrap().unwrap());
        let content = solid.unwrap().unwrap().step();
        assert_eq!(count(&content, "MANIFOLD_SOLID_BREP"), 1);
        assert_eq!(count(&content, "BREP_WITH_VOIDS"), 1);
        assert_eq!(count(&content, "ORIENTED_CLOSED_SHELL"), 1);
        assert_eq!(count(&content, "CLOSED_SHELL"), 3);
        assert_references_exist(&content);
    }
}
