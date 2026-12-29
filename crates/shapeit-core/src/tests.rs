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
        // Flat bodies get their planes back, and the kernel now makes the
        // bowl a sphere leaves in a face; the other curved ones stay meshes.
        let exact = name == "side by side" || name == "face";
        assert_eq!(result.is_exact(), exact, "{name}");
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

mod profiles {
    use super::*;
    use crate::profile::{Extent, Profile, Segment};

    fn rectangle(x0: f64, y0: f64, x1: f64, y1: f64) -> Vec<Segment> {
        let p = [[x0, y0], [x1, y0], [x1, y1], [x0, y1]];
        (0..4)
            .map(|i| Segment::Line {
                a: p[i],
                b: p[(i + 1) % 4],
            })
            .collect()
    }

    fn circle(center: [f64; 2], radius: f64, clockwise: bool) -> Vec<Segment> {
        vec![Segment::Arc {
            center,
            radius,
            start: 0.0,
            sweep: if clockwise { -TAU } else { TAU },
        }]
    }

    fn on_xy(outer: Vec<Segment>, holes: Vec<Vec<Segment>>) -> Profile {
        Profile {
            origin: [0.0; 3],
            x_axis: [1.0, 0.0, 0.0],
            y_axis: [0.0, 1.0, 0.0],
            outer,
            holes,
        }
    }

    use std::f64::consts::TAU;

    /// Bounds are a mesh's, padded by up to 0.5 % of the size.
    fn near(a: f64, b: f64) -> bool {
        (a - b).abs() < 0.3
    }

    #[test]
    fn a_rectangle_extrudes_to_a_box() {
        let body = on_xy(rectangle(0.0, 0.0, 40.0, 20.0), vec![])
            .extrude(Extent::Distance { distance: 10.0 })
            .unwrap();
        let mass = body.mass_properties(FINE);
        assert!(
            relative_error(mass.volume, 8000.0) < 0.001,
            "{}",
            mass.volume
        );
        let (min, max) = body.bounding_box();
        assert!(near(min[2], 0.0) && near(max[2], 10.0));
        assert_eq!(body.face_count(), 6);
    }

    #[test]
    fn against_the_normal_and_both_ways() {
        let profile = on_xy(rectangle(0.0, 0.0, 10.0, 10.0), vec![]);
        let down = profile
            .extrude(Extent::Distance { distance: -5.0 })
            .unwrap();
        let (min, max) = down.bounding_box();
        assert!(near(min[2], -5.0) && near(max[2], 0.0), "{min:?} {max:?}");
        assert!(relative_error(down.mass_properties(FINE).volume, 500.0) < 0.001);
        let both = profile
            .extrude(Extent::Symmetric { distance: 8.0 })
            .unwrap();
        let (min, max) = both.bounding_box();
        assert!(near(min[2], -4.0) && near(max[2], 4.0));
        let sides = profile
            .extrude(Extent::TwoSides {
                forward: 3.0,
                backward: 1.0,
            })
            .unwrap();
        let (min, max) = sides.bounding_box();
        assert!(near(min[2], -1.0) && near(max[2], 3.0));
        assert!(relative_error(sides.mass_properties(FINE).volume, 400.0) < 0.001);
    }

    #[test]
    fn circles_and_holes_extrude_exactly() {
        let disk = on_xy(circle([0.0, 0.0], 5.0, false), vec![])
            .extrude(Extent::Distance { distance: 10.0 })
            .unwrap();
        assert!(relative_error(disk.mass_properties(FINE).volume, PI * 250.0) < 0.005);
        let plate = on_xy(
            rectangle(-20.0, -10.0, 20.0, 10.0),
            vec![circle([0.0, 0.0], 4.0, true)],
        )
        .extrude(Extent::Distance { distance: 5.0 })
        .unwrap();
        let exact = (800.0 - PI * 16.0) * 5.0;
        assert!(relative_error(plate.mass_properties(FINE).volume, exact) < 0.005);
        assert!(plate.is_exact());
    }

    #[test]
    fn holes_that_only_touch_the_wall_of_two_tubes_are_cut_exactly() {
        // Two hollow shafts in one body, and an oil hole in each that
        // begins on the lowest line of the outer wall.
        let tube = |y: f64| {
            Profile {
                origin: [0.0; 3],
                x_axis: [0.0, 1.0, 0.0],
                y_axis: [0.0, 0.0, 1.0],
                outer: circle([y, 0.0], 6.0, false),
                holes: vec![circle([y, 0.0], 3.5, true)],
            }
            .extrude(Extent::Distance { distance: 40.0 })
            .unwrap()
        };
        let hole = |y: f64| {
            Profile {
                origin: [0.0, 0.0, -6.0],
                ..on_xy(circle([20.0, y], 1.5, false), vec![])
            }
            .extrude(Extent::Distance { distance: 6.0 })
            .unwrap()
        };
        let shafts = tube(34.0).boolean(Boolean::Union, &tube(-34.0)).unwrap();
        let tool = hole(34.0).boolean(Boolean::Union, &hole(-34.0)).unwrap();
        let cut = shafts.boolean(Boolean::Difference, &tool).unwrap();
        assert!(cut.is_exact());
        // Each shaft lost a little, and is still in one piece.
        let lost = shafts.mass_properties(FINE).volume - cut.mass_properties(FINE).volume;
        assert!((25.0..45.0).contains(&lost), "{lost}");
        assert!(cut.face_count() > shafts.face_count());
    }

    #[test]
    fn a_hole_into_one_of_many_pieces_is_cut_exactly() {
        // More faces in all than the kernel is asked to cut at once, and
        // holes through the wall of two of the pieces only.
        let tube = |y: f64| {
            Profile {
                origin: [0.0; 3],
                x_axis: [0.0, 1.0, 0.0],
                y_axis: [0.0, 0.0, 1.0],
                outer: circle([y, 0.0], 6.0, false),
                holes: vec![circle([y, 0.0], 3.5, true)],
            }
            .extrude(Extent::Distance { distance: 40.0 })
            .unwrap()
        };
        let hole = |y: f64| {
            Profile {
                origin: [0.0, 0.0, -8.0],
                ..on_xy(circle([20.0, y], 1.5, false), vec![])
            }
            .extrude(Extent::Distance { distance: 6.0 })
            .unwrap()
        };
        let pieces: Vec<Body> = (0..24).map(|k| tube(20.0 * f64::from(k))).collect();
        let all = Body::gathered(&pieces).unwrap();
        assert!(all.face_count() > 120, "{}", all.face_count());
        let tool = Body::gathered(&[hole(0.0), hole(100.0)]).unwrap();
        let cut = all.boolean(Boolean::Difference, &tool).unwrap();
        assert!(cut.is_exact());
        assert!(cut.face_count() > all.face_count());
        let lost = all.mass_properties(FINE).volume - cut.mass_properties(FINE).volume;
        assert!((25.0..45.0).contains(&lost), "{lost}");
    }

    #[test]
    fn a_profile_on_a_tilted_plane_extrudes_along_its_normal() {
        // The front plane: its normal is -y.
        let profile = Profile {
            origin: [0.0, 0.0, 0.0],
            x_axis: [1.0, 0.0, 0.0],
            y_axis: [0.0, 0.0, 1.0],
            outer: rectangle(0.0, 0.0, 10.0, 20.0),
            holes: vec![],
        };
        let body = profile.extrude(Extent::Distance { distance: 4.0 }).unwrap();
        let (min, max) = body.bounding_box();
        assert!(near(min[1], -4.0) && near(max[1], 0.0), "{min:?} {max:?}");
        assert!(near(max[2], 20.0));
    }

