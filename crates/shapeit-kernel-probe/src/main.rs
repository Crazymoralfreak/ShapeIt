//! The kernel trial of the plan: builds the reference shapes with the
//! kernel fork (`kernel/`, monstertruck), runs the operations ShapeIt needs, and prints what worked,
//! how exact it was and how long it took, as a Markdown table.
//!
//! `cargo run --release -p shapeit-kernel-probe`

// A probe: a shape that cannot be built panics inside `catch_unwind`, and
// the panic becomes a row of the report.
#![allow(clippy::panic)]

use std::f64::consts::PI;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::time::Instant;

use monstertruck_io::step::load::Table;
use monstertruck_io::step::save::{CompleteStepDisplay, StepHeaderDescriptor, StepModel};
use monstertruck_meshing::prelude::*;
use monstertruck_modeling::*;

/// `truck_modeling` exports a `Result` of its own.
type Res<T> = std::result::Result<T, String>;

/// Tolerance of the boolean operations, as in truck's own examples.
const TOL: f64 = 0.05;
/// Chord tolerance of tessellation for the volume checks.
const MESH: f64 = 0.002;

/// One row of the report.
struct Row {
    case: String,
    outcome: Outcome,
    ms: f64,
}

enum Outcome {
    /// Volume as measured and as expected, faces of the result.
    Measured {
        volume: f64,
        expected: f64,
        faces: usize,
    },
    Failed(String),
}

fn timed(case: &str, f: impl FnOnce() -> Res<(f64, f64, usize)>) -> Row {
    let start = Instant::now();
    let outcome = match catch_unwind(AssertUnwindSafe(f)) {
        Ok(Ok((volume, expected, faces))) => Outcome::Measured {
            volume,
            expected,
            faces,
        },
        Ok(Err(e)) => Outcome::Failed(e),
        Err(panic) => Outcome::Failed(format!(
            "panic: {}",
            panic
                .downcast_ref::<&str>()
                .map(|s| (*s).to_owned())
                .or_else(|| panic.downcast_ref::<String>().cloned())
                .unwrap_or_default()
        )),
    };
    Row {
        case: case.to_owned(),
        outcome,
        ms: start.elapsed().as_secs_f64() * 1000.0,
    }
}

fn volume(solid: &Solid) -> f64 {
    solid.robust_triangulation(MESH).to_polygon().volume()
}

fn faces(solid: &Solid) -> usize {
    solid.boundaries().iter().map(|s| s.len()).sum()
}

fn cube(origin: Point3, size: f64) -> Solid {
    let v = builder::vertex(origin);
    let e = builder::extrude(&v, Vector3::unit_x() * size);
    let f = builder::extrude(&e, Vector3::unit_y() * size);
    builder::extrude(&f, Vector3::unit_z() * size)
}

fn boxed(x: f64, y: f64, z: f64) -> Solid {
    let v = builder::vertex(Point3::origin());
    let e = builder::extrude(&v, Vector3::unit_x() * x);
    let f = builder::extrude(&e, Vector3::unit_y() * y);
    builder::extrude(&f, Vector3::unit_z() * z)
}

/// A cylinder along z from `base`.
fn cylinder(base: Point3, radius: f64, height: f64) -> Solid {
    let v = builder::vertex(base + Vector3::unit_x() * radius);
    let circle = builder::revolve(&v, base, Vector3::unit_z(), builder::SweepAngle::Closed, 4);
    let disk = builder::try_attach_plane(&[circle]).unwrap_or_else(|e| panic!("{e}"));
    builder::extrude(&disk, Vector3::unit_z() * height)
}

/// A cylinder along x through `centre`.
fn cylinder_x(centre: Point3, radius: f64, length: f64) -> Solid {
    let start = centre - Vector3::unit_x() * (length / 2.0);
    let v = builder::vertex(start + Vector3::unit_z() * radius);
    let circle = builder::revolve(&v, start, Vector3::unit_x(), builder::SweepAngle::Closed, 4);
    let disk = builder::try_attach_plane(&[circle]).unwrap_or_else(|e| panic!("{e}"));
    builder::extrude(&disk, Vector3::unit_x() * length)
}

