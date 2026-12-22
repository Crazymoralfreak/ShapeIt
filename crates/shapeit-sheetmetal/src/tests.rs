#![allow(clippy::unwrap_used, clippy::panic)]

use super::*;
use std::f64::consts::FRAC_PI_2;

fn plate(w: f64, h: f64) -> Profile {
    Profile {
        origin: [0.0; 3],
        x_axis: [1.0, 0.0, 0.0],
        y_axis: [0.0, 1.0, 0.0],
        outer: geometry::rectangle(w, h),
        holes: Vec::new(),
    }
}

fn gauge() -> Gauge {
    Gauge {
        thickness: 2.0,
        radius: 2.0,
        k_factor: 0.44,
    }
}

fn flange(length: f64) -> Flange {
    Flange {
        angle: 90.0,
        length,
        radius: None,
        inset: 0.0,
        down: false,
    }
}

#[test]
fn an_angle_unfolds_to_the_length_the_k_factor_gives() {
    let mut s = Sheet::base(&plate(50.0, 30.0), gauge()).unwrap();
    s.flange([25.0, 0.0, 0.0], &flange(20.0)).unwrap();
    let flat = s.flat();
    let allowance = FRAC_PI_2 * (2.0 + 0.44 * 2.0);
    assert!(
        (flat.size()[1] - (30.0 + allowance + 20.0)).abs() < 0.01,
        "{:?}",
        flat.size()
    );
    assert!((flat.size()[0] - 50.0).abs() < 1e-9);
    assert_eq!(flat.table.len(), 1);
    assert!((flat.table[0].allowance - allowance).abs() < 1e-9);
    assert!(flat.overlaps.is_empty());
    // The outline is one loop: 4 sides, the shared edge gone.
    assert_eq!(flat.outline.len(), 4, "{:?}", flat.outline);

    let body = s.body().unwrap();
    let m = body.mass_properties(0.01);
    let bend = FRAC_PI_2 / 2.0 * (4.0_f64.powi(2) - 2.0_f64.powi(2)) * 50.0;
    let volume = 50.0 * 30.0 * 2.0 + 50.0 * 20.0 * 2.0 + bend;
    assert!(
        (m.volume - volume).abs() / volume < 0.01,
        "{} {volume}",
        m.volume
    );
    // Up the material's side: the flange stands at y = -(r + t), up to
    // z = t + r + 20.
    assert!((m.min[1] + 4.0).abs() < 0.05, "{:?}", m.min);
    assert!((m.max[2] - 24.0).abs() < 0.05, "{:?}", m.max);
}

#[test]
fn a_down_flange_goes_the_other_way() {
    let mut s = Sheet::base(&plate(50.0, 30.0), gauge()).unwrap();
    s.flange(
        [25.0, 0.0, 0.0],
        &Flange {
            down: true,
            ..flange(20.0)
        },
    )
    .unwrap();
    let m = s.body().unwrap().mass_properties(0.01);
    assert!(m.min[2] < -19.0, "{:?}", m.min);
    assert!(!s.flat().table[0].up);
}

#[test]
fn a_box_of_four_flanges_unfolds_without_overlap() {
    let mut s = Sheet::base(&plate(60.0, 40.0), gauge()).unwrap();
    for at in [
        [30.0, 0.0, 0.0],
        [60.0, 20.0, 0.0],
        [30.0, 40.0, 0.0],
        [0.0, 20.0, 0.0],
    ] {
        s.flange(at, &flange(25.0)).unwrap();
    }
    let flat = s.flat();
    assert!(flat.overlaps.is_empty(), "{:?}", flat.overlaps);
    assert_eq!(flat.table.len(), 4);
    let allowance = FRAC_PI_2 * (2.0 + 0.88);
    assert!((flat.size()[0] - (60.0 + 2.0 * (allowance + 25.0))).abs() < 0.01);
    s.body().unwrap();
    // An edge takes one bend.
    assert!(s.flange([30.0, 0.0, 0.0], &flange(10.0)).is_err());
}

#[test]
fn flanges_on_flanges_and_a_hem() {
    let mut s = Sheet::base(&plate(50.0, 30.0), gauge()).unwrap();
    let child = s.flange([25.0, 0.0, 0.0], &flange(20.0)).unwrap();
    // The flange's far edge, up in the air: a hem folded back.
    let frames = s.frames();
    let top = frames[child].at([25.0, 20.0]);
    s.flange(
        top,
        &Flange {
            angle: 180.0,
            radius: Some(0.5),
            ..flange(8.0)
        },
    )
    .unwrap();
    let flat = s.flat();
    assert_eq!(flat.table.len(), 2);
    assert!(flat.overlaps.is_empty());
    s.body().unwrap();
}