    #[test]
    fn a_rectangle_revolves_into_a_ring() {
        // 2..5 from the y axis, 0..10 along it: a tube.
        let profile = on_xy(rectangle(2.0, 0.0, 5.0, 10.0), vec![]);
        let tube = profile.revolve([0.0, 0.0], [0.0, 1.0], 360.0).unwrap();
        let exact = PI * (25.0 - 4.0) * 10.0;
        assert!(relative_error(tube.mass_properties(FINE).volume, exact) < 0.005);
        let half = profile.revolve([0.0, 0.0], [0.0, 1.0], 180.0).unwrap();
        assert!(relative_error(half.mass_properties(FINE).volume, exact / 2.0) < 0.005);
        // The same from the other side of the axis and the other way round.
        let mirrored = on_xy(rectangle(-5.0, 0.0, -2.0, 10.0), vec![]);
        let back = mirrored.revolve([0.0, 0.0], [0.0, 1.0], -90.0).unwrap();
        assert!(relative_error(back.mass_properties(FINE).volume, exact / 4.0) < 0.005);
    }

    #[test]
    fn bad_profiles_are_refused_not_crashed() {
        let square = on_xy(rectangle(0.0, 0.0, 10.0, 10.0), vec![]);
        for extent in [
            Extent::Distance { distance: 0.0 },
            Extent::Distance { distance: f64::NAN },
            Extent::Symmetric { distance: -1.0 },
        ] {
            let e = square.extrude(extent).unwrap_err();
            assert_eq!(e.kind, ErrorKind::InvalidInput, "{extent:?}");
        }
        let e = square.revolve([5.0, 0.0], [0.0, 1.0], 360.0).unwrap_err();
        assert!(e.to_string().contains("crosses the axis"), "{e}");
        let e = square.revolve([0.0, 0.0], [0.0, 0.0], 90.0).unwrap_err();
        assert_eq!(e.kind, ErrorKind::InvalidInput);
        let e = square.revolve([0.0, 0.0], [0.0, 1.0], 400.0).unwrap_err();
        assert_eq!(e.kind, ErrorKind::InvalidInput);
        let flat = on_xy(
            vec![
                Segment::Line {
                    a: [0.0, 0.0],
                    b: [10.0, 0.0],
                },
                Segment::Line {
                    a: [10.0, 0.0],
                    b: [0.0, 0.0],
                },
            ],
            vec![],
        );
        assert!(flat.extrude(Extent::Distance { distance: 1.0 }).is_err());
        assert!(
            on_xy(vec![], vec![])
                .extrude(Extent::Distance { distance: 1.0 })
                .is_err()
        );
    }
}

#[test]
fn a_cylinder_standing_on_a_face_joins() {
    // The faces touch: the kernel cannot, the meshes can.
    let block = Primitive::Box {
        size: [20.0, 20.0, 10.0],
    }
    .build([0.0; 3])
    .unwrap();
    let boss = Primitive::Cylinder {
        radius: 3.0,
        height: 5.0,
    }
    .build([10.0, 10.0, 10.0])
    .unwrap();
    let joined = block.boolean(Boolean::Union, &boss).unwrap();
    let exact = 4000.0 + 9.0 * PI * 5.0;
    assert!(relative_error(joined.mass_properties(FINE).volume, exact) < 0.002);
    // Sunk 0.01 mm into the block, the kernel joins them exactly.
    let sunk = Primitive::Cylinder {
        radius: 3.0,
        height: 5.01,
    }
    .build([10.0, 10.0, 9.99])
    .unwrap();
    let joined = block.boolean(Boolean::Union, &sunk).unwrap();
    assert!(joined.is_exact());
    assert!(relative_error(joined.mass_properties(FINE).volume, exact) < 0.002);
}

mod fillets {
    use super::*;
    use crate::EdgeProfile;

    fn block() -> Body {
        Primitive::Box {
            size: [20.0, 20.0, 10.0],
        }
        .build([0.0; 3])
        .unwrap()
    }

    #[test]
    fn an_edge_is_rounded_and_takes_away_the_right_volume() {
        // The top front edge, along x at y = 0, z = 10.
        let body = block()
            .fillet(&[[10.0, 0.0, 10.0]], 2.0, EdgeProfile::Round, 0.5)
            .unwrap();
        assert!(body.is_exact());
        let removed = 4000.0 - body.mass_properties(0.01).volume;
        // (r² − πr²/4)·length = (4 − π)·20 ≈ 17.17 mm³.
        let expected = (4.0 - std::f64::consts::PI) * 20.0;
        assert!((removed - expected).abs() < 1.0, "{removed} vs {expected}");
    }

    #[test]
    fn a_chamfer_cuts_a_triangle_along_the_edge() {
        let body = block()
            .fillet(&[[10.0, 0.0, 10.0]], 2.0, EdgeProfile::Chamfer, 0.5)
            .unwrap();
        let removed = 4000.0 - body.mass_properties(0.01).volume;
        assert!((removed - 40.0).abs() < 1.0, "{removed}");
    }

    #[test]
    fn four_edges_round_together() {
        // The kernel refuses this loop; the cut along each edge does it.
        let points = [
            [10.0, 0.0, 10.0],
            [20.0, 10.0, 10.0],
            [10.0, 20.0, 10.0],
            [0.0, 10.0, 10.0],
        ];
        let body = block()
            .fillet(&points, 1.0, EdgeProfile::Round, 0.5)
            .unwrap();
        let removed = 4000.0 - body.mass_properties(0.01).volume;
        // Four edges of 20 mm, less what the corners share.
        let one = (1.0 - std::f64::consts::PI / 4.0) * 20.0;
        assert!(
            (removed - 4.0 * one).abs() < 1.0,
            "{removed} vs {}",
            4.0 * one
        );
    }

    #[test]
    fn opposite_edges_stay_exact() {
        let body = block()
            .fillet(
                &[[10.0, 0.0, 10.0], [10.0, 20.0, 10.0]],
                1.0,
                EdgeProfile::Round,
                0.5,
            )
            .unwrap();
        assert!(body.is_exact());
        let removed = 4000.0 - body.mass_properties(0.01).volume;
        assert!(
            (removed - 2.0 * (4.0 - std::f64::consts::PI) * 5.0).abs() < 0.5,
            "{removed}"
        );
    }

    #[test]
    fn the_rim_of_a_cylinder_is_rounded() {
        let cylinder = Primitive::Cylinder {
            radius: 5.0,
            height: 10.0,
        }
        .build([0.0; 3])
        .unwrap();
        let before = cylinder.mass_properties(0.01).volume;
        let body = cylinder
            .fillet(&[[5.0, 0.0, 10.0]], 1.0, EdgeProfile::Round, 0.5)
            .unwrap();
        let removed = before - body.mass_properties(0.01).volume;
        // Pappus: the corner's area times the path of its centroid.
        let area = 1.0 - std::f64::consts::PI / 4.0;
        // The corner's centroid sits r(10 − 3π)/(12 − 3π) in from the rim.
        let centroid =
            5.0 - (10.0 - 3.0 * std::f64::consts::PI) / (12.0 - 3.0 * std::f64::consts::PI);
        let expected = area * std::f64::consts::TAU * centroid;
        assert!((removed - expected).abs() < 0.5, "{removed} vs {expected}");
    }

    #[test]
    fn bad_input_is_refused() {
        let b = block();
        assert_eq!(
            b.fillet(&[[50.0, 50.0, 50.0]], 1.0, EdgeProfile::Round, 0.5)
                .unwrap_err()
                .kind,
            ErrorKind::InvalidInput
        );
        assert_eq!(
            b.fillet(&[[10.0, 0.0, 10.0]], -1.0, EdgeProfile::Round, 0.5)
                .unwrap_err()
                .kind,
            ErrorKind::InvalidInput
        );
        assert!(b.fillet(&[], 1.0, EdgeProfile::Round, 0.5).is_err());
    }
}

mod shells {
    use super::*;

    fn block() -> Body {
        Primitive::Box {
            size: [20.0, 20.0, 10.0],
        }
        .build([0.0; 3])
        .unwrap()
    }

