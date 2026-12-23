#![allow(clippy::unwrap_used, clippy::panic)]

use shapeit_document::import::{MeshOptions, read};
use shapeit_io::{Format, ifc};

#[test]
fn a_wall_of_an_ifc_file_becomes_a_body() {
    // A box 1000 × 200 × 300, facing out.
    let points: Vec<[f64; 3]> = (0..8)
        .map(|i| {
            [
                if i & 1 == 0 { 0.0 } else { 1000.0 },
                if i & 2 == 0 { 0.0 } else { 200.0 },
                if i & 4 == 0 { 0.0 } else { 300.0 },
            ]
        })
        .collect();
    let triangles = [
        [0, 2, 1],
        [1, 2, 3],
        [4, 5, 6],
        [5, 7, 6],
        [0, 1, 4],
        [1, 5, 4],
        [2, 6, 3],
        [3, 6, 7],
        [0, 4, 2],
        [2, 4, 6],
        [1, 3, 5],
        [3, 7, 5],
    ];
    let file = ifc::write(&ifc::Building {
        name: "House".into(),
        storeys: vec![ifc::Storey {
            name: "1".into(),
            elevation: 0.0,
        }],
        elements: vec![ifc::Element {
            class: ifc::Class::Wall,
            name: "Wall".into(),
            storey: 0,
            points,
            triangles: triangles.to_vec(),
            opening: None,
        }],
    });
    let found = read(
        Format::Ifc,
        file.as_bytes(),
        &|_| None,
        &MeshOptions::default(),
    )
    .unwrap();
    assert_eq!(found.bodies.len(), 1);
    assert_eq!(found.bodies[0].name, "Wall");
    let shapeit_document::Operation::Import { data, .. } = &found.bodies[0].operation else {
        panic!("an import");
    };
    let mass = data.build().unwrap().mass_properties(0.01);
    assert!((mass.volume - 6.0e7).abs() < 1.0, "{}", mass.volume);
}
