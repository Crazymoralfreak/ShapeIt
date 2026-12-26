#![allow(clippy::unwrap_used, clippy::panic)]

use std::collections::BTreeMap;
use std::f64::consts::PI;

use serde_json::{Value, json};

use crate::{GENERATORS, Kind, generator};

fn params(pairs: &[(&str, Value)]) -> BTreeMap<String, Value> {
    pairs
        .iter()
        .map(|(k, v)| ((*k).to_owned(), v.clone()))
        .collect()
}

fn volume(id: &str, pairs: &[(&str, Value)]) -> f64 {
    let g = generator(id).unwrap();
    let body = g
        .build(&params(pairs), [0.0; 3])
        .unwrap_or_else(|e| panic!("{id}: {}", e.detail));
    body.mass_properties(0.01).volume
}

fn close(a: f64, b: f64, tolerance: f64) -> bool {
    (a - b).abs() <= tolerance * b.abs().max(1e-9)
}

#[test]
fn every_part_is_made_from_its_defaults_and_named_for_the_window() {
    for g in GENERATORS {
        let body = g
            .build(&BTreeMap::new(), [0.0; 3])
            .unwrap_or_else(|e| panic!("{}: {}", g.id, e.detail));
        let v = body.mass_properties(0.01).volume;
        assert!(v > 0.0, "{} has no volume", g.id);
        assert!(g.label_key.starts_with("part-"), "{}", g.id);
        for p in g.params {
            assert!(p.label_key.starts_with("part-"), "{}.{}", g.id, p.name);
            if let Kind::Choice(options) = p.kind {
                assert!(options.contains(&p.default), "{}.{}", g.id, p.name);
            }
        }
        if let Some(outcomes) = g.calculate(&BTreeMap::new()) {
            let outcomes = outcomes.unwrap_or_else(|e| panic!("{}: {}", g.id, e.detail));
            assert!(!outcomes.is_empty(), "{}", g.id);
            for o in outcomes {
                assert!(o.value.is_finite(), "{}.{}", g.id, o.name);
                assert!(o.label_key.starts_with("calc-"), "{}.{}", g.id, o.name);
            }
        }
    }
}

#[test]
fn standard_parts_have_the_volume_of_their_sizes() {
    let washer = PI / 4.0 * (16.0_f64.powi(2) - 8.4_f64.powi(2)) * 1.6;
    assert!(close(
        volume("washer", &[("size", json!("M8"))]),
        washer,
        0.01
    ));
    let hex = 3.0_f64.sqrt() / 2.0 * 13.0 * 13.0;
    let nut = (hex - PI * 16.0) * 6.8;
    assert!(close(
        volume("nut_hex", &[("size", json!("M8"))]),
        nut,
        0.01
    ));
    let gost = (3.0_f64.sqrt() / 2.0 * 17.0 * 17.0 - PI * 25.0) * 8.0;
    assert!(close(
        volume(
            "nut_hex",
            &[("size", json!("M10")), ("standard", json!("gost"))]
        ),
        gost,
        0.01
    ));
    let screw = PI * 25.0 * 6.0 + PI * 9.0 * 20.0 - 3.0_f64.sqrt() / 2.0 * 25.0 * 3.0;
    assert!(close(
        volume(
            "bolt_socket",
            &[("size", json!("M6")), ("length", json!(20))]
        ),
        screw,
        0.01
    ));
    // A rod with a 45° point to the flat end, less its socket.
    let set = PI * 9.0 * 10.0 - PI * (9.0 - 19.0 / 3.0) - 3.0_f64.sqrt() / 2.0 * 9.0 * 3.5;
    assert!(close(
        volume("screw_set", &[("size", json!("M6"))]),
        set,
        0.01
    ));
    let bar = 40.0 * 40.0 - 36.0 * 36.0;
    assert!(close(
        volume(
            "profile_bar",
            &[("section", json!("tube_sq_40x2")), ("length", json!(100))]
        ),
        bar * 100.0,
        0.005
    ));
}

#[test]
fn a_gear_lies_between_its_root_and_tip_circles() {
    let (m, z, w): (f64, f64, f64) = (2.0, 24.0, 10.0);
    let v = volume(
        "spur_gear",
        &[
            ("module", json!(m)),
            ("teeth", json!(z)),
            ("width", json!(w)),
            ("bore", json!(0)),
        ],
    );
    let root = PI * (m * z / 2.0 - 1.25 * m).powi(2) * w;
    let tip = PI * (m * z / 2.0 + m).powi(2) * w;
    assert!(v > root && v < tip, "{root} < {v} < {tip}");
    // About half of the ring between root and tip is teeth.
    let pitch = PI * (m * z / 2.0).powi(2) * w;
    assert!(close(v, pitch, 0.05), "{v} vs {pitch}");
}

#[test]
fn a_spring_is_as_long_as_asked_and_its_wire_as_thick() {
    let g = generator("spring_compression").unwrap();
    let body = g
        .build(
            &params(&[
                ("wire", json!(1)),
                ("mean", json!(10)),
                ("coils", json!(6)),
                ("free_length", json!(30)),
            ]),
            [0.0; 3],
        )
        .unwrap();
    let (low, high) = body.bounding_box();
    assert!(close(high[2] - low[2], 30.0, 0.01), "{low:?} {high:?}");
    assert!(close(high[0] - low[0], 11.0, 0.02), "{low:?} {high:?}");
    let short = g.build(&params(&[("free_length", json!(5))]), [0.0; 3]);
    assert!(short.is_err());
}

