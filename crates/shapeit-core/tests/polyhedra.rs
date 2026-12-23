//! What is made of flat faces stays exact: shells and booleans the kernel
//! cannot do are computed on the mesh and given back their planes.
#![allow(clippy::unwrap_used, clippy::panic)]

use shapeit_core::{Body, Boolean, Primitive};

fn block(size: [f64; 3], at: [f64; 3]) -> Body {
    Primitive::Box { size }.build(at).unwrap()
}

fn near(body: &Body, expected: f64) {
    assert!(body.is_exact(), "not exact");
    let v = body.mass_properties(0.001).volume;
    assert!((v - expected).abs() < expected * 1e-6, "{v} of {expected}");
}

#[test]
fn a_shelled_box_is_exact() {
    let body = block([40.0, 30.0, 20.0], [0.0; 3]);
    let outer = 40.0 * 30.0 * 20.0;
    // Closed all round: an inner surface of its own.
    near(
        &body.shell(&[], 2.0, 0.5).unwrap(),
        outer - 36.0 * 26.0 * 16.0,
    );
    let top = [0.0, 0.0, 20.0];
    let (lo, hi) = body.bounding_box();
    let top = [(lo[0] + hi[0]) / 2.0, (lo[1] + hi[1]) / 2.0, top[2]];
    let cup = body.shell(&[top], 2.0, 0.5).unwrap();
    near(&cup, outer - 36.0 * 26.0 * 18.0);
}

#[test]
fn flush_boxes_join_into_an_exact_body() {
    let a = block([10.0, 10.0, 10.0], [0.0; 3]);
    let b = block([4.0, 4.0, 4.0], [0.0; 3]);
    let joined = a.boolean(Boolean::Union, &b).unwrap();
    near(&joined, 1000.0);
    let cut = a.boolean(Boolean::Difference, &b).unwrap();
    near(&cut, 1000.0 - 64.0);
}