    #[test]
    fn a_box_open_at_the_top_keeps_walls_of_the_thickness() {
        let body = block().shell(&[[10.0, 10.0, 10.0]], 2.0, 0.5).unwrap();
        // Cavity 16 × 16 × 8 out of 20 × 20 × 10.
        let volume = body.mass_properties(0.01).volume;
        assert!(
            (volume - (4000.0 - 16.0 * 16.0 * 8.0)).abs() < 1.0,
            "{volume}"
        );
    }

    #[test]
    fn a_closed_shell_is_a_hollow_box() {
        let body = block().shell(&[], 1.0, 0.5).unwrap();
        let volume = body.mass_properties(0.01).volume;
        assert!(
            (volume - (4000.0 - 18.0 * 18.0 * 8.0)).abs() < 1.0,
            "{volume}"
        );
    }

    #[test]
    fn a_cylinder_open_at_both_ends_is_a_tube() {
        let tube = Primitive::Cylinder {
            radius: 10.0,
            height: 20.0,
        }
        .build([0.0; 3])
        .unwrap()
        .shell(&[[0.0, 0.0, 0.0], [0.0, 0.0, 20.0]], 2.0, 0.5)
        .unwrap();
        let expected = std::f64::consts::PI * (100.0 - 64.0) * 20.0;
        let volume = tube.mass_properties(0.01).volume;
        assert!(
            (volume - expected).abs() < 0.01 * expected,
            "{volume} vs {expected}"
        );
    }

    /// A hole near the edges leaves long thin triangles on the flat faces:
    /// they turn over as the outline moves, though it still fits.
    #[test]
    fn a_block_with_a_wide_hole_is_hollowed() {
        let block = Primitive::Box {
            size: [16.0, 30.0, 20.0],
        }
        .build([0.0; 3])
        .unwrap();
        let hole = Primitive::Cylinder {
            radius: 6.5,
            height: 40.0,
        }
        .build([8.0, 15.0, -10.0])
        .unwrap();
        let part = block.boolean(Boolean::Difference, &hole).unwrap();
        let shell = part.shell(&[], 0.5, 0.5).unwrap();
        let round = |r: f64| std::f64::consts::PI * r * r;
        let expected = (16.0 * 30.0 - round(6.5)) * 20.0 - (15.0 * 29.0 - round(7.0)) * 19.0;
        let volume = shell.mass_properties(0.01).volume;
        assert!(
            (volume - expected).abs() < 0.01 * expected,
            "{volume} vs {expected}"
        );
        // Between the hole and the edge there is a millimetre and a half.
        let why = part.shell(&[], 1.0, 0.5).unwrap_err();
        assert_eq!(why.kind, crate::error::ErrorKind::WallTooThick);
    }

    #[test]
    fn a_wall_too_thick_or_no_face_is_refused() {
        assert!(block().shell(&[], 6.0, 0.5).is_err());
        assert!(block().shell(&[[50.0, 50.0, 50.0]], 1.0, 0.5).is_err());
        assert!(block().shell(&[], 0.0, 0.5).is_err());
    }

    #[test]
    fn a_mirrored_body_lands_on_the_other_side_with_its_volume() {
        let body = block().mirrored([0.0, 0.0, 0.0], [1.0, 0.0, 0.0]).unwrap();
        assert!(body.is_exact());
        let (lo, hi) = body.bounding_box();
        assert!(
            (lo[0] + 20.0).abs() < 0.2 && hi[0].abs() < 0.2,
            "{lo:?} {hi:?}"
        );
        assert!((body.mass_properties(0.01).volume - 4000.0).abs() < 1.0);
        let mesh = block()
            .shell(&[], 1.0, 0.5)
            .unwrap()
            .mirrored([0.0, 0.0, 5.0], [0.0, 0.0, 1.0])
            .unwrap();
        assert!(mesh.mass_properties(0.01).volume > 0.0);
    }
}

mod measures {
    use super::*;
    use crate::measure::{EdgeShape, Element, FaceShape, Measure, between};

    fn find(body: &Body, pick: impl Fn(&Measure) -> bool, faces: bool) -> crate::measure::Measured {
        let mesh = body.mesh(0.05);
        let count = if faces {
            mesh.faces.len()
        } else {
            mesh.edges.len()
        };
        (0..count)
            .map(|k| {
                body.measure(if faces {
                    Element::Face(k)
                } else {
                    Element::Edge(k)
                })
                .unwrap()
            })
            .find(|m| pick(&m.measure))
            .unwrap()
    }

    fn close(a: f64, b: f64) -> bool {
        (a - b).abs() <= 1e-6 * b.abs().max(1.0)
    }

    #[test]
    fn two_holes_are_measured_between_their_axes() {
        let cylinder = |x: f64| {
            Primitive::Cylinder {
                radius: 3.0,
                height: 10.0,
            }
            .build([x, 0.0, 0.0])
            .unwrap()
        };
        let side = |body: &Body| {
            find(
                body,
                |m| {
                    matches!(
                        m,
                        Measure::Face {
                            shape: FaceShape::Cylinder { .. },
                            ..
                        }
                    )
                },
                true,
            )
        };
        let (a, b) = (side(&cylinder(0.0)), side(&cylinder(25.0)));
        let gap = between(&a, &b);
        assert!(close(gap.distance, 25.0), "{}", gap.distance);
        assert_eq!(gap.angle, Some(0.0));
        assert!(gap.exact);
    }

    #[test]
    fn a_box_has_exact_edges_faces_and_gaps() {
        let body = Primitive::Box {
            size: [40.0, 30.0, 10.0],
        }
        .build([0.0; 3])
        .unwrap();
        let long = find(
            &body,
            |m| matches!(m, Measure::Edge { length, .. } if close(*length, 40.0)),
            false,
        );
        assert!(long.exact);
        assert!(matches!(
            long.measure,
            Measure::Edge {
                shape: EdgeShape::Line { .. },
                ..
            }
        ));
        let top = find(
            &body,
            |m| matches!(m, Measure::Face { shape: FaceShape::Plane { normal, .. }, .. } if normal[2] > 0.99),
            true,
        );
        let Measure::Face {
            area,
            perimeter,
            shape: FaceShape::Plane { sides, .. },
            ..
        } = &top.measure
        else {
            panic!()
        };
        assert!(close(*area, 1200.0), "{area}");
        assert!(close(*perimeter, 140.0), "{perimeter}");
        let mut sides = sides.unwrap();
        sides.sort_by(f64::total_cmp);
        assert!(close(sides[0], 30.0) && close(sides[1], 40.0));
        let bottom = find(
            &body,
            |m| matches!(m, Measure::Face { shape: FaceShape::Plane { normal, .. }, .. } if normal[2] < -0.99),
            true,
        );
        let gap = between(&top, &bottom);
        assert!(close(gap.distance, 10.0) && gap.exact, "{gap:?}");
        assert!(close(gap.angle.unwrap(), 180.0));
        let side = find(
            &body,
            |m| matches!(m, Measure::Face { shape: FaceShape::Plane { normal, .. }, .. } if normal[0] > 0.99),
            true,
        );
        assert!(close(between(&top, &side).angle.unwrap(), 90.0));
    }