fn sphere(radius: f64) -> Solid {
    let v0 = builder::vertex(Point3::new(0.0, 0.0, radius));
    let wire: Wire = builder::revolve(
        &v0,
        Point3::origin(),
        Vector3::unit_x(),
        builder::SweepAngle::Partial(Rad(PI)),
        3,
    );
    Solid::new(vec![builder::revolve_wire(
        &wire,
        Point3::origin(),
        Vector3::unit_z(),
        builder::SweepAngle::Closed,
        4,
    )])
}

fn torus(r0: f64, r1: f64) -> Solid {
    let v = builder::vertex(Point3::new(r0, 0.0, r1));
    let w = builder::revolve(
        &v,
        Point3::new(r0, 0.0, 0.0),
        Vector3::unit_y(),
        builder::SweepAngle::Closed,
        2,
    );
    Solid::new(vec![builder::revolve_wire(
        &w,
        Point3::origin(),
        Vector3::unit_z(),
        builder::SweepAngle::Closed,
        2,
    )])
}

fn cone(radius: f64, height: f64) -> Solid {
    let v0 = builder::vertex(Point3::new(0.0, 0.0, height));
    let v1 = builder::vertex(Point3::new(radius, 0.0, 0.0));
    let v2 = builder::vertex(Point3::origin());
    let wire: Wire = vec![builder::line(&v0, &v1), builder::line(&v1, &v2)].into();
    Solid::new(vec![builder::revolve_wire(
        &wire,
        Point3::origin(),
        Vector3::unit_z(),
        builder::SweepAngle::Closed,
        4,
    )])
}

fn hexagonal_prism(radius: f64, height: f64) -> Solid {
    let vs: Vec<Vertex> = (0..6)
        .map(|i| {
            let a = f64::from(i) * PI / 3.0;
            builder::vertex(Point3::new(radius * a.cos(), radius * a.sin(), 0.0))
        })
        .collect();
    let wire: Wire = (0..6)
        .map(|i| builder::line(&vs[i], &vs[(i + 1) % 6]))
        .collect();
    let face = builder::try_attach_plane(&[wire]).unwrap_or_else(|e| panic!("{e}"));
    builder::extrude(&face, Vector3::unit_z() * height)
}

fn difference(a: &Solid, b: &Solid) -> Option<Solid> {
    monstertruck_solid::difference(a, b, TOL)
        .map_err(|e| eprintln!("difference: {e}"))
        .ok()
}

fn and(a: &Solid, b: &Solid) -> Option<Solid> {
    monstertruck_solid::and(a, b, TOL)
        .map_err(|e| eprintln!("and: {e}"))
        .ok()
}

fn or(a: &Solid, b: &Solid) -> Option<Solid> {
    monstertruck_solid::or(a, b, TOL)
        .map_err(|e| eprintln!("or: {e}"))
        .ok()
}

fn measured(solid: Option<Solid>, expected: f64) -> Res<(f64, f64, usize)> {
    let solid = solid.ok_or("the operation returned nothing")?;
    Ok((volume(&solid), expected, faces(&solid)))
}

/// Writes the solid to STEP, reads it back and measures what came back.
fn step_round_trip(solid: &Solid) -> Res<(f64, usize, usize)> {
    let compressed = solid.compress();
    let text = CompleteStepDisplay::new(
        StepModel::from(&compressed),
        StepHeaderDescriptor::default(),
    )
    .to_string();
    let table =
        Table::from_step(&text).map_err(|e| format!("the written STEP does not parse: {e}"))?;
    let brep = table
        .manifold_solid_brep
        .values()
        .next()
        .ok_or("no solid in the written STEP")?;
    let back = table
        .to_compressed_solid(brep)
        .map_err(|e| format!("reading back: {e:?}"))?;
    // A real solid again, so face orientations count as they do for the
    // shapes that were written.
    let solid =
        monstertruck_topology::Solid::extract(back).map_err(|e| format!("extracting: {e:?}"))?;
    let faces: usize = solid.boundaries().iter().map(|s| s.len()).sum();
    let volume = solid.robust_triangulation(MESH).to_polygon().volume();
    Ok((volume, faces, text.len()))
}

/// A shape for the STEP round trip.
type Maker = Box<dyn Fn() -> Option<Solid>>;

