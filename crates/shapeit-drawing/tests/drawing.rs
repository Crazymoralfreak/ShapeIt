#![allow(clippy::unwrap_used, clippy::panic)]

use shapeit_drawing::project::hatch;
use shapeit_drawing::{
    Cut, Format, Note, Solid, Spec, Title, View, check, compose, dxf, pdf, project, svg,
};

/// A box from `lo` to `hi` with its twelve edges.
fn block(lo: [f64; 3], hi: [f64; 3]) -> Solid {
    let points: Vec<[f64; 3]> = (0..8)
        .map(|i| {
            [
                if i & 1 == 0 { lo[0] } else { hi[0] },
                if i & 2 == 0 { lo[1] } else { hi[1] },
                if i & 4 == 0 { lo[2] } else { hi[2] },
            ]
        })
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
    let mut edges = Vec::new();
    for a in 0..8_usize {
        for bit in [1, 2, 4] {
            if a & bit == 0 {
                edges.push(vec![points[a], points[a | bit]]);
            }
        }
    }
    Solid {
        points,
        triangles,
        edges,
    }
}

/// Total length of lines.
fn length(lines: &[[[f64; 2]; 2]]) -> f64 {
    lines
        .iter()
        .map(|[a, b]| (b[0] - a[0]).hypot(b[1] - a[1]))
        .sum()
}

#[test]
fn a_box_shows_its_outline_once_and_nothing_hidden() {
    let view = project(&[block([0.0; 3], [40.0, 30.0, 20.0])], View::Front, None);
    assert_eq!((view.min, view.max), ([0.0, 0.0], [40.0, 20.0]));
    assert!(
        (length(&view.visible) - 120.0).abs() < 0.5,
        "{}",
        length(&view.visible)
    );
    assert!(view.hidden.is_empty(), "{:?}", view.hidden);
}

#[test]
fn what_is_behind_is_hidden() {
    // A small block behind a larger plate: the front view sees only the
    // plate, the block's outline is hidden.
    let plate = block([0.0, 0.0, 0.0], [40.0, 2.0, 40.0]);
    let behind = block([10.0, 10.0, 10.0], [20.0, 20.0, 20.0]);
    let view = project(&[plate, behind], View::Front, None);
    assert!((length(&view.visible) - 160.0).abs() < 0.5);
    assert!(
        (length(&view.hidden) - 40.0).abs() < 0.5,
        "{}",
        length(&view.hidden)
    );
}

#[test]
fn a_section_cuts_and_hatches() {
    let solid = block([0.0; 3], [20.0, 20.0, 20.0]);
    let view = project(&[solid], View::Front, Some(Cut { y: 10.0 }));
    assert!(
        (length(&view.cut) - 80.0).abs() < 1e-6,
        "{}",
        length(&view.cut)
    );
    let lines = hatch(&view.cut, 2.0);
    // 45° lines 2 mm apart over a 20×20 square: about area / gap long.
    assert!((length(&lines) - 200.0).abs() < 15.0, "{}", length(&lines));
    for p in lines.iter().flatten() {
        assert!(p.iter().all(|v| (-1e-6..=20.000_001).contains(v)), "{p:?}");
    }
}

#[test]
fn a_round_edge_becomes_a_circle() {
    let ring: Vec<[f64; 3]> = (0..=32)
        .map(|i| {
            let a = f64::from(i) / 32.0 * std::f64::consts::TAU;
            [20.0 + 5.0 * a.cos(), 20.0 + 5.0 * a.sin(), 10.0]
        })
        .collect();
    let mut solid = block([0.0; 3], [40.0, 40.0, 10.0]);
    solid.edges.push(ring);
    let view = project(&[solid], View::Top, None);
    assert_eq!(view.circles.len(), 1);
    let (centre, radius) = view.circles[0];
    assert!((centre[0] - 20.0).abs() < 1e-6 && (radius - 5.0).abs() < 1e-6);
}