    #[test]
    fn a_cylinder_has_its_radius_axis_and_round_edges() {
        let body = Primitive::Cylinder {
            radius: 5.0,
            height: 12.0,
        }
        .build([0.0; 3])
        .unwrap();
        let side = find(
            &body,
            |m| {
                matches!(
                    m,
                    Measure::Face {
                        shape: FaceShape::Cylinder { .. },
                        ..
                    }
                )
            },
            true,
        );
        let Measure::Face {
            shape:
                FaceShape::Cylinder {
                    radius,
                    height,
                    axis,
                    ..
                },
            area,
            ..
        } = &side.measure
        else {
            panic!()
        };
        assert!(close(*radius, 5.0), "{radius}");
        assert!(close(*height, 12.0), "{height}");
        assert!(axis[2].abs() > 1.0 - 1e-9);
        // The side may be split into several faces: a whole number of them.
        let parts = 2.0 * std::f64::consts::PI * 5.0 * 12.0 / area;
        assert!((parts - parts.round()).abs() < 2e-3, "{area}");
        let rim = find(
            &body,
            |m| {
                matches!(
                    m,
                    Measure::Edge {
                        shape: EdgeShape::Circle { .. },
                        ..
                    }
                )
            },
            false,
        );
        let Measure::Edge {
            length,
            shape: EdgeShape::Circle {
                radius, degrees, ..
            },
            ..
        } = &rim.measure
        else {
            panic!()
        };
        assert!(close(*radius, 5.0));
        // The rim may be split into arcs: each is R × its angle.
        assert!(
            close(*length, 5.0 * degrees.to_radians()),
            "{length} {degrees}"
        );
        assert!(
            [90.0, 180.0, 360.0]
                .iter()
                .any(|d| (degrees - d).abs() < 1e-6),
            "{degrees}"
        );
        let top = find(
            &body,
            |m| matches!(m, Measure::Face { shape: FaceShape::Plane { normal, .. }, .. } if normal[2] > 0.99),
            true,
        );
        let Measure::Face { area, .. } = &top.measure else {
            panic!()
        };
        assert!(close(*area, 25.0 * std::f64::consts::PI), "{area}");
    }

    #[test]
    fn a_short_round_wall_is_a_cylinder_and_no_sphere() {
        // Both rims of a short hole lie on one sphere.
        let pin = Primitive::Cylinder {
            radius: 3.4,
            height: 8.0,
        }
        .build([0.0; 3])
        .unwrap();
        let wall = find(
            &pin,
            |m| {
                !matches!(
                    m,
                    Measure::Face {
                        shape: FaceShape::Plane { .. },
                        ..
                    }
                )
            },
            true,
        );
        let Measure::Face {
            shape: FaceShape::Cylinder { radius, height, .. },
            ..
        } = &wall.measure
        else {
            panic!("{wall:?}")
        };
        assert!(
            close(*radius, 3.4) && close(*height, 8.0),
            "{radius} {height}"
        );
    }

    #[test]
    fn a_small_round_wall_of_a_long_body_has_its_true_area() {
        let rod = Primitive::Cylinder {
            radius: 3.4,
            height: 600.0,
        }
        .build([0.0; 3])
        .unwrap();
        let wall = find(
            &rod,
            |m| {
                matches!(
                    m,
                    Measure::Face {
                        shape: FaceShape::Cylinder { .. },
                        ..
                    }
                )
            },
            true,
        );
        let Measure::Face { area, .. } = &wall.measure else {
            panic!("{wall:?}")
        };
        let true_area = 2.0 * std::f64::consts::PI * 3.4 * 600.0;
        assert!((area / true_area - 1.0).abs() < 0.01, "{area} {true_area}");
    }

    #[test]
    fn a_sphere_and_a_vertex() {
        let ball = Primitive::Sphere { radius: 7.0 }
            .build([1.0, 2.0, 3.0])
            .unwrap();
        let face = ball.measure(Element::Face(0)).unwrap();
        let Measure::Face {
            shape: FaceShape::Sphere { radius, centre },
            ..
        } = &face.measure
        else {
            panic!("{face:?}")
        };
        assert!(
            close(*radius, 7.0) && close(centre[2], 3.0),
            "{radius} {centre:?}"
        );
        let block = Primitive::Box {
            size: [1.0, 2.0, 3.0],
        }
        .build([0.0; 3])
        .unwrap();
        let Measure::Vertex { at } = block.measure(Element::Vertex(0)).unwrap().measure else {
            panic!()
        };
        assert!([0.0, 1.0].contains(&at[0]) && [0.0, 2.0].contains(&at[1]));
        assert!(block.measure(Element::Edge(99)).is_err());
    }
}

mod push_pull {
    use super::*;

    fn volume(body: &Body) -> f64 {
        body.mass_properties(0.05).volume
    }

    #[test]
    fn a_face_is_pulled_out_and_pushed_in() {
        let body = Primitive::Box {
            size: [40.0, 30.0, 10.0],
        }
        .build([0.0; 3])
        .unwrap();
        let top = [20.0, 15.0, 10.0];
        let pulled = body.push_pull(top, 5.0, 0.5).unwrap();
        assert!((volume(&pulled) - 40.0 * 30.0 * 15.0).abs() < 1.0);
        let pushed = body.push_pull(top, -4.0, 0.5).unwrap();
        assert!((volume(&pushed) - 40.0 * 30.0 * 6.0).abs() < 1.0);
        // Pushed through, or not at a flat face: refused.
        assert!(body.push_pull([60.0, 0.0, 0.0], 5.0, 0.5).is_err());
        let round = Primitive::Cylinder {
            radius: 5.0,
            height: 10.0,
        }
        .build([0.0; 3])
        .unwrap();
        assert!(round.push_pull([5.0, 0.0, 5.0], 1.0, 0.5).is_err());
    }
}

mod holes {
    use super::*;
    use crate::{Head, Hole};
    use std::f64::consts::PI;

    fn plate() -> Body {
        Primitive::Box {
            size: [40.0, 30.0, 10.0],
        }
        .build([0.0; 3])
        .unwrap()
    }

    fn volume(body: &Body) -> f64 {
        body.mass_properties(0.01).volume
    }

    fn hole(diameter: f64) -> Hole {
        Hole {
            diameter,
            depth: None,
            flat: false,
            head: None,
        }
    }

    #[test]
    fn through_blind_and_headed_holes_take_their_volume() {
        let solid = 40.0 * 30.0 * 10.0;
        let top = [20.0, 15.0, 10.0];
        let r: f64 = 3.0;
        let cylinder = |h: f64| PI * r * r * h;
        // A polygonal mesh of a round hole is a little off: 1 %.
        let near = |a: f64, b: f64| (a - b).abs() < 0.01 * (solid - b).abs().max(1.0) + 0.5;

        let through = plate().hole(top, &hole(6.0), 0.5).unwrap();
        assert!(through.is_exact());
        assert!(
            near(volume(&through), solid - cylinder(10.0)),
            "{}",
            volume(&through)
        );

        let blind = Hole {
            depth: Some(5.0),
            ..hole(6.0)
        };
        let tip = r / (crate::hole::DRILL_POINT.to_radians() / 2.0).tan();
        let drilled = plate().hole(top, &blind, 0.5).unwrap();
        let expected = solid - cylinder(5.0) - PI * r * r * tip / 3.0;
        assert!(near(volume(&drilled), expected), "{}", volume(&drilled));

        let flat = plate()
            .hole(
                top,
                &Hole {
                    flat: true,
                    ..blind
                },
                0.5,
            )
            .unwrap();
        assert!(
            near(volume(&flat), solid - cylinder(5.0)),
            "{}",
            volume(&flat)
        );

        let counterbored = plate()
            .hole(
                top,
                &Hole {
                    head: Some(Head::Counterbore {
                        diameter: 11.0,
                        depth: 4.0,
                    }),
                    ..hole(6.0)
                },
                0.5,
            )
            .unwrap();
        let expected = solid - PI * 5.5 * 5.5 * 4.0 - cylinder(6.0);
        assert!(
            near(volume(&counterbored), expected),
            "{}",
            volume(&counterbored)
        );

        // 90° countersink from 12 to 6 mm: a frustum 3 mm deep.
        let sunk = plate()
            .hole(
                top,
                &Hole {
                    head: Some(Head::Countersink {
                        diameter: 12.0,
                        angle: 90.0,
                    }),
                    ..hole(6.0)
                },
                0.5,
            )
            .unwrap();
        let frustum = PI * 3.0 / 3.0 * (36.0 + 6.0 * 3.0 + 9.0);
        let expected = solid - frustum - cylinder(7.0);
        assert!(near(volume(&sunk), expected), "{}", volume(&sunk));
    }

