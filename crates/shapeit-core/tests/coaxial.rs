//! Booleans of bodies turned about one axis stay exact even when their
//! faces coincide.
#![allow(clippy::unwrap_used, clippy::panic)]

use std::f64::consts::PI;

use shapeit_core::{Body, Boolean, EdgeProfile, Primitive};

fn cylinder(radius: f64, height: f64, z: f64) -> Body {
    Primitive::Cylinder { radius, height }
        .build([0.0, 0.0, z])
        .unwrap()
}

fn volume(body: &Body) -> f64 {
    body.mass_properties(0.001).volume
}

fn near(body: &Body, expected: f64) {
    assert!(body.is_exact(), "not exact");
    let v = volume(body);
    assert!((v - expected).abs() < expected * 1e-3, "{v} of {expected}");
}

#[test]
fn a_bushing_with_a_flange_is_exact() {
    let boss = cylinder(12.0, 20.0, 0.0);
    let flange = cylinder(18.0, 4.0, 0.0);
    let both = boss.boolean(Boolean::Union, &flange).unwrap();
    near(&both, PI * (144.0 * 20.0 + (324.0 - 144.0) * 4.0));
    let bored = both
        .boolean(Boolean::Difference, &cylinder(9.0, 30.0, -5.0))
        .unwrap();
    near(&bored, PI * (63.0 * 20.0 + 180.0 * 4.0));
    let (lo, hi) = bored.bounding_box();
    // The box of an exact body is a hair wider than the body.
    assert!(
        (hi[2] - lo[2] - 20.0).abs() < 1.0 && (hi[0] - 18.0).abs() < 0.5,
        "{lo:?} {hi:?}"
    );
}

#[test]
fn stacked_and_flush_parts_are_exact() {
    let stacked = cylinder(5.0, 10.0, 0.0)
        .boolean(Boolean::Union, &cylinder(5.0, 10.0, 10.0))
        .unwrap();
    near(&stacked, PI * 25.0 * 20.0);
    let common = cylinder(8.0, 10.0, 0.0)
        .boolean(Boolean::Intersection, &cylinder(5.0, 10.0, 4.0))
        .unwrap();
    near(&common, PI * 25.0 * 6.0);
    let cup = cylinder(8.0, 10.0, 0.0)
        .boolean(Boolean::Difference, &cylinder(6.0, 8.0, 2.0))
        .unwrap();
    near(&cup, PI * (64.0 * 10.0 - 36.0 * 8.0));
}

#[test]
fn a_cone_on_a_cylinder_is_exact() {
    let tip = Primitive::Cone {
        radius: 6.0,
        height: 9.0,
    }
    .build([0.0, 0.0, 10.0])
    .unwrap();
    let pin = cylinder(6.0, 10.0, 0.0)
        .boolean(Boolean::Union, &tip)
        .unwrap();
    near(&pin, PI * 36.0 * (10.0 + 3.0));
}

#[test]
fn rims_of_a_turned_body_are_rounded_and_bevelled_exactly() {
    let part = cylinder(12.0, 20.0, 0.0)
        .boolean(Boolean::Union, &cylinder(18.0, 4.0, 0.0))
        .unwrap()
        .boolean(Boolean::Difference, &cylinder(9.0, 30.0, -5.0))
        .unwrap();
    let before = volume(&part);
    let ring = |r: f64, s: f64, outward: f64| s * s / 2.0 * 2.0 * PI * (r + outward * s / 3.0);
    // The rim of the bore (taken off) and the corner at the flange (filled).
    for (point, expected) in [
        ([9.0, 0.0, 20.0], -ring(9.0, 2.0, 1.0)),
        ([0.0, 12.0, 4.0], ring(12.0, 2.0, 1.0)),
    ] {
        let done = part
            .fillet(&[point], 2.0, EdgeProfile::Chamfer, 0.5)
            .unwrap();
        near(&done, before + expected);
        let round = part.fillet(&[point], 2.0, EdgeProfile::Round, 0.5).unwrap();
        assert!(round.is_exact());
        let change = volume(&round) - before;
        // A rounding leaves less of the corner's square than a bevel does.
        let share = (1.0 - PI / 4.0) / 0.5;
        assert!(
            (change - expected * share).abs() < expected.abs() * 0.1,
            "{change} against {expected}"
        );
    }
    // Both ends of one face at once, and a size too large.
    let both = part
        .fillet(
            &[[9.0, 0.0, 20.0], [12.0, 0.0, 20.0]],
            1.0,
            EdgeProfile::Chamfer,
            0.5,
        )
        .unwrap();
    near(&both, before - ring(9.0, 1.0, 1.0) - ring(12.0, 1.0, -1.0));
    let refused = part.fillet(&[[9.0, 0.0, 20.0]], 20.0, EdgeProfile::Chamfer, 0.5);
    assert!(refused.unwrap_err().detail.contains("at most"));
}

#[test]
fn a_bore_of_a_turned_body_is_widened_exactly() {
    let part = cylinder(12.0, 20.0, 0.0)
        .boolean(Boolean::Union, &cylinder(18.0, 4.0, 0.0))
        .unwrap()
        .boolean(Boolean::Difference, &cylinder(6.0, 30.0, -5.0))
        .unwrap();
    // The wall of the bore, a little off it as a click gives it.
    let wider = part
        .offset_faces(&[[0.089, -5.998, 10.0]], -3.0, 0.5)
        .unwrap();
    near(&wider, PI * (63.0 * 20.0 + 180.0 * 4.0));
}
