#![allow(clippy::unwrap_used, clippy::panic)]

use std::f64::consts::PI;

use super::*;
use crate::mesh::DISPLAY_TOLERANCE;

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

/// Booleans the kernel cannot do exactly come out faceted, with the right
/// volume (exact formulas) and closed.
#[test]
fn what_the_kernel_cannot_do_comes_out_faceted() {
    let cube = |at: [f64; 3]| {
        Primitive::Box {
            size: [10.0, 10.0, 10.0],
        }
        .build(at)
        .unwrap()
    };
    let sphere = |r: f64, at: [f64; 3]| Primitive::Sphere { radius: r }.build(at).unwrap();
    let ball = |r: f64| Primitive::Sphere { radius: r }.exact_volume();
    let cylinder = Primitive::Cylinder {
        radius: 3.0,
        height: 20.0,
    };
    let upright = cylinder.build([0.0, 0.0, -10.0]).unwrap();
    let across = cylinder
        .build([0.0, 0.0, -10.0])
        .unwrap()
        .rotated([0.0; 3], [1.0, 0.0, 0.0], 90.0)
        .unwrap();
    // Two cylinders crossing share a Steinmetz solid of 16/3 r³.
    let steinmetz = 2.0 * cylinder.exact_volume() - 16.0 / 3.0 * 27.0;
    let cases = [
        (
            "side by side",
            cube([0.0; 3]),
            cube([10.0, 0.0, 0.0]),
            Boolean::Union,
            2000.0,
        ),
        (
            "corner",
            cube([0.0; 3]),
            sphere(4.0, [10.0; 3]),
            Boolean::Difference,
            1000.0 - ball(4.0) / 8.0,
        ),
        (
            "face",
            cube([0.0; 3]),
            sphere(4.0, [5.0, 5.0, 10.0]),
            Boolean::Difference,
            1000.0 - ball(4.0) / 2.0,
        ),
        (
            "inside",
            cube([0.0; 3]),
            sphere(2.0, [5.0; 3]),
            Boolean::Difference,
            1000.0 - ball(2.0),
        ),
        (
            "inside, common",
            cube([0.0; 3]),
            sphere(2.0, [5.0; 3]),
            Boolean::Intersection,
            ball(2.0),
        ),
        ("cross", upright, across, Boolean::Union, steinmetz),
    ];
    for (name, a, b, op, volume) in cases {
        let result = a
            .boolean(op, &b)
            .unwrap_or_else(|e| panic!("{name}: {e:?}"));
        assert!(!result.is_exact(), "{name}");
        let got = result.mass_properties(FINE).volume;
        assert!(
            relative_error(got, volume) < 0.003,
            "{name}: {got} vs {volume}"
        );
        let mesh = result.mesh(DISPLAY_TOLERANCE);
        assert!(!mesh.edges.is_empty(), "{name}: edges where faces meet");
        assert_eq!(mesh.faces.len(), result.face_count(), "{name}");
    }
}

/// Faceted bodies move, turn and take part in further booleans.
#[test]
fn faceted_bodies_move_turn_and_combine() {
    let cube = Primitive::Box {
        size: [10.0, 10.0, 10.0],
    }
    .build([0.0; 3])
    .unwrap();
    let ball = Primitive::Sphere { radius: 4.0 }.build([10.0; 3]).unwrap();
    let cut = cube.boolean(Boolean::Difference, &ball).unwrap();
    let volume = cut.mass_properties(FINE).volume;

    let moved = cut.translated([5.0, 0.0, 0.0]);
    let p = moved.mass_properties(FINE);
    assert!(relative_error(p.volume, volume) < 1e-9);
    assert!((p.min[0] - 5.0).abs() < 1e-9);

    // A quarter turn about z through the origin: x becomes y.
    let turned = cut.rotated([0.0; 3], [0.0, 0.0, 1.0], 90.0).unwrap();
    let t = turned.mass_properties(FINE);
    assert!(relative_error(t.volume, volume) < 1e-9);
    assert!(
        (t.max[0] - 0.0).abs() < 1e-9 && (t.min[0] + 10.0).abs() < 1e-9,
        "{t:?}"
    );

    // A hole through the faceted body.
    let pin = Primitive::Cylinder {
        radius: 1.0,
        height: 20.0,
    }
    .build([3.0, 3.0, -5.0])
    .unwrap();
    let drilled = cut.boolean(Boolean::Difference, &pin).unwrap();
    let hole = PI * 10.0;
    assert!(relative_error(drilled.mass_properties(FINE).volume, volume - hole) < 0.003);
}

/// Exact booleans stay exact.
#[test]
fn exact_booleans_stay_exact() {
    let cube = Primitive::Box {
        size: [10.0, 10.0, 10.0],
    }
    .build([0.0; 3])
    .unwrap();
    let pocket = Primitive::Box {
        size: [4.0, 4.0, 5.0],
    }
    .build([3.0, 3.0, 5.0])
    .unwrap();
    let flush = cube.boolean(Boolean::Difference, &pocket).unwrap();
    assert!(flush.is_exact());
    assert!(relative_error(flush.mass_properties(FINE).volume, 920.0) < 1e-6);
}

/// The kernel's mesh of an exact union can have T-junctions along the
/// intersection curve; they are closed, so the body takes part in a mesh
/// boolean after it.
#[test]
fn exact_results_mesh_closed_for_later_booleans() {
    let bar = Primitive::Cylinder {
        radius: 3.0,
        height: 60.0,
    }
    .build([0.0, 0.0, -30.0])
    .unwrap()
    .rotated([0.0; 3], [0.0, 1.0, 0.0], 90.0)
    .unwrap();
    let ball = |x: f64| {
        Primitive::Sphere { radius: 9.0 }
            .build([x, 0.0, 0.0])
            .unwrap()
    };
    let one = bar.boolean(Boolean::Union, &ball(-30.0)).unwrap();
    let both = one.boolean(Boolean::Union, &ball(30.0)).unwrap();
    // Two balls, and the bar outside them: the bar is inside a ball where
    // d² + r² < 81, a cylinder of length √72 and a cap.
    let d = 72.0_f64.sqrt();
    let cap = 81.0 * (9.0 - d) - (729.0 - d.powi(3)) / 3.0;
    let inside = PI * (9.0 * d + cap);
    let volume =
        2.0 * Primitive::Sphere { radius: 9.0 }.exact_volume() + PI * 9.0 * 60.0 - 2.0 * inside;
    let got = both.mass_properties(FINE).volume;
    assert!(relative_error(got, volume) < 0.003, "{got} vs {volume}");
}
