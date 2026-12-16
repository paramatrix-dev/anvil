//! Tests that the parts constructed in `examples/` have the expected properties.

use core::f64::consts::PI;

use approx::assert_relative_eq;
use uom::si::volume::{cubic_meter, cubic_millimeter};

#[allow(dead_code)]
#[path = "../examples/00_lego.rs"]
mod lego;

#[allow(dead_code)]
#[path = "../examples/01_hinge.rs"]
mod hinge;

#[test]
fn lego_brick_volume() {
    let block_volume = 16. * 16. * 9.6;
    let studs_volume = 4. * PI * 2.4 * 2.4 * 1.6;
    let cavity_volume = 14.8 * 14.8 * 9.;
    let tube_volume = PI / 4. * (6.5 * 6.5 - 5.9 * 5.9) * 8.4;
    assert_relative_eq!(
        lego::construct().volume().get::<cubic_millimeter>(),
        block_volume + studs_volume - cavity_volume + tube_volume,
        max_relative = 1e-6
    );
}

#[test]
fn hinge_volume() {
    let base_area = 16.;
    let fillets_area = 2. * (1. - PI / 4.);
    let web_area = 7. * 2.5;
    let half_disc_area = PI * 3.5 * 3.5 / 2.;
    let profile_volume = 7. * (base_area + fillets_area + web_area + half_disc_area);
    let hinge_hole_volume = 7. * PI * 2.5 * 2.5;
    let mount_holes_volume = 4. * PI * 0.5 * 0.5;
    assert_relative_eq!(
        hinge::construct().volume().get::<cubic_meter>(),
        profile_volume - hinge_hole_volume - mount_holes_volume,
        max_relative = 1e-6
    );
}
