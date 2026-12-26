#![allow(clippy::unwrap_used, clippy::panic)]
//! Reference sheets: a plate with holes, a shaft, a bracket of three
//! views, and the sheets that must be refused.

use shapeit_document::Document;
use shapeit_document::regen::Model;
use shapeit_io::{Element, Label, LineKind, SheetSource};
use shapeit_reconstruct::{Options, Refusal, build, read};

fn line(a: [f64; 2], b: [f64; 2]) -> (Element, LineKind) {
    (Element::Line { a, b }, LineKind::Main)
}

fn rect(x: f64, y: f64, w: f64, h: f64) -> Vec<(Element, LineKind)> {
    vec![
        line([x, y], [x + w, y]),
        line([x + w, y], [x + w, y + h]),
        line([x + w, y + h], [x, y + h]),
        line([x, y + h], [x, y]),
    ]
}

fn circle(x: f64, y: f64, radius: f64) -> (Element, LineKind) {
    (
        Element::Circle {
            center: [x, y],
            radius,
        },
        LineKind::Main,
    )
}

fn label(x: f64, y: f64, text: &str) -> Label {
    Label {
        at: [x, y],
        text: text.into(),
    }
}

/// Volume of the bodies the proposed part builds.
fn volume(source: &SheetSource) -> (f64, Document) {
    let part = build(&read(source).unwrap(), &Options::default()).unwrap();
    let mut document = Document::default();
    part.apply(&mut document);
    let mut model = Model::new();
    model.rebuild_all(&document);
    let states = model.states();
    let bodies = model.bodies();
    assert_eq!(bodies.len(), 1, "{states:?}");
    let v = bodies
        .values()
        .map(|b| b.mass_properties(0.01).volume)
        .sum();
    (v, document)
}

#[test]
fn a_plate_with_holes_and_a_thickness_note() {
    let mut lines = rect(100.0, 100.0, 80.0, 50.0);
    lines.push(circle(115.0, 125.0, 5.0));
    lines.push(circle(165.0, 125.0, 5.0));
    let source = SheetSource {
        lines,
        labels: vec![
            label(140.0, 92.0, "80"),
            label(92.0, 125.0, "50"),
            label(170.0, 140.0, "2×⌀10"),
            label(140.0, 80.0, "s5"),
        ],
    };
    let (v, document) = volume(&source);
    let expect = 80.0 * 50.0 * 5.0 - 2.0 * std::f64::consts::PI * 25.0 * 5.0;
    assert!((v - expect).abs() < expect * 0.01, "{v} {expect}");
    // Sketch, extrusion, two holes.
    assert_eq!(document.steps.len(), 4);
}

#[test]
fn the_numbers_win_over_the_lengths_and_the_scale_is_found() {
    // Drawn 1:2 and a little off; the numbers say 100 × 60 × 10.
    let mut lines = rect(100.0, 100.0, 50.4, 30.0);
    lines.extend(rect(100.0, 80.0, 50.4, 5.0));
    let source = SheetSource {
        lines,
        labels: vec![
            label(125.0, 95.0, "100"),
            label(92.0, 115.0, "60"),
            label(160.0, 82.0, "10"),
            label(300.0, 20.0, "1:2"),
        ],
    };
    let (v, _) = volume(&source);
    assert!((v - 60_000.0).abs() < 300.0, "{v}");
}

#[test]
fn a_turned_shaft_from_two_views() {
    // Ø20 × 30 then Ø12 × 20, seen from the side and from the end.
    let outline = [
        [0.0, -10.0],
        [30.0, -10.0],
        [30.0, -6.0],
        [50.0, -6.0],
        [50.0, 6.0],
        [30.0, 6.0],
        [30.0, 10.0],
        [0.0, 10.0],
        [0.0, -10.0],
    ];
    let mut lines: Vec<_> = outline
        .windows(2)
        .map(|w| {
            line(
                [w[0][0] + 100.0, w[0][1] + 150.0],
                [w[1][0] + 100.0, w[1][1] + 150.0],
            )
        })
        .collect();
    lines.push(circle(200.0, 150.0, 10.0));
    lines.push(circle(200.0, 150.0, 6.0));
    let source = SheetSource {
        lines,
        labels: vec![label(125.0, 130.0, "50"), label(90.0, 150.0, "⌀20")],
    };
    let (v, _) = volume(&source);
    let expect = std::f64::consts::PI * (100.0 * 30.0 + 36.0 * 20.0);
    assert!((v - expect).abs() < expect * 0.01, "{v} {expect}");
}

#[test]
fn a_bracket_of_three_views_takes_its_depth_from_the_side() {
    // An L outline 60 × 40, 25 deep.
    let at = |x: f64, y: f64| [x + 100.0, y + 150.0];
    let points = [
        at(0.0, 0.0),
        at(60.0, 0.0),
        at(60.0, 8.0),
        at(8.0, 8.0),
        at(8.0, 40.0),
        at(0.0, 40.0),
        at(0.0, 0.0),
    ];
    let mut lines: Vec<_> = points.windows(2).map(|w| line(w[0], w[1])).collect();
    lines.extend(rect(100.0, 100.0, 60.0, 25.0));
    lines.extend(rect(200.0, 150.0, 25.0, 40.0));
    let source = SheetSource {
        lines,
        labels: vec![label(213.0, 145.0, "25")],
    };
    let reading = read(&source).unwrap();
    assert_eq!(reading.views.len(), 3);
    let (v, _) = volume(&source);
    let expect = (60.0 * 8.0 + 8.0 * 32.0) * 25.0;
    assert!((v - expect).abs() < expect * 0.01, "{v} {expect}");
}

#[test]
fn a_window_in_a_plate_goes_through() {
    let mut lines = rect(0.0, 0.0, 40.0, 40.0);
    lines.extend(rect(10.0, 10.0, 20.0, 20.0));
    let source = SheetSource {
        lines,
        labels: vec![label(50.0, 0.0, "s4")],
    };
    let (v, _) = volume(&source);
    assert!((v - (1600.0 - 400.0) * 4.0).abs() < 10.0, "{v}");
}

#[test]
fn assemblies_sections_breaks_and_open_outlines_are_refused() {
    let with = |text: &str| SheetSource {
        lines: rect(0.0, 0.0, 10.0, 10.0),
        labels: vec![label(0.0, 0.0, text)],
    };
    assert_eq!(read(&with("Спецификация")).err(), Some(Refusal::Assembly));
    assert_eq!(read(&with("А-А")).err(), Some(Refusal::Section));
    assert_eq!(read(&with("Обрыв")).err(), Some(Refusal::Break));
    assert_eq!(read(&SheetSource::default()).err(), Some(Refusal::NoViews));
    let open = SheetSource {
        lines: vec![
            line([0.0, 0.0], [10.0, 0.0]),
            line([10.0, 0.0], [10.0, 10.0]),
        ],
        labels: Vec::new(),
    };
    let reading = read(&open).unwrap();
    assert_eq!(
        build(&reading, &Options::default()).err(),
        Some(Refusal::Open)
    );
}