#[test]
fn a_sheet_is_composed_and_exported_in_three_formats() {
    let spec = Spec {
        section: true,
        title: Title {
            name: "Плита".into(),
            ..Title::default()
        },
        requirements: vec!["Острые кромки притупить".into()],
        ..Spec::default()
    };
    let spec = Spec {
        notes: vec![Note {
            at: [10.0, 0.0, 10.0],
            text: "Ra 3,2".into(),
        }],
        ..spec
    };
    let (sheet, scale) = compose(&[block([0.0; 3], [80.0, 50.0, 10.0])], &spec, Some(108.0));
    assert_eq!((sheet.width, sheet.height), (420.0, 297.0));
    assert!(
        (scale - 2.0).abs() < 1e-9 || (scale - 1.0).abs() < 1e-9,
        "{scale}"
    );
    // Everything is on the paper.
    for item in &sheet.items {
        if let shapeit_drawing::Prim::Line { a, b } = item.prim {
            for p in [a, b] {
                assert!(
                    p[0] >= 0.0 && p[0] <= 420.0 && p[1] >= 0.0 && p[1] <= 297.0,
                    "{p:?}"
                );
            }
        }
    }
    let svg = svg(&sheet);
    assert!(svg.starts_with("<svg") && svg.contains("HIDDEN") && svg.ends_with("</svg>\n"));
    let text = dxf(&sheet);
    let read = shapeit_io::dxf::read(text.as_bytes()).unwrap();
    assert!(!format!("{read:?}").is_empty());
    let pdf = pdf(&sheet);
    assert!(pdf.starts_with(b"%PDF-1.5") && pdf.ends_with(b"%%EOF\n"));
    // The cross-reference table points at the objects.
    let text = String::from_utf8_lossy(&pdf);
    let at: usize = text
        .rsplit("startxref\n")
        .next()
        .unwrap()
        .lines()
        .next()
        .unwrap()
        .parse()
        .unwrap();
    assert!(pdf[at..].starts_with(b"xref"));
}

#[test]
fn a_small_sheet_takes_a_smaller_scale_and_the_check_names_what_is_missing() {
    let solids = [block([0.0; 3], [400.0, 300.0, 100.0])];
    let mut spec = Spec {
        format: Format::A4,
        ..Spec::default()
    };
    let (_, scale) = compose(&solids, &spec, None);
    assert!(scale < 0.3, "{scale}");
    spec.scale = Some(0.3);
    spec.dimensions = false;
    let codes: Vec<&str> = check(&spec, 0.3).iter().map(|f| f.code).collect();
    assert_eq!(
        codes,
        [
            "scale",
            "name",
            "designation",
            "material",
            "author",
            "dimensions",
            "tolerances"
        ]
    );
    for finding in check(&spec, 0.3) {
        if finding.fixable {
            shapeit_drawing::check::fix(&mut spec, finding.code);
        }
    }
    let (_, scale) = compose(&solids, &spec, None);
    assert!(check(&spec, scale).iter().all(|f| !f.fixable));
}

#[test]
fn a_real_cylinder_is_a_circle_from_above_and_a_rectangle_from_the_front() {
    let body = shapeit_core::Primitive::Cylinder {
        radius: 10.0,
        height: 30.0,
    }
    .build([0.0; 3])
    .unwrap();
    let mesh = body.mesh(0.05);
    let solid = Solid {
        points: mesh.positions.iter().map(|p| p.map(f64::from)).collect(),
        triangles: mesh.indices.as_chunks::<3>().0.to_vec(),
        edges: mesh
            .edges
            .iter()
            .map(|e| e.iter().map(|p| p.map(f64::from)).collect())
            .collect(),
    };
    let top = project(std::slice::from_ref(&solid), View::Top, None);
    assert_eq!(top.circles.len(), 1, "{:?}", top.circles);
    assert!((top.circles[0].1 - 10.0).abs() < 0.05);
    assert!(top.hidden.is_empty(), "{:?}", top.hidden);
    let front = project(std::slice::from_ref(&solid), View::Front, None);
    assert!(front.circles.is_empty());
    assert!((front.max[0] - front.min[0] - 20.0).abs() < 0.1);
    assert!((front.max[1] - front.min[1] - 30.0).abs() < 0.1);
    // Both sides and both ends are there.
    let total = length(&front.visible);
    assert!((total - 100.0).abs() < 2.0, "{total}");
}

#[test]
fn nothing_shows_through_where_triangles_meet() {
    let view = project(
        &[block([0.0; 3], [20.0, 20.0, 20.0])],
        View::Isometric,
        None,
    );
    // Nine edges are in sight: all 20 long and foreshortened alike.
    let short = view
        .visible
        .iter()
        .filter(|[a, b]| (b[0] - a[0]).hypot(b[1] - a[1]) < 10.0)
        .count();
    assert_eq!(short, 0, "{:?}", view.visible);
}
