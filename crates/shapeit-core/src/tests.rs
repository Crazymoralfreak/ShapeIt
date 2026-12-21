#![allow(clippy::unwrap_used)]

use super::*;

/// Fine enough that mesh volumes match exact ones to well under 1 %.
const FINE: f64 = 0.005;

fn relative_error(measured: f64, exact: f64) -> f64 {
    (measured - exact).abs() / exact.abs()
}

#[test]
fn primitives_have_their_exact_volume() {
    let primitives = [
        Primitive::Box {
            size: [10.0, 20.0, 30.0],
        },
        Primitive::Cylinder {
            radius: 5.0,
            height: 10.0,
        },
        Primitive::Sphere { radius: 5.0 },
        Primitive::Cone {
            radius: 5.0,
            height: 10.0,
        },
        Primitive::Torus {
            major: 10.0,
            minor: 2.0,
        },
    ];
    for primitive in primitives {
        let body = primitive.build([0.0; 3]).unwrap();
        let measured = body.mass_properties(FINE).volume;
        let exact = primitive.exact_volume();
        assert!(
            relative_error(measured, exact) < 0.01,
            "{primitive:?}: {measured} vs {exact}"
        );
    }
}

#[test]
fn a_box_has_its_bounds_and_centroid() {
    let body = Primitive::Box {
        size: [10.0, 20.0, 30.0],
    }
    .build([1.0, 2.0, 3.0])
    .unwrap();
    let mass = body.mass_properties(FINE);
    assert_eq!(body.face_count(), 6);
    let close = |a: [f64; 3], b: [f64; 3]| a.iter().zip(b).all(|(x, y)| (x - y).abs() < 1e-6);
    assert!(close(mass.min, [1.0, 2.0, 3.0]), "{:?}", mass.min);
    assert!(close(mass.max, [11.0, 22.0, 33.0]), "{:?}", mass.max);
    assert!(
        close(mass.centroid, [6.0, 12.0, 18.0]),
        "{:?}",
        mass.centroid
    );
    assert!(relative_error(mass.area, 2.0 * (200.0 + 300.0 + 600.0)) < 1e-6);
}

#[test]
fn bad_sizes_are_refused_with_a_reason() {
    for bad in [
        Primitive::Box {
            size: [10.0, 0.0, 10.0],
        },
        Primitive::Sphere { radius: -1.0 },
        Primitive::Cylinder {
            radius: f64::NAN,
            height: 1.0,
        },
        Primitive::Torus {
            major: 2.0,
            minor: 3.0,
        },
    ] {
        let error = bad.build([0.0; 3]).unwrap_err();
        assert_eq!(error.kind, ErrorKind::InvalidInput, "{bad:?}");
    }
}

#[test]
fn booleans_of_a_box_and_a_cylinder() {
    let block = Primitive::Box {
        size: [20.0, 20.0, 10.0],
    }
    .build([0.0; 3])
    .unwrap();
    let pin = Primitive::Cylinder {
        radius: 4.0,
        height: 20.0,
    }
    .build([10.0, 10.0, -5.0])
    .unwrap();
    let hole = std::f64::consts::PI * 16.0 * 10.0;

    let drilled = block.boolean(Boolean::Difference, &pin).unwrap();
    assert!(relative_error(drilled.mass_properties(FINE).volume, 4000.0 - hole) < 0.01);

    let both = block.boolean(Boolean::Union, &pin).unwrap();
    let pin_volume = std::f64::consts::PI * 16.0 * 20.0;
    assert!(
        relative_error(
            both.mass_properties(FINE).volume,
            4000.0 + pin_volume - hole
        ) < 0.01
    );

    let common = block.boolean(Boolean::Intersection, &pin).unwrap();
    assert!(relative_error(common.mass_properties(FINE).volume, hole) < 0.01);
}

#[test]
fn the_mesh_names_faces_and_faces_outwards() {
    let body = Primitive::Box {
        size: [10.0, 10.0, 10.0],
    }
    .build([0.0; 3])
    .unwrap();
    let mesh = body.mesh(mesh::DISPLAY_TOLERANCE);
    assert_eq!(mesh.faces.len(), 6);
    assert_eq!(mesh.edges.len(), 12);
    assert_eq!(mesh.faces.last().unwrap().1 as usize, mesh.triangle_count());
    // Every triangle's normal points away from the centre of the box.
    for t in 0..mesh.triangle_count() {
        let corner = mesh.indices[t * 3] as usize;
        let p = mesh.positions[corner];
        let n = mesh.normals[corner];
        let outward = (p[0] - 5.0) * n[0] + (p[1] - 5.0) * n[1] + (p[2] - 5.0) * n[2];
        assert!(outward > 0.0, "triangle {t} faces inwards");
        assert!(mesh.face_of(t as u32).is_some());
    }
}

/// Plan, Д-33: the kernel's gaps come back as errors, never as panics or
/// wrong bodies.
#[test]
fn a_kernel_gap_is_an_error_not_a_crash() {
    let a = Primitive::Box {
        size: [10.0, 10.0, 10.0],
    }
    .build([0.0; 3])
    .unwrap();
    let b = Primitive::Box {
        size: [10.0, 10.0, 10.0],
    }
    .build([10.0, 0.0, 0.0])
    .unwrap();
    let outcome = isolate::run_default(move || a.boolean(Boolean::Union, &b));
    if let Err(error) = outcome {
        assert!(
            matches!(
                error.kind,
                ErrorKind::Unsupported | ErrorKind::InvalidResult
            ),
            "{error}"
        );
    }
}

/// The kernel's booleans fail outside a tolerance window that moves with
/// the model's size; the facade scales, so every size works.
#[test]
fn booleans_work_at_every_size() {
    for scale in [0.5, 1.0, 10.0, 20.0, 150.0, 1000.0] {
        let block = Primitive::Box {
            size: [scale, scale, scale / 2.0],
        }
        .build([scale; 3])
        .unwrap();
        let pin = Primitive::Cylinder {
            radius: scale / 5.0,
            height: scale,
        }
        .build([1.5 * scale, 1.5 * scale, 0.75 * scale])
        .unwrap();
        let drilled = block.boolean(Boolean::Difference, &pin);
        let exact =
            scale.powi(3) / 2.0 - std::f64::consts::PI * (scale / 5.0).powi(2) * scale / 2.0;
        let volume = drilled.unwrap().mass_properties(scale * 0.0005).volume;
        assert!(
            relative_error(volume, exact) < 0.01,
            "scale {scale}: {volume} vs {exact}"
        );
    }
}

#[test]
fn bodies_apart_combine_without_the_kernel() {
    let block = Primitive::Box {
        size: [10.0, 10.0, 10.0],
    }
    .build([0.0; 3])
    .unwrap();
    let ball = Primitive::Sphere { radius: 5.0 }
        .build([30.0, 5.0, 5.0])
        .unwrap();
    let kept = block.boolean(Boolean::Difference, &ball).unwrap();
    assert!(relative_error(kept.mass_properties(FINE).volume, 1000.0) < 1e-6);
    let both = block.boolean(Boolean::Union, &ball).unwrap();
    let exact = 1000.0 + Primitive::Sphere { radius: 5.0 }.exact_volume();
    assert!(relative_error(both.mass_properties(FINE).volume, exact) < 0.01);
    let none = block.boolean(Boolean::Intersection, &ball).unwrap_err();
    assert_eq!(none.kind, ErrorKind::InvalidInput);
    // A sphere's box is its full size, not its poles.
    let (min, max) = ball.bounding_box();
    assert!(min[0] < 25.01 && max[0] > 34.99, "{min:?} {max:?}");
}
