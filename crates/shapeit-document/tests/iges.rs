#![allow(clippy::unwrap_used, clippy::panic)]

use serde_json::{Value, json};
use shapeit_document::import::{MeshOptions, export, read};
use shapeit_document::{Document, Model, commands};
use shapeit_io::Format;

fn built(steps: &[(&str, Value)]) -> Model {
    let mut document = Document::default();
    for (name, args) in steps {
        let command = commands::command(&document, name, args).unwrap();
        commands::apply(&mut document, command);
    }
    let mut model = Model::new();
    model.rebuild_all(&document);
    model
}

/// Written as IGES and read back, the body keeps its volume and stays an
/// exact solid.
fn there_and_back(steps: &[(&str, Value)]) {
    let model = built(steps);
    let bodies = model.bodies();
    let refs: Vec<(String, &shapeit_core::Body)> = bodies
        .iter()
        .map(|(id, b)| (format!("b{}", id.0), b))
        .collect();
    let file = export(Format::Iges, &refs, 0.01).unwrap();
    let text = String::from_utf8(file.clone()).unwrap();
    assert!(text.lines().all(|l| l.len() == 80), "80 columns");
    let found = read(Format::Iges, &file, &|_| None, &MeshOptions::default()).unwrap();
    assert!(found.skipped.is_empty(), "{:?}", found.skipped);
    assert_eq!(found.bodies.len(), bodies.len());
    let shapeit_document::Operation::Import { data, .. } = &found.bodies[0].operation else {
        panic!("an import");
    };
    assert!(data.triangles().is_none(), "exact, not a mesh");
    let before = refs[0].1.mass_properties(0.005).volume;
    let after = data.build().unwrap().mass_properties(0.005).volume;
    assert!(
        (after - before).abs() < before * 0.002,
        "{steps:?}: {before} became {after}"
    );
}

#[test]
fn a_box_goes_through_iges() {
    there_and_back(&[("model.box", json!({"size": [40, 30, 10]}))]);
}

#[test]
fn a_cylinder_goes_through_iges() {
    there_and_back(&[("model.cylinder", json!({"radius": 8, "height": 20}))]);
}

#[test]
fn a_sphere_goes_through_iges() {
    there_and_back(&[("model.sphere", json!({"radius": 9}))]);
}

#[test]
fn a_cone_and_a_torus_go_through_iges() {
    there_and_back(&[("model.cone", json!({"radius": 8, "height": 12}))]);
    there_and_back(&[("model.torus", json!({"major": 12, "minor": 3}))]);
}

#[test]
fn trimmed_surfaces_are_sewn_into_a_solid() {
    // The same box, but told as six trimmed planes with their own edges,
    // as many programs write it.
    let corner = |i: usize| {
        [
            if i & 1 == 0 { 0 } else { 10 },
            if i & 2 == 0 { 0 } else { 10 },
            if i & 4 == 0 { 0 } else { 10 },
        ]
    };
    let faces: [([usize; 4], [i32; 4]); 6] = [
        ([0, 2, 3, 1], [0, 0, -1, 0]),
        ([4, 5, 7, 6], [0, 0, 1, 10]),
        ([0, 1, 5, 4], [0, -1, 0, 0]),
        ([2, 6, 7, 3], [0, 1, 0, 10]),
        ([0, 4, 6, 2], [-1, 0, 0, 0]),
        ([1, 3, 7, 5], [1, 0, 0, 10]),
    ];
    let mut entities: Vec<(u32, String)> = Vec::new();
    let add = |entities: &mut Vec<(u32, String)>, kind, data: String| {
        entities.push((kind, data));
        2 * entities.len() - 1
    };
    for (corners, [a, b, c, d]) in faces {
        let plane = add(&mut entities, 108, format!("{a}.,{b}.,{c}.,{d}."));
        let lines: Vec<String> = (0..4)
            .map(|i| {
                let [x, y, z] = corner(corners[i]);
                let [u, v, w] = corner(corners[(i + 1) % 4]);
                add(&mut entities, 110, format!("{x}.,{y}.,{z}.,{u}.,{v}.,{w}.")).to_string()
            })
            .collect();
        let ring = add(&mut entities, 102, format!("4,{}", lines.join(",")));
        let on = add(&mut entities, 142, format!("0,{plane},0,{ring},2"));
        add(&mut entities, 144, format!("{plane},1,0,{on}"));
    }
    let mut file = String::from(
        "                                                                        S      1\n1H,,1H;,1Ha,1Hb,1Hc,1Hd,32,38,6,308,15,1He,1.,2,2HMM;                  G      1\n",
    );
    for (i, (kind, _)) in entities.iter().enumerate() {
        for line in [1, 2] {
            file.push_str(&format!(
                "{kind:>8}{:>8}{:>8}{:>8}{:>8}{:>8}{:>8}{:>8}{:>8}D{:>7}\n",
                i + 1,
                0,
                0,
                0,
                0,
                0,
                0,
                0,
                2 * i + line
            ));
        }
    }
    for (i, (kind, data)) in entities.iter().enumerate() {
        let de = 2 * i + 1;
        file.push_str(&format!(
            "{:<64} {de:>7}P{:>7}\n",
            format!("{kind},{data};"),
            i + 1
        ));
    }
    let found = read(
        Format::Iges,
        file.as_bytes(),
        &|_| None,
        &MeshOptions::default(),
    )
    .unwrap();
    assert!(found.skipped.is_empty(), "{:?}", found.skipped);
    let shapeit_document::Operation::Import { data, .. } = &found.bodies[0].operation else {
        panic!("an import");
    };
    let volume = data.build().unwrap().mass_properties(0.01).volume;
    assert!((volume - 1000.0).abs() < 0.1, "{volume}");
}

#[test]
fn a_cone_keeps_its_volume_through_step_too() {
    let model = built(&[("model.cone", json!({"radius": 8, "height": 12}))]);
    let bodies = model.bodies();
    let refs: Vec<(String, &shapeit_core::Body)> = bodies
        .iter()
        .map(|(id, b)| (format!("b{}", id.0), b))
        .collect();
    let file = export(Format::Step, &refs, 0.01).unwrap();
    let found = read(Format::Step, &file, &|_| None, &MeshOptions::default()).unwrap();
    let shapeit_document::Operation::Import { data, .. } = &found.bodies[0].operation else {
        panic!("an import");
    };
    let volume = data.build().unwrap().mass_properties(0.005).volume;
    let exact = std::f64::consts::PI * 64.0 * 12.0 / 3.0;
    assert!((volume - exact).abs() < exact * 0.002, "{volume}");
}
