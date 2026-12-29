#![allow(clippy::unwrap_used)]
use std::collections::BTreeSet;

use super::*;

/// The mesh of a box from the origin.
fn block(size: V3) -> (Vec<V3>, Vec<[u32; 3]>) {
    let points = (0..8)
        .map(|i| std::array::from_fn(|k| if i >> k & 1 == 1 { size[k] } else { 0.0 }))
        .collect();
    let quads = [
        [0, 2, 3, 1],
        [4, 5, 7, 6],
        [0, 1, 5, 4],
        [2, 6, 7, 3],
        [0, 4, 6, 2],
        [1, 3, 7, 5],
    ];
    let triangles = quads
        .iter()
        .flat_map(|q| [[q[0], q[1], q[2]], [q[0], q[2], q[3]]])
        .collect();
    (points, triangles)
}

fn plane(axis: usize, at: f64) -> Region {
    let mut region = Region {
        min: [-1e3; 3],
        max: [1e3; 3],
    };
    region.min[axis] = at;
    region.max[axis] = at;
    region
}

/// A cantilever along x, held at x = 0 and pulled down at the far end.
fn cantilever(size: V3, force: f64, cell: f64) -> Study {
    Study {
        material: Material::STEEL,
        cell,
        fixed: vec![plane(0, 0.0)],
        loads: vec![Load {
            at: plane(0, size[0]),
            force: [0.0, 0.0, -force],
        }],
        ..Study::default()
    }
}

#[test]
fn a_cantilever_bends_as_the_beam_formula_says() {
    let (p, t) = block([100.0, 10.0, 10.0]);
    let answer = analyse(&p, &t, &cantilever([100.0, 10.0, 10.0], 100.0, 2.5)).unwrap();
    // P L^3 / (3 E I), and the small part from shear.
    let theory = 100.0 * 1e6 / (3.0 * 210_000.0 * (10.0 * 1000.0 / 12.0));
    assert!(
        (answer.deflection - theory).abs() < 0.05 * theory,
        "{} against {theory}",
        answer.deflection
    );
    // The bending stress at the root is M / W = 60 MPa; held edges add to
    // it.
    assert!(
        answer.stress > 45.0 && answer.stress < 100.0,
        "{}",
        answer.stress
    );
    assert!((answer.volume - 10_000.0).abs() < 1.0);
}

#[test]
fn an_optimised_cantilever_is_lighter_and_stiffer_than_an_even_cut() {
    let size = [40.0, 2.0, 20.0];
    let (p, t) = block(size);
    let mut study = cantilever(size, 100.0, 1.0);
    study.fraction = 0.5;
    study.thickness = 3.0;
    study.iterations = 60;
    study.extrude = Some(1);
    let made = optimise(&p, &t, &study, &mut |_| true).unwrap();
    let share = made.after.volume / made.before.volume;
    assert!((share - 0.5).abs() < 0.08, "{share}");
    // Half the material in the right places keeps more stiffness than a
    // plate of half the width, which would give twice the compliance.
    assert!(
        made.after.compliance < 1.9 * made.before.compliance,
        "{} against {}",
        made.after.compliance,
        made.before.compliance
    );
    let (points, triangles) = surface(&made.grid, &made.density);
    let mut edges = BTreeSet::new();
    for tri in &triangles {
        for k in 0..3 {
            assert!(edges.insert((tri[k], tri[(k + 1) % 3])), "doubled edge");
        }
    }
    assert!(edges.iter().all(|(a, b)| edges.contains(&(*b, *a))), "open");
    assert!(!points.is_empty());
}

#[test]
fn a_study_without_support_or_load_is_refused() {
    let (p, t) = block([10.0; 3]);
    let mut study = cantilever([10.0; 3], 10.0, 2.0);
    study.fixed.clear();
    assert!(analyse(&p, &t, &study).is_err());
    let mut study = cantilever([10.0; 3], 0.0, 2.0);
    assert!(analyse(&p, &t, &study).is_err());
    study.loads[0].force = [0.0, 0.0, -1.0];
    study.loads[0].at = plane(0, 500.0);
    assert!(analyse(&p, &t, &study).is_err());
    study.cell = 0.01;
    assert!(analyse(&p, &t, &study).is_err());
}

#[test]
fn the_deck_and_the_answer_go_to_calculix_and_back() {
    let (p, t) = block([10.0, 5.0, 5.0]);
    let text = deck(&p, &t, &cantilever([10.0, 5.0, 5.0], 50.0, 2.5)).unwrap();
    assert!(text.contains("*ELEMENT, TYPE=C3D8I") && text.contains("*CLOAD"));
    assert_eq!(text.matches("*STEP").count(), 1);
    let answer = " displacements (vx,vy,vz) for set NALL\n\n 1  0.0 3.0E-03 4.0E-03\n\n \
                  stresses (elem, integ.pnt.,sxx,syy,szz,sxy,sxz,syz)\n\n \
                  1 1 100.0 0.0 0.0 0.0 0.0 0.0\n";
    let (d, s) = read_dat(answer).unwrap();
    assert!((d - 5.0e-3).abs() < 1e-12 && (s - 100.0).abs() < 1e-9);
    assert!(read_dat("nothing").is_err());
}