#[test]
fn bad_parameters_are_refused_with_the_reason() {
    let g = generator("bolt_socket").unwrap();
    let e = g
        .build(&params(&[("size", json!("M7"))]), [0.0; 3])
        .unwrap_err();
    assert!(e.detail.contains("M7"), "{}", e.detail);
    let e = g
        .build(&params(&[("length", json!(-1))]), [0.0; 3])
        .unwrap_err();
    assert!(e.detail.contains("length"), "{}", e.detail);
    let e = g
        .build(&params(&[("colour", json!(1))]), [0.0; 3])
        .unwrap_err();
    assert!(e.detail.contains("colour"), "{}", e.detail);
    let e = generator("spur_gear")
        .unwrap()
        .build(&params(&[("bore", json!(30))]), [0.0; 3])
        .unwrap_err();
    assert!(e.detail.contains("bore"), "{}", e.detail);
}

fn outcome(id: &str, pairs: &[(&str, Value)], name: &str) -> f64 {
    let g = generator(id).unwrap();
    let all = g.calculate(&params(pairs)).unwrap().unwrap();
    all.iter()
        .find(|o| o.name == name)
        .unwrap_or_else(|| panic!("{id} has no {name}"))
        .value
}

#[test]
fn calculations_match_reference_problems_within_one_percent() {
    // ISO 898-1: the stress area of M10 is 58.0 mm².
    assert!(close(
        outcome("bolt_hex", &[("size", json!("M10"))], "stress_area"),
        58.0,
        0.01
    ));
    // A spring of 1 mm wire, 10 mm mean, 6 coils: G·d⁴ / 8·D³·n.
    assert!(close(
        outcome(
            "spring_compression",
            &[("wire", json!(1)), ("mean", json!(10)), ("coils", json!(6))],
            "rate"
        ),
        81_500.0 / 48_000.0,
        0.01
    ));
    // 6204 under 1 kN: (13.5 / 1)³ million revolutions.
    assert!(close(
        outcome(
            "bearing",
            &[("designation", json!("6204")), ("radial", json!(1000))],
            "life"
        ),
        13.5_f64.powi(3),
        0.01
    ));
    // Steel hub 40 on a 20 mm shaft, 20 µm: p = Eδ(1 − (d/D)²)/2d = 78.75 MPa.
    assert!(close(
        outcome("bushing", &[], "contact_pressure"),
        78.75,
        0.01
    ));
    // Two GT2 pulleys of 20 teeth 100 mm apart: a belt of 120 teeth.
    assert!(close(
        outcome("timing_pulley", &[], "belt_teeth"),
        120.0,
        0.001
    ));
    assert!(close(
        outcome("timing_pulley", &[], "centre_distance"),
        100.0,
        0.01
    ));
    // 08B, 17 and 34 teeth, 300 mm: 74 links.
    assert!(close(outcome("sprocket", &[], "links"), 74.0, 0.001));
    // A 20 mm shaft at 50 N·m: τ = 16T/πd³ = 31.8 MPa.
    assert!(close(
        outcome("shaft", &[], "shear_stress"),
        16.0 * 50_000.0 / (PI * 8000.0),
        0.01
    ));
}

#[test]
fn a_real_thread_takes_away_what_the_turns_leave_out() {
    let thread = [("size", json!("M8")), ("thread", json!("yes"))];
    let plain = volume("bolt_hex", &[("size", json!("M8"))]);
    let real = volume("bolt_hex", &thread);
    // Between the core and the nominal diameter over some 22 mm.
    let ring = PI / 4.0 * (8.0_f64.powi(2) - 6.47_f64.powi(2)) * 22.0;
    assert!(
        plain - real > ring * 0.25 && plain - real < ring,
        "{plain} {real} {ring}"
    );
    assert!(volume("nut_hex", &thread) > 0.0);
    let set = volume("screw_set", &thread);
    assert!(
        set > 0.0 && set < volume("screw_set", &[("size", json!("M8"))]),
        "{set}"
    );
    assert!(
        volume(
            "bolt_socket",
            &[("size", json!("M6")), ("thread", json!("yes"))]
        ) > 0.0
    );
}

#[test]
fn a_spring_washer_is_a_split_ring_with_its_ends_apart() {
    let body = generator("washer_spring")
        .unwrap()
        .build(&params(&[("size", json!("M10"))]), [0.0; 3])
        .unwrap();
    let mass = body.mass_properties(0.01);
    let ring = (9.05_f64.powi(2) - 5.1_f64.powi(2)) / 2.0;
    let turned = 2.0 * PI * (17.0 / 18.0);
    let expected = ring * turned * 2.2;
    assert!(
        (mass.volume - expected).abs() < expected * 0.01,
        "{} {expected}",
        mass.volume
    );
    // One thickness of section and one of rise.
    assert!((mass.max[2] - mass.min[2] - 4.4).abs() < 1e-6);
}

#[test]
fn screws_with_a_socket_are_exact_at_every_size() {
    for id in ["screw_set", "bolt_socket"] {
        for size in ["M2", "M6", "M24"] {
            for length in [1.0, 5.0] {
                let length = crate::standards::metric(size).unwrap().d * length;
                let body = generator(id)
                    .unwrap()
                    .build(
                        &params(&[("size", json!(size)), ("length", json!(length))]),
                        [0.0; 3],
                    )
                    .unwrap_or_else(|e| panic!("{id} {size} {length}: {}", e.detail));
                assert!(body.is_exact(), "{id} {size} {length}");
            }
        }
    }
}