    #[test]
    fn a_hole_in_a_side_face_goes_square_to_it() {
        let side = [40.0, 15.0, 5.0];
        let body = plate().hole(side, &hole(4.0), 0.5).unwrap();
        let expected = 40.0 * 30.0 * 10.0 - PI * 4.0 * 40.0;
        assert!((volume(&body) - expected).abs() < 6.0, "{}", volume(&body));
    }

    #[test]
    fn wrong_holes_are_refused() {
        let top = [20.0, 15.0, 10.0];
        assert!(plate().hole(top, &hole(0.0), 0.5).is_err());
        let narrow_head = Hole {
            head: Some(Head::Counterbore {
                diameter: 5.0,
                depth: 2.0,
            }),
            ..hole(6.0)
        };
        assert!(plate().hole(top, &narrow_head, 0.5).is_err());
        let cylinder = Primitive::Cylinder {
            radius: 5.0,
            height: 10.0,
        }
        .build([0.0; 3])
        .unwrap();
        assert!(cylinder.hole([5.0, 0.0, 5.0], &hole(2.0), 0.5).is_err());
    }
}

mod lofts {
    use super::*;
    use crate::profile::Segment;
    use std::f64::consts::{PI, TAU};

    fn square(origin: [f64; 3], x: [f64; 3], y: [f64; 3], half: f64) -> Profile {
        let c = [[-half, -half], [half, -half], [half, half], [-half, half]];
        Profile {
            origin,
            x_axis: x,
            y_axis: y,
            outer: (0..4)
                .map(|i| Segment::Line {
                    a: c[i],
                    b: c[(i + 1) % 4],
                })
                .collect(),
            holes: vec![],
        }
    }

    fn circle(origin: [f64; 3], radius: f64) -> Profile {
        Profile {
            origin,
            x_axis: [1.0, 0.0, 0.0],
            y_axis: [0.0, 1.0, 0.0],
            outer: vec![Segment::Arc {
                center: [0.0, 0.0],
                radius,
                start: 0.0,
                sweep: TAU,
            }],
            holes: vec![],
        }
    }

    const X: [f64; 3] = [1.0, 0.0, 0.0];
    const Y: [f64; 3] = [0.0, 1.0, 0.0];

    fn volume(body: &Body) -> f64 {
        body.mass_properties(0.05).volume
    }

    #[test]
    fn a_loft_joins_profiles_in_order() {
        let a = square([0.0; 3], X, Y, 10.0);
        let b = square([0.0, 0.0, 30.0], X, Y, 10.0);
        let prism = Profile::loft(&[a.clone(), b]).unwrap();
        assert!(
            (volume(&prism) - 12_000.0).abs() < 1.0,
            "{}",
            volume(&prism)
        );
        // Square to circle: between the two by Simpson's rule, about.
        let round = Profile::loft(&[a, circle([0.0, 0.0, 30.0], 10.0)]).unwrap();
        let (s, c) = (400.0, PI * 100.0);
        let estimate = 30.0 / 6.0 * (s + c + 4.0 * (s + c) / 2.0);
        assert!(
            (volume(&round) - estimate).abs() < 0.05 * estimate,
            "{}",
            volume(&round)
        );
        assert!(Profile::loft(&[circle([0.0; 3], 5.0)]).is_err());
    }

    #[test]
    fn a_sweep_keeps_the_holes_and_goes_round_a_closed_path() {
        let square = |half: f64, cw: bool| {
            let mut p = [[-half, -half], [half, -half], [half, half], [-half, half]];
            if cw {
                p.reverse();
            }
            (0..4)
                .map(|i| crate::profile::Segment::Line {
                    a: p[i],
                    b: p[(i + 1) % 4],
                })
                .collect::<Vec<_>>()
        };
        let mut section = Profile {
            origin: [0.0; 3],
            x_axis: [1.0, 0.0, 0.0],
            y_axis: [0.0, 1.0, 0.0],
            outer: square(5.0, false),
            holes: vec![square(2.0, true)],
        };
        let straight = section.sweep(&[[0.0; 3], [0.0, 0.0, 50.0]]).unwrap();
        let volume = straight.mass_properties(0.01).volume;
        assert!((volume - (100.0 - 16.0) * 50.0).abs() < 5.0, "{volume}");

        // A square frame: the profile stands across the first side.
        section.y_axis = [0.0, 0.0, 1.0];
        section.x_axis = [1.0, 0.0, 0.0];
        let side = 100.0;
        let path = [
            [0.0, 0.0, 0.0],
            [0.0, side, 0.0],
            [side, side, 0.0],
            [side, 0.0, 0.0],
            [0.0, 0.0, 0.0],
        ];
        let frame = section.sweep(&path).unwrap();
        let volume = frame.mass_properties(0.01).volume;
        assert!(
            (volume - 84.0 * 4.0 * side).abs() / volume < 0.01,
            "{volume}"
        );
        section.holes.clear();
        let solid = section.sweep(&path).unwrap();
        let volume = solid.mass_properties(0.01).volume;
        assert!(
            (volume - 100.0 * 4.0 * side).abs() / volume < 0.01,
            "{volume}"
        );
    }

    #[test]
    fn a_sweep_follows_a_path_with_mitred_corners() {
        let section = square([0.0; 3], X, Y, 5.0);
        let straight = section.sweep(&[[0.0; 3], [0.0, 0.0, 50.0]]).unwrap();
        assert!(
            (volume(&straight) - 5_000.0).abs() < 1.0,
            "{}",
            volume(&straight)
        );
        // An L: 40 up, then 40 along X; a mitred square keeps area × length.
        let bent = section
            .sweep(&[[0.0; 3], [0.0, 0.0, 40.0], [40.0, 0.0, 40.0]])
            .unwrap();
        assert!((volume(&bent) - 8_000.0).abs() < 2.0, "{}", volume(&bent));
        // Along its own plane: refused.
        assert!(section.sweep(&[[0.0; 3], [30.0, 0.0, 0.0]]).is_err());
    }
}

mod splits {
    use super::*;

    fn cube() -> Body {
        Primitive::Box {
            size: [20.0, 20.0, 20.0],
        }
        .build([0.0; 3])
        .unwrap_or_else(|e| panic!("{e:?}"))
    }

    fn volume(b: &Body) -> f64 {
        b.mass_properties(0.05).volume
    }

    #[test]
    fn a_plane_splits_a_body_in_two() {
        let (above, below) = cube()
            .split([0.0, 0.0, 5.0], [0.0, 0.0, 1.0])
            .unwrap_or_else(|e| panic!("{e:?}"));
        assert!((volume(&above) - 6000.0).abs() < 1.0, "{}", volume(&above));
        assert!((volume(&below) - 2000.0).abs() < 1.0, "{}", volume(&below));
        // A slanted plane through the middle halves it.
        let (a, b) = cube()
            .split([10.0, 10.0, 10.0], [1.0, 1.0, 0.0])
            .unwrap_or_else(|e| panic!("{e:?}"));
        assert!((volume(&a) - 4000.0).abs() < 1.0 && (volume(&b) - 4000.0).abs() < 1.0);
        assert!(cube().split([0.0, 0.0, 50.0], [0.0, 0.0, 1.0]).is_err());
        assert!(cube().split([0.0; 3], [0.0; 3]).is_err());
    }

    #[test]
    fn a_body_is_scaled_about_a_point() {
        let big = cube()
            .scaled([0.0; 3], 2.0)
            .unwrap_or_else(|e| panic!("{e:?}"));
        assert!((volume(&big) - 64_000.0).abs() < 1.0);
        let (min, _) = cube()
            .scaled([10.0, 10.0, 10.0], 0.5)
            .unwrap_or_else(|e| panic!("{e:?}"))
            .bounding_box();
        assert!((min[0] - 5.0).abs() < 0.2, "{min:?}");
        assert!(cube().scaled([0.0; 3], 0.0).is_err());
    }
}

