//! Tests that the parts constructed in `examples/` have the expected properties.

use core::f64::consts::PI;

use anvil::{Axis, Cuboid, Cylinder, IntoLength, point};
use approx::assert_relative_eq;
use uom::si::volume::cubic_millimeter;

#[test]
fn lego_brick_volume() {
    let block = Cuboid::from_dim(16.mm(), 16.mm(), 9.6.mm());
    let studs = Cylinder::from_diameter(4.8.mm(), 1.6.mm())
        .move_to(point!(4.mm(), 4.mm(), 5.6.mm()))
        .circular_pattern(Axis::<3>::z(), 4);
    let inner_block =
        Cuboid::from_dim(14.8.mm(), 14.8.mm(), 9.6.mm()).move_to(point!(0.m(), 0.m(), -0.6.mm()));
    let inner_tube = Cylinder::from_diameter(6.5.mm(), 8.4.mm())
        .subtract(&Cylinder::from_diameter(5.9.mm(), 8.4.mm()));
    let brick = block.add(&studs).subtract(&inner_block).add(&inner_tube);

    let block_volume = 16. * 16. * 9.6;
    let studs_volume = 4. * PI * 2.4 * 2.4 * 1.6;
    let cavity_volume = 14.8 * 14.8 * 9.;
    let tube_volume = PI / 4. * (6.5 * 6.5 - 5.9 * 5.9) * 8.4;
    assert!(!brick.is_empty());
    assert_relative_eq!(
        brick.volume().get::<cubic_millimeter>(),
        block_volume + studs_volume - cavity_volume + tube_volume,
        max_relative = 1e-6
    );
}