/// Every case of the probe, run.
fn cases() -> Vec<Row> {
    let r = 0.25;
    let mut rows = vec![
        timed("Cube − cylinder (through hole)", || {
            let hole = cylinder(Point3::new(0.5, 0.5, -0.5), r, 2.0);
            measured(
                difference(&cube(Point3::origin(), 1.0), &hole),
                1.0 - PI * r * r,
            )
        }),
        timed("Cube ∪ cube (corner overlap)", || {
            let a = cube(Point3::origin(), 1.0);
            let b = cube(Point3::new(0.5, 0.5, 0.5), 1.0);
            measured(or(&a, &b), 2.0 - 0.125)
        }),
        timed("Cube ∩ cube (corner overlap)", || {
            let a = cube(Point3::origin(), 1.0);
            let b = cube(Point3::new(0.5, 0.5, 0.5), 1.0);
            measured(and(&a, &b), 0.125)
        }),
        timed("Cube − cube (step)", || {
            let a = cube(Point3::origin(), 1.0);
            let b = cube(Point3::new(0.5, -0.5, 0.5), 1.0);
            // The second cube takes the corner x, z ≥ 0.5, y ≤ 0.5.
            measured(difference(&a, &b), 1.0 - 0.125)
        }),
        timed("Coplanar faces: cube ∪ cube side by side", || {
            let a = cube(Point3::origin(), 1.0);
            let b = cube(Point3::new(1.0, 0.0, 0.0), 1.0);
            measured(or(&a, &b), 2.0)
        }),
        timed("Cylinder ∪ cylinder (cross)", || {
            let a = cylinder(Point3::new(0.0, 0.0, -1.0), 0.5, 2.0);
            let b = cylinder_x(Point3::origin(), 0.5, 2.0);
            // Two cylinders of radius r and length 2: 2·πr²·2 − 16r³/3.
            measured(or(&a, &b), 2.0 * PI * 0.25 * 2.0 - 16.0 * 0.125 / 3.0)
        }),
        timed("Cube − sphere (corner)", || {
            let s = sphere(0.5);
            measured(
                difference(&cube(Point3::origin(), 1.0), &s),
                1.0 - (4.0 / 3.0) * PI * 0.125 / 8.0,
            )
        }),
        timed("Cube − torus (torus inside, no surfaces cross)", || {
            let t = torus(0.3, 0.1);
            let c = cube(Point3::new(-0.5, -0.5, -0.5), 1.0);
            measured(difference(&c, &t), 1.0 - 2.0 * PI * PI * 0.3 * 0.01)
        }),
        timed("Fillet of a box edge, r = 0.2", || {
            let solid = boxed(1.0, 1.0, 1.0);
            let mut shell = solid.boundaries()[0].clone();
            // The edge along z at x = 1, y = 0.
            let on = |p: Point3| (p.x - 1.0).abs() < 1e-9 && p.y.abs() < 1e-9;
            let edge = shell
                .edge_iter()
                .find(|e| on(e.front().point()) && on(e.back().point()))
                .ok_or("edge not found")?;
            let options = monstertruck_fillet::FilletOptions {
                radius: monstertruck_fillet::RadiusSpec::Constant(0.2),
                ..Default::default()
            };
            monstertruck_fillet::fillet_edges_generic(&mut shell, &[edge], Some(&options))
                .map_err(|e| format!("{e}"))?;
            let filleted = Solid::new(vec![shell]);
            Ok((
                volume(&filleted),
                1.0 - (1.0 - PI / 4.0) * 0.04,
                faces(&filleted),
            ))
        }),
        timed("Shell (hollow a box, 0.1 walls)", || {
            Err("no shell (hollow) operation in the kernel".into())
        }),
    ];

    let shapes: Vec<(&str, Maker)> = vec![
        ("cube", Box::new(|| Some(cube(Point3::origin(), 1.0)))),
        ("box 2×3×4", Box::new(|| Some(boxed(2.0, 3.0, 4.0)))),
        (
            "cylinder",
            Box::new(|| Some(cylinder(Point3::origin(), 0.5, 1.0))),
        ),
        ("sphere", Box::new(|| Some(sphere(0.5)))),
        ("torus", Box::new(|| Some(torus(0.75, 0.25)))),
        ("cone", Box::new(|| Some(cone(0.5, 1.0)))),
        (
            "hexagonal prism",
            Box::new(|| Some(hexagonal_prism(0.5, 1.0))),
        ),
        (
            "cube with a hole",
            Box::new(|| {
                difference(
                    &cube(Point3::origin(), 1.0),
                    &cylinder(Point3::new(0.5, 0.5, -0.5), 0.25, 2.0),
                )
            }),
        ),
        (
            "union of cubes",
            Box::new(|| {
                or(
                    &cube(Point3::origin(), 1.0),
                    &cube(Point3::new(0.5, 0.5, 0.5), 1.0),
                )
            }),
        ),
        (
            "cross of cylinders",
            Box::new(|| {
                or(
                    &cylinder(Point3::new(0.0, 0.0, -1.0), 0.5, 2.0),
                    &cylinder_x(Point3::origin(), 0.5, 2.0),
                )
            }),
        ),
    ];
    for (name, make) in &shapes {
        rows.push(timed(&format!("STEP out → in: {name}"), || {
            let solid = make().ok_or("the shape could not be built")?;
            let before = volume(&solid);
            let (after, faces_back, _) = step_round_trip(&solid)?;
            if faces_back != faces(&solid) {
                return Err(format!(
                    "faces: {} written, {faces_back} read",
                    faces(&solid)
                ));
            }
            Ok((after, before, faces_back))
        }));
    }

    rows
}