mod face_tools {
    use std::f64::consts::PI;

    use super::*;
    use crate::hole::Hole;

    fn ok<T>(r: std::result::Result<T, crate::CoreError>) -> T {
        r.unwrap_or_else(|e| panic!("{e:?}"))
    }

    fn volume(b: &Body) -> f64 {
        b.mass_properties(0.02).volume
    }

    fn plate() -> Body {
        ok(Primitive::Box {
            size: [40.0, 40.0, 10.0],
        }
        .build([0.0; 3]))
    }

    fn holed() -> Body {
        let hole = Hole {
            diameter: 10.0,
            depth: None,
            flat: false,
            head: None,
        };
        ok(plate().hole([20.0, 20.0, 10.0], &hole, 0.5))
    }

    #[test]
    fn flat_faces_move_and_a_hole_grows_or_shrinks() {
        // Two opposite flat faces out by 5 mm.
        let grown = ok(plate().offset_faces(&[[40.0, 20.0, 5.0], [0.0, 20.0, 5.0]], 5.0, 0.5));
        let want = 50.0 * 40.0 * 10.0;
        assert!((volume(&grown) - want).abs() < 1.0, "{}", volume(&grown));
        let base = 16_000.0 - PI * 25.0 * 10.0;
        assert!(
            (volume(&holed()) - base).abs() < 2.0,
            "{}",
            volume(&holed())
        );
        // The hole's wall 1 mm out (into the hole): radius 4.
        let shrunk = ok(holed().offset_faces(&[[25.0, 20.0, 5.0]], 1.0, 0.5));
        let want = 16_000.0 - PI * 16.0 * 10.0;
        assert!((volume(&shrunk) - want).abs() < 2.0, "{}", volume(&shrunk));
        // 2 mm into the plate: radius 7.
        let wider = ok(holed().offset_faces(&[[25.0, 20.0, 5.0]], -2.0, 0.5));
        let want = 16_000.0 - PI * 49.0 * 10.0;
        assert!((volume(&wider) - want).abs() < 2.0, "{}", volume(&wider));
        // A boss: a cylinder 2 mm fatter.
        let boss = ok(Primitive::Cylinder {
            radius: 5.0,
            height: 10.0,
        }
        .build([0.0; 3]));
        let fat = ok(boss.offset_faces(&[[5.0, 0.0, 5.0]], 2.0, 0.5));
        assert!(
            (volume(&fat) - PI * 49.0 * 10.0).abs() < 2.0,
            "{}",
            volume(&fat)
        );
        assert!(
            holed()
                .offset_faces(&[[25.0, 20.0, 5.0]], 6.0, 0.5)
                .is_err()
        );
    }

    /// The holes of a mesh are filled one by one and cut again together.
    #[test]
    fn several_holes_of_a_mesh_grow_at_once() {
        let hole = Hole {
            diameter: 6.0,
            depth: None,
            flat: false,
            head: None,
        };
        let two = ok(ok(plate().hole([10.0, 20.0, 10.0], &hole, 0.5)).hole(
            [30.0, 20.0, 10.0],
            &hole,
            0.5,
        ));
        let mesh = ok(two.meshed_beside(&two));
        assert!(!mesh.is_exact());
        let grown = ok(mesh.offset_faces(&[[13.0, 20.0, 5.0], [33.0, 20.0, 5.0]], -1.0, 0.5));
        let want = 16_000.0 - 2.0 * PI * 16.0 * 10.0;
        assert!((volume(&grown) - want).abs() < 8.0, "{}", volume(&grown));
    }

    /// Meshes that do not touch are put together without a boolean.
    #[test]
    fn a_mesh_takes_a_body_apart_from_it() {
        let mesh = ok(plate().meshed_beside(&plate()));
        let far = plate().translated([100.0, 0.0, 0.0]);
        let both = ok(mesh.boolean(Boolean::Union, &far));
        assert_eq!(both.face_count(), 12);
        assert!((volume(&both) - 32_000.0).abs() < 1.0, "{}", volume(&both));
        // And the result still combines.
        let cut = ok(both.boolean(Boolean::Difference, &far));
        assert!((volume(&cut) - 16_000.0).abs() < 1.0, "{}", volume(&cut));
        let same = ok(mesh.boolean(Boolean::Difference, &far));
        assert!((volume(&same) - 16_000.0).abs() < 1.0);
        // One that touches is merged: the wall between them goes.
        let beside = plate().translated([40.0, 0.0, 0.0]);
        let joined = ok(mesh.boolean(Boolean::Union, &beside));
        assert!(joined.face_count() < 12, "{}", joined.face_count());
    }

    #[test]
    fn a_hole_is_deleted() {
        let filled = ok(holed().delete_faces(&[[25.0, 20.0, 5.0]], 0.5));
        assert!(
            (volume(&filled) - 16_000.0).abs() < 2.0,
            "{}",
            volume(&filled)
        );
        // A face whose neighbours never meet cannot be taken away.
        assert!(plate().delete_faces(&[[20.0, 20.0, 10.0]], 0.5).is_err());
    }

    #[test]
    fn a_chamfer_is_taken_away_and_the_edge_comes_back() {
        let cube = ok(Primitive::Box {
            size: [20.0, 20.0, 20.0],
        }
        .build([0.0; 3]));
        let cut = ok(cube.fillet(
            &[[10.0, 0.0, 20.0]],
            3.0,
            crate::fillet::EdgeProfile::Chamfer,
            0.5,
        ));
        assert!(volume(&cut) < 7950.0);
        let back = ok(cut.delete_faces(&[[10.0, 1.5, 18.5]], 0.5));
        assert!((volume(&back) - 8000.0).abs() < 0.5, "{}", volume(&back));
    }

    #[test]
    fn a_side_face_is_drafted() {
        let block = ok(Primitive::Box {
            size: [20.0, 20.0, 10.0],
        }
        .build([0.0; 3]));
        // The +x side tilted 10° in towards the top: a wedge goes.
        let drafted = ok(block.draft(&[[20.0, 10.0, 5.0]], 10.0, [0.0, 0.0, 1.0], false, 0.5));
        let wedge = 0.5 * 10.0 * (10.0 * 10f64.to_radians().tan()) * 20.0;
        assert!(
            (volume(&drafted) - (4000.0 - wedge)).abs() < 1.0,
            "{} {}",
            volume(&drafted),
            4000.0 - wedge
        );
        // The top cannot be drafted along z, nor by 60°.
        assert!(
            block
                .draft(&[[10.0, 10.0, 10.0]], 10.0, [0.0, 0.0, 1.0], false, 0.5)
                .is_err()
        );
        assert!(
            block
                .draft(&[[20.0, 10.0, 5.0]], 60.0, [0.0, 0.0, 1.0], false, 0.5)
                .is_err()
        );
        // Outwards: the same wedge is added.
        let out = ok(block.draft(&[[20.0, 10.0, 5.0]], -10.0, [0.0, 0.0, 1.0], false, 0.5));
        assert!(
            (volume(&out) - (4000.0 + wedge)).abs() < 1.0,
            "{}",
            volume(&out)
        );
        // From the top hinge the wedge is at the bottom, the same size.
        let up = ok(block.draft(&[[20.0, 10.0, 5.0]], 10.0, [0.0, 0.0, 1.0], true, 0.5));
        assert!(
            (volume(&up) - (4000.0 - wedge)).abs() < 1.0,
            "{}",
            volume(&up)
        );
    }
}

mod roundings_that_do_not_fit {
    use super::*;
    use crate::fillet::EdgeProfile;

    fn built(p: Primitive) -> Body {
        p.build([0.0; 3]).unwrap_or_else(|e| panic!("{e:?}"))
    }

    fn refused(body: &Body, points: &[[f64; 3]], radius: f64, profile: EdgeProfile) -> bool {
        matches!(
            body.fillet(points, radius, profile, 0.1),
            Err(e) if e.detail.contains("at most")
        )
    }

