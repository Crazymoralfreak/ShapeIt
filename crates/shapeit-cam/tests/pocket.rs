#![allow(clippy::unwrap_used, clippy::panic)]

use shapeit_cam::{Job, Mesh, MoveKind, Operation, toolpaths};

/// A block 60×40×10 with a rectangular pocket 40×20 sunk 5 into its top.
fn block_with_pocket() -> Mesh {
    let mut mesh = Mesh::default();
    let mut quad = |p: [[f64; 3]; 4]| {
        let n = u32::try_from(mesh.points.len()).unwrap();
        mesh.points.extend(p);
        mesh.triangles.push([n, n + 1, n + 2]);
        mesh.triangles.push([n, n + 2, n + 3]);
    };
    let ring = |x0: f64, y0: f64, x1: f64, y1: f64| [[x0, y0], [x1, y0], [x1, y1], [x0, y1]];
    let outer = ring(0.0, 0.0, 60.0, 40.0);
    let inner = ring(10.0, 10.0, 50.0, 30.0);
    let at = |p: [f64; 2], z: f64| [p[0], p[1], z];
    for i in 0..4 {
        let j = (i + 1) % 4;
        // Outer wall, inner wall and the rim between them.
        quad([
            at(outer[i], 0.0),
            at(outer[j], 0.0),
            at(outer[j], 10.0),
            at(outer[i], 10.0),
        ]);
        quad([
            at(inner[j], 5.0),
            at(inner[i], 5.0),
            at(inner[i], 10.0),
            at(inner[j], 10.0),
        ]);
        quad([
            at(outer[i], 10.0),
            at(outer[j], 10.0),
            at(inner[j], 10.0),
            at(inner[i], 10.0),
        ]);
    }
    quad(inner.map(|p| at(p, 5.0)));
    quad(outer.map(|p| at(p, 0.0)));
    mesh
}

#[test]
fn a_pocket_is_cleared_in_one_unbroken_cut_at_each_depth() {
    let job = Job {
        top: 0.0,
        operations: vec![Operation::Pocket { tool: 2 }],
        ..Job::default()
    };
    let (paths, warnings) = toolpaths(&job, &block_with_pocket()).unwrap();
    let moves = &paths[0].moves;
    assert!(!moves.is_empty(), "{warnings:?}");
    let radius = paths[0].tool.diameter / 2.0;
    let mut depths: Vec<i64> = Vec::new();
    for m in moves.iter().filter(|m| m.kind == MoveKind::Cut) {
        let [x, y, z] = m.to;
        // The tool never leaves the pocket or goes under its floor.
        assert!(x > 10.0 + radius - 0.4 && x < 50.0 - radius + 0.4, "{x}");
        assert!(y > 10.0 + radius - 0.4 && y < 30.0 - radius + 0.4, "{y}");
        assert!(z >= 5.0 - 1e-6, "{z}");
        depths.push((z * 1000.0).round() as i64);
    }
    let lowest = *depths.iter().min().unwrap();
    assert_eq!(lowest, 5000);
    // One entry for each pass down, not one for each ring.
    let entries = moves.iter().filter(|m| m.kind == MoveKind::Plunge).count();
    let passes = (5.0 / paths[0].tool.stepdown).ceil() as usize;
    assert!(entries <= passes, "{entries} entries for {passes} passes");
}