#[test]
fn a_fold_keeps_the_flat_length() {
    let mut s = Sheet::base(&plate(100.0, 40.0), gauge()).unwrap();
    // Fold along x = 60, the part right of the line moving.
    s.fold([60.0, 0.0, 0.0], [60.0, 40.0, 0.0], 90.0, None, true)
        .unwrap();
    let flat = s.flat();
    assert!((flat.size()[0] - 100.0).abs() < 1e-6, "{:?}", flat.size());
    assert!(flat.overlaps.is_empty(), "{:?}", flat.overlaps);
    let m = s.body().unwrap().mass_properties(0.01);
    assert!(m.max[0] < 100.0 - 10.0, "{:?}", m.max);
    assert!(m.max[2] > 30.0, "{:?}", m.max);
}

#[test]
fn a_cut_is_a_hole_in_the_wall_and_the_rules_see_it() {
    let mut s = Sheet::base(&plate(50.0, 30.0), gauge()).unwrap();
    s.flange([25.0, 0.0, 0.0], &flange(20.0)).unwrap();
    let mut hole = plate(6.0, 6.0);
    hole.origin = [22.0, 3.0, 2.0];
    s.cut(&hole).unwrap();
    let flat = s.flat();
    assert_eq!(flat.cuts.len(), 1);
    let findings = rules::Rules::default().check(&s);
    assert!(
        findings
            .iter()
            .any(|f| matches!(f, rules::Finding::HoleNearBend { .. })),
        "{findings:?}"
    );
    // A cut off the wall is refused.
    let mut off = plate(6.0, 6.0);
    off.origin = [48.0, 10.0, 2.0];
    assert!(s.cut(&off).is_err());
    let body = s.body().unwrap();
    assert!(body.mass_properties(0.01).volume > 0.0);
}

#[test]
fn the_flat_pattern_comes_back_from_dxf() {
    let mut s = Sheet::base(&plate(60.0, 40.0), gauge()).unwrap();
    s.flange([30.0, 0.0, 0.0], &flange(25.0)).unwrap();
    s.flange([60.0, 20.0, 0.0], &flange(15.0)).unwrap();
    let flat = s.flat();
    let back = shapeit_io::read_drawing(shapeit_io::Format::Dxf, &flat.dxf()).unwrap();
    let lines = flat.outline.len() + flat.bend_lines.len();
    assert_eq!(back.elements.len(), lines);
    let polygon = flat.outline_polygon().unwrap();
    assert!(
        (geometry::area_points(&polygon).abs() / 2.0
            - (60.0 * 40.0 + 60.0 * (FRAC_PI_2 * 2.88 + 25.0) + 40.0 * (FRAC_PI_2 * 2.88 + 15.0)))
            .abs()
            < 1e-6
    );
    let (lo, hi) = back.bounds().unwrap();
    assert!((lo[0] - flat.min[0]).abs() < 1e-6 && (hi[1] - flat.max[1]).abs() < 1e-6);
}

#[test]
fn walls_on_each_other_are_found() {
    let mut s = Sheet::base(&plate(50.0, 30.0), gauge()).unwrap();
    s.flange([25.0, 0.0, 0.0], &flange(20.0)).unwrap();
    // A second wall hung from the same edge by hand lies on the first.
    let mut extra = s.bends[0].clone();
    extra.child = s.walls.len();
    s.walls.push(s.walls[1].clone());
    s.bends.push(extra);
    assert!(!s.flat().overlaps.is_empty());
}

#[test]
fn nonsense_is_refused() {
    assert!(
        Sheet::base(
            &plate(10.0, 10.0),
            Gauge {
                thickness: 0.0,
                ..gauge()
            }
        )
        .is_err()
    );
    assert!(
        Sheet::base(
            &plate(10.0, 10.0),
            Gauge {
                k_factor: 2.0,
                ..gauge()
            }
        )
        .is_err()
    );
    let mut s = Sheet::base(&plate(50.0, 30.0), gauge()).unwrap();
    assert!(
        s.flange(
            [25.0, 0.0, 0.0],
            &Flange {
                angle: 0.0,
                ..flange(10.0)
            }
        )
        .is_err()
    );
    assert!(s.flange([25.0, 0.0, 0.0], &flange(0.5)).is_err());
    assert!(s.flange([500.0, 500.0, 0.0], &flange(10.0)).is_err());
    assert!(
        s.fold([200.0, 0.0, 0.0], [200.0, 1.0, 0.0], 90.0, None, false)
            .is_err()
    );
}

#[test]
fn k_factors_follow_the_material() {
    assert!((k_factor("steel", 2.0, 2.0) - 0.44).abs() < 1e-9);
    assert!(k_factor("steel", 2.0, 0.5) < 0.44);
    assert!(k_factor("aluminium", 2.0, 2.0) < k_factor("stainless", 2.0, 2.0));
}
