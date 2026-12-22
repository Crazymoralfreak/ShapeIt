//! The same study as a CalculiX deck of bricks, and its answer read back.

use std::fmt::Write;

use crate::grid::Grid;
use crate::solve::Model;
use crate::{Study, check};

/// An input deck of C3D8I bricks on the cells of the part.
pub fn deck(points: &[[f64; 3]], triangles: &[[u32; 3]], study: &Study) -> Result<String, String> {
    check(study)?;
    let grid = Grid::of(points, triangles, study.cell)?;
    let model = Model::new(&grid, study)?;
    let (nodes, elements, fixed, forces) = model.parts();
    let mut out = String::from("*HEADING\nShapeIt\n*NODE, NSET=NALL\n");
    for (i, p) in nodes.iter().enumerate() {
        let _ = writeln!(out, "{}, {}, {}, {}", i + 1, p[0], p[1], p[2]);
    }
    out.push_str("*ELEMENT, TYPE=C3D8I, ELSET=EALL\n");
    for (i, e) in elements.iter().enumerate() {
        let n = e.map(|n| (n + 1).to_string());
        let _ = writeln!(out, "{}, {}", i + 1, n.join(", "));
    }
    out.push_str("*NSET, NSET=FIXED\n");
    for (i, _) in fixed.iter().enumerate().filter(|(_, f)| **f) {
        let _ = writeln!(out, "{},", i + 1);
    }
    let m = study.material;
    let _ = write!(
        out,
        "*MATERIAL, NAME=M\n*ELASTIC\n{}, {}\n*SOLID SECTION, ELSET=EALL, MATERIAL=M\n\
         *BOUNDARY\nFIXED, 1, 3\n*STEP\n*STATIC\n*CLOAD\n",
        m.young, m.poisson
    );
    for (i, f) in forces.iter().enumerate() {
        if *f != 0.0 {
            let _ = writeln!(out, "{}, {}, {f}", i / 3 + 1, i % 3 + 1);
        }
    }
    out.push_str("*NODE PRINT, NSET=NALL\nU\n*EL PRINT, ELSET=EALL\nS\n*END STEP\n");
    Ok(out)
}

/// The largest displacement and von Mises stress in a `.dat` answer.
pub fn read_dat(text: &str) -> Result<(f64, f64), String> {
    let mut stresses = false;
    let (mut deflection, mut stress) = (None::<f64>, None::<f64>);
    for line in text.lines() {
        if line.contains("displacements") {
            stresses = false;
            continue;
        }
        if line.contains("stresses") {
            stresses = true;
            continue;
        }
        let numbers: Vec<f64> = line
            .split_whitespace()
            .map_while(|w| w.parse().ok())
            .collect();
        match (stresses, numbers.as_slice()) {
            // node, ux, uy, uz
            (false, [_, x, y, z]) => {
                let d = x.hypot(*y).hypot(*z);
                deflection = Some(deflection.map_or(d, |v| v.max(d)));
            }
            // element, point, xx, yy, zz, xy, xz, yz
            (true, [_, _, xx, yy, zz, xy, xz, yz]) => {
                let normal = (xx - yy).powi(2) + (yy - zz).powi(2) + (zz - xx).powi(2);
                let s = (normal / 2.0 + 3.0 * (xy * xy + xz * xz + yz * yz)).sqrt();
                stress = Some(stress.map_or(s, |v| v.max(s)));
            }
            _ => {}
        }
    }
    match (deflection, stress) {
        (Some(d), Some(s)) => Ok((d, s)),
        _ => Err("the answer holds no displacements and stresses".into()),
    }
}