/// Relative volume error in per cent, when the case produced a solid.
#[cfg(test)]
fn error_pct(row: &Row) -> Option<f64> {
    match row.outcome {
        Outcome::Measured {
            volume, expected, ..
        } => Some((volume - expected).abs() / expected.abs() * 100.0),
        Outcome::Failed(_) => None,
    }
}

fn main() {
    let rows = cases();
    println!("| Case | Result | Volume, error | Faces | Time, ms |");
    println!("|---|---|---|---|---|");
    for row in &rows {
        match &row.outcome {
            Outcome::Measured {
                volume,
                expected,
                faces,
            } => {
                let error = (volume - expected).abs() / expected.abs() * 100.0;
                let verdict = if error < 1.0 { "✅" } else { "⚠️ off" };
                println!(
                    "| {} | {verdict} | {volume:.4} vs {expected:.4}, {error:.2}% | {faces} | {:.0} |",
                    row.case, row.ms
                );
            }
            Outcome::Failed(why) => {
                println!(
                    "| {} | ❌ {} | — | — | {:.0} |",
                    row.case,
                    why.replace('|', "/"),
                    row.ms
                );
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// What the kernel does today. When a case changes either way, the
    /// probe report (docs/kernel-probe.md) and this list change with it.
    #[test]
    fn the_kernel_does_what_the_report_says() {
        let works = [
            "Cube − cylinder (through hole)",
            "Cube ∪ cube (corner overlap)",
            "Cube ∩ cube (corner overlap)",
            "Cube − cube (step)",
            "Fillet of a box edge, r = 0.2",
            "STEP out → in: cube",
            "STEP out → in: box 2×3×4",
            "STEP out → in: cylinder",
            "STEP out → in: sphere",
            "STEP out → in: torus",
            "STEP out → in: cone",
            "STEP out → in: hexagonal prism",
            "STEP out → in: cube with a hole",
            "STEP out → in: union of cubes",
        ];
        let gaps = [
            "Coplanar faces: cube ∪ cube side by side",
            "Cylinder ∪ cylinder (cross)",
            "Cube − sphere (corner)",
            "Cube − torus (torus inside, no surfaces cross)",
            "Shell (hollow a box, 0.1 walls)",
            "STEP out → in: cross of cylinders",
        ];
        let rows = cases();
        assert_eq!(rows.len(), works.len() + gaps.len());
        for row in &rows {
            let error = error_pct(row);
            if works.contains(&row.case.as_str()) {
                assert!(error.is_some_and(|e| e < 1.0), "{}: {error:?}", row.case);
            } else {
                assert!(
                    gaps.contains(&row.case.as_str()),
                    "unknown case {}",
                    row.case
                );
                assert!(
                    error.is_none_or(|e| e >= 1.0),
                    "{} works now: update the report",
                    row.case
                );
            }
        }
    }
}