    #[test]
    fn wider_than_the_face_is_refused() {
        let cube = built(Primitive::Box {
            size: [40.0, 40.0, 40.0],
        });
        let front = [20.0, 0.0, 40.0];
        for profile in [EdgeProfile::Round, EdgeProfile::Chamfer] {
            assert!(refused(&cube, &[front], 57.0, profile));
            assert!(cube.fillet(&[front], 15.0, profile, 0.1).is_ok());
        }
        // Two edges across a face share its width.
        let back = [20.0, 40.0, 40.0];
        assert!(refused(&cube, &[front, back], 25.0, EdgeProfile::Round));
        assert!(
            cube.fillet(&[front, back], 15.0, EdgeProfile::Round, 0.1)
                .is_ok()
        );
    }

    #[test]
    fn the_rim_of_a_disc_stops_at_its_radius() {
        let disc = built(Primitive::Cylinder {
            radius: 5.0,
            height: 30.0,
        });
        assert!(refused(&disc, &[[5.0, 0.0, 30.0]], 8.0, EdgeProfile::Round));
    }
}

#[test]
fn bodies_joined_where_they_touch_leave_no_seam() {
    let cube = |at| {
        Primitive::Box {
            size: [10.0, 10.0, 10.0],
        }
        .build(at)
        .unwrap()
    };
    let one = cube([0.0; 3])
        .boolean(Boolean::Union, &cube([10.0, 0.0, 0.0]))
        .unwrap();
    let mesh = one.mesh(DISPLAY_TOLERANCE);
    // Six faces and twelve edges to pick, not two of each on every side.
    assert_eq!(mesh.face_roots().count(), 6);
    let edges: std::collections::BTreeSet<usize> = (0..mesh.edges.len())
        .filter_map(|k| mesh.edge_root(k))
        .collect();
    assert_eq!(edges.len(), 12);
}

#[test]
fn collars_on_a_shaft_stay_exact() {
    let shaft = crate::Primitive::Cylinder {
        radius: 6.0,
        height: 100.0,
    }
    .build([0.0, 0.0, 0.0])
    .unwrap();
    let lobe = |z: f64, turn: f64| {
        crate::Primitive::Box {
            size: [20.0, 24.0, 5.0],
        }
        .build([0.0, 0.0, 0.0])
        .unwrap()
        .translated([-9.0, -12.0, z])
        .rotated([0.0, 0.0, 0.0], [0.0, 0.0, 1.0], turn)
        .unwrap()
    };
    let lobes: Vec<Body> = (0..6)
        .map(|i| lobe(10.0 + 14.0 * f64::from(i), 37.0 * f64::from(i)))
        .collect();
    let body = shaft.with_collars(&lobes).unwrap().unwrap();
    assert!(body.is_exact());
    let want = std::f64::consts::PI * 36.0 * 100.0
        + 6.0 * 5.0 * (20.0 * 24.0 - std::f64::consts::PI * 36.0);
    let volume = body.mass_properties(0.01).volume;
    assert!(
        (volume - want).abs() < want * 0.01,
        "{volume} against {want}"
    );
    // A prism that does not go round the shaft is left to the kernel.
    let aside = crate::Primitive::Box { size: [4.0; 3] }
        .build([0.0, 0.0, 0.0])
        .unwrap()
        .translated([20.0, 0.0, 10.0]);
    assert!(shaft.with_collars(&[aside]).is_none());
}

#[test]
fn a_collar_with_holes_stays_exact() {
    let cylinder = |radius: f64, height: f64, at: [f64; 3]| {
        crate::Primitive::Cylinder { radius, height }
            .build(at)
            .unwrap()
    };
    let shaft = cylinder(6.0, 40.0, [0.0, 0.0, 0.0]);
    let flange = cylinder(15.0, 4.0, [0.0, 0.0, 10.0])
        .boolean(Boolean::Difference, &cylinder(2.0, 10.0, [10.0, 0.0, 7.0]))
        .unwrap();
    let body = shaft.with_collars(&[flange]).unwrap().unwrap();
    assert!(body.is_exact());
    let want = std::f64::consts::PI * (36.0 * 40.0 + 4.0 * (225.0 - 36.0 - 4.0));
    let volume = body.mass_properties(0.01).volume;
    assert!(
        (volume - want).abs() < want * 0.01,
        "{volume} against {want}"
    );
}

/// A short wide bore flush with both faces of a wall, as a seal seat in a
/// cover, stays exact.
#[test]
#[allow(clippy::unwrap_used)]
fn a_bore_flush_with_both_faces_of_a_wall_stays_exact() {
    use crate::{Boolean, Primitive};
    let outer = Primitive::Box {
        size: [42.0, 218.0, 510.0],
    }
    .build([-56.0, -96.0, -55.0])
    .unwrap();
    let cavity = Primitive::Box {
        size: [50.0, 180.0, 498.0],
    }
    .build([-50.0, -74.0, -49.0])
    .unwrap();
    let cover = outer.boolean(Boolean::Difference, &cavity).unwrap();
    for radius in [34.0, 20.0] {
        let pin = Primitive::Cylinder {
            radius,
            height: 6.0,
        }
        .build([0.0; 3])
        .unwrap()
        .rotated([0.0; 3], [0.0, 1.0, 0.0], 90.0)
        .unwrap()
        .translated([-56.0, 0.0, 0.0]);
        let bored = cover.boolean(Boolean::Difference, &pin).unwrap();
        assert!(bored.is_exact(), "{radius}");
        let gone = cover.mass_properties(0.01).volume - bored.mass_properties(0.01).volume;
        let meant = std::f64::consts::PI * radius * radius * 6.0;
        assert!((gone / meant - 1.0).abs() < 1e-3, "{gone} for {meant}");
    }
}

/// Several pins of one sketch, flush with a face, join and drill exactly:
/// lugs round the mouth of a cover and the holes through them.
#[test]
#[allow(clippy::unwrap_used)]
fn flush_pins_of_one_sketch_stay_exact() {
    use crate::{Boolean, Primitive};
    let outer = Primitive::Box {
        size: [42.0, 218.0, 510.0],
    }
    .build([-56.0, -96.0, -55.0])
    .unwrap();
    let cavity = Primitive::Box {
        size: [50.0, 180.0, 498.0],
    }
    .build([-50.0, -74.0, -49.0])
    .unwrap();
    let cover = outer.boolean(Boolean::Difference, &cavity).unwrap();
    let lug = |y: f64, z: f64| {
        Primitive::Cylinder {
            radius: 9.0,
            height: 8.0,
        }
        .build([0.0; 3])
        .unwrap()
        .rotated([0.0; 3], [0.0, 1.0, 0.0], 90.0)
        .unwrap()
        .translated([-22.0, y, z])
    };
    for (operation, other) in [
        (Boolean::Union, (-100.0, 80.0)),
        (Boolean::Difference, (126.0, 200.0)),
    ] {
        let pins = lug(126.0, 80.0)
            .boolean(Boolean::Union, &lug(other.0, other.1))
            .unwrap();
        let out = cover.boolean(operation, &pins).unwrap();
        assert!(out.is_exact(), "{operation:?}");
    }
}

/// A plate 14 thick of six sides, and five lugs of its own thickness over
/// its edges: the kernel gave up on the fourth, and the plate was a mesh.
#[test]
fn lugs_flush_with_both_faces_of_a_plate_stay_exact() {
    use crate::profile::{Extent, Profile, Segment};
    let profile = |outer: Vec<Segment>| Profile {
        origin: [0.0; 3],
        x_axis: [0.0, 1.0, 0.0],
        y_axis: [0.0, 0.0, 1.0],
        outer,
        holes: Vec::new(),
    };
    let corners = [
        [-96.0, 220.0],
        [122.0, 220.0],
        [122.0, 385.0],
        [78.0, 455.0],
        [-78.0, 455.0],
        [-96.0, 400.0],
    ];
    let sides = (0..6).map(|i| Segment::Line {
        a: corners[i],
        b: corners[(i + 1) % 6],
    });
    let thick = Extent::Distance { distance: 14.0 };
    let mut plate = profile(sides.collect()).extrude(thick).unwrap();
    let before = plate.mass_properties(1e-3).volume;
    let mut added = 0.0;
    for centre in [
        [-102.0, 250.0],
        [-102.0, 380.0],
        [128.0, 250.0],
        [128.0, 370.0],
        [0.0, 461.0],
    ] {
        let lug = profile(vec![Segment::Arc {
            center: centre,
            radius: 9.0,
            start: 0.0,
            sweep: std::f64::consts::TAU,
        }]);
        let lug = lug.extrude(thick).unwrap();
        plate = plate.boolean(Boolean::Union, &lug).unwrap();
        assert!(plate.is_exact(), "{centre:?}");
        // The part of a circle of 9 beyond a line 6 from its middle.
        let half = (6.0f64 / 9.0).acos();
        added += 14.0 * (std::f64::consts::PI * 81.0 - 81.0 * half + 6.0 * 9.0 * half.sin());
    }
    let volume = plate.mass_properties(1e-3).volume;
    assert!(
        (volume - before - added).abs() < 10.0,
        "{}",
        volume - before - added
    );
    let (low, high) = plate.bounding_box();
    assert!(
        low[0].abs() < 2.0 && (high[0] - 14.0).abs() < 2.0,
        "{low:?} {high:?}"
    );
    // A hole in a lug is drilled as in any plate.
    let hole = Primitive::Cylinder {
        radius: 2.5,
        height: 30.0,
    }
    .build([0.0; 3])
    .unwrap()
    .rotated([0.0; 3], [0.0, 1.0, 0.0], 90.0)
    .unwrap()
    .translated([-5.0, 128.0, 370.0]);
    let drilled = plate.boolean(Boolean::Difference, &hole).unwrap();
    assert!(drilled.is_exact());
    let gone = volume - drilled.mass_properties(1e-3).volume;
    let meant = 14.0 * std::f64::consts::PI * 2.5 * 2.5;
    assert!((gone - meant).abs() < 1.0, "{gone} {meant}");
    // A window as deep as the plate, and a round hole in one step with it.
    let c = [[-42.0, 336.0], [42.0, 336.0], [42.0, 420.0], [-42.0, 420.0]];
    let window = profile(
        (0..4)
            .map(|i| Segment::Line {
                a: c[i],
                b: c[(i + 1) % 4],
            })
            .collect(),
    );
    let window = window.extrude(thick).unwrap();
    let round = profile(vec![Segment::Arc {
        center: [-102.0, 250.0],
        radius: 2.5,
        start: 0.0,
        sweep: std::f64::consts::TAU,
    }]);
    let tool = round.extrude(thick).unwrap();
    let tool = tool.boolean(Boolean::Union, &window).unwrap();
    let pierced = drilled.boolean(Boolean::Difference, &tool).unwrap();
    assert!(pierced.is_exact());
    let gone = drilled.mass_properties(1e-3).volume - pierced.mass_properties(1e-3).volume;
    let meant = meant + 14.0 * 84.0 * 84.0;
    assert!((gone - meant).abs() < 1.0, "{gone} {meant}");
}

/// A counterbore starts flush with the face and goes round the centre of a
/// hole in it: the kernel took seconds over each and left a mesh.
#[test]
fn counterbores_and_blind_holes_are_sunk_exactly() {
    let block = Primitive::Box {
        size: [60.0, 40.0, 14.0],
    }
    .build([0.0; 3])
    .unwrap();
    let pin = |radius: f64, height: f64, at: [f64; 3]| {
        Primitive::Cylinder { radius, height }.build(at).unwrap()
    };
    let cut = |body: &Body, tool: &Body| {
        let made = body.boolean(Boolean::Difference, tool).unwrap();
        assert!(made.is_exact());
        made
    };
    let volume = |b: &Body| b.mass_properties(1e-3).volume;
    let (min, max) = block.bounding_box();
    let middle = [0, 1].map(|i| (min[i] + max[i]) / 2.0);
    let bottom = block.mass_properties(1e-3).min[2];
    let top = bottom + 14.0;
    let at = |dx: f64, z: f64| [middle[0] + dx, middle[1], z];
    let round = |r: f64, h: f64| std::f64::consts::PI * r * r * h;

    let holed = cut(&block, &pin(3.3, 20.0, at(-15.0, bottom - 3.0)));
    // Flush with the top, and once more from above it.
    for start in [0.0, 2.0] {
        let bored = cut(&holed, &pin(5.5, 6.5 + start, at(-15.0, top - 6.5)));
        let gone = volume(&holed) - volume(&bored);
        let meant = round(5.5, 6.5) - round(3.3, 6.5);
        assert!((gone - meant).abs() < 1.0, "{gone} {meant}");
        // A blind hole beside it, then a wide recess that takes in both.
        let blind = cut(&bored, &pin(2.5, 9.0, at(12.0, top - 9.0)));
        let gone = volume(&bored) - volume(&blind);
        assert!((gone - round(2.5, 9.0)).abs() < 1.0, "{gone}");
        let recess = cut(&blind, &pin(4.0, 2.0, at(12.0, top - 2.0)));
        let gone = volume(&blind) - volume(&recess);
        let meant = round(4.0, 2.0) - round(2.5, 2.0);
        assert!((gone - meant).abs() < 1.0, "{gone} {meant}");
    }
    // Across a hole that is there, it is not a pocket of its own.
    let across = pin(3.0, 40.0, [0.0; 3])
        .rotated([0.0; 3], [1.0, 0.0, 0.0], -90.0)
        .unwrap();
    let across = across.translated([middle[0], min[1], bottom + 7.0]);
    let drilled = block.boolean(Boolean::Difference, &across).unwrap();
    let sunk = drilled
        .boolean(Boolean::Difference, &pin(2.0, 12.0, at(0.0, top - 12.0)))
        .unwrap();
    let gone = volume(&drilled) - volume(&sunk);
    assert!(gone < round(2.0, 12.0) - 40.0, "{gone}");
}

/// Bolt holes in the flanges of a cover, as deep as the flange: twelve took
/// the kernel six seconds.
#[test]
fn a_flange_is_drilled_through_exactly() {
    let brick = |size: [f64; 3], at: [f64; 3]| Primitive::Box { size }.build(at).unwrap();
    let corner = |b: &Body| b.mass_properties(1e-3).min;
    let block = brick([60.0, 30.0, 30.0], [0.0; 3]);
    let away = brick([80.0, 30.0, 30.0], [0.0; 3]);
    // An angle: a flange 8 thick beside a wall 10 thick.
    let (from, off) = (corner(&block), corner(&away));
    let away = away.translated([
        from[0] - off[0] - 10.0,
        from[1] - off[1] + 10.0,
        from[2] - off[2] + 8.0,
    ]);
    let angle = block.boolean(Boolean::Difference, &away).unwrap();
    assert!(angle.is_exact());
    let volume = |b: &Body| b.mass_properties(1e-3).volume;
    for reach in [0.0, 3.0] {
        let mut drilled = angle.clone();
        for x in [10.0, 30.0, 50.0] {
            let pin = Primitive::Cylinder {
                radius: 3.3,
                height: 8.0 + 2.0 * reach,
            };
            let at = [from[0] + x, from[1] + 20.0, from[2] - reach];
            let pin = pin.build(at).unwrap();
            drilled = drilled.boolean(Boolean::Difference, &pin).unwrap();
            assert!(drilled.is_exact());
        }
        let gone = volume(&angle) - volume(&drilled);
        let meant = 3.0 * std::f64::consts::PI * 3.3 * 3.3 * 8.0;
        assert!((gone - meant).abs() < 1.5, "{gone} {meant}");
    }
}
