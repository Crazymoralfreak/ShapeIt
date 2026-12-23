//! Annotations of a model go into the STEP file and do not spoil it.
#![allow(clippy::unwrap_used, clippy::panic)]

use shapeit_core::Primitive;
use shapeit_core::exchange::{read_step, with_notes, write_step};

#[test]
fn notes_are_written_with_the_part() {
    let body = Primitive::Box {
        size: [10.0, 20.0, 30.0],
    }
    .build([0.0; 3])
    .unwrap();
    let plain = write_step(&[&body], "block").unwrap();
    let notes = [
        ([1.0, 2.0, 30.0], "Ra 1.6".to_owned()),
        ([0.0; 3], "Фаска 'по месту'".to_owned()),
    ];
    let text = with_notes(plain.clone(), &notes);
    assert!(text.contains("DESCRIPTIVE_REPRESENTATION_ITEM('text', 'Ra 1.6')"));
    assert!(text.contains(r"\X2\04240430"), "Cyrillic is UTF-16");
    assert!(text.contains("''"), "a quote is doubled");
    assert!(text.is_ascii());
    assert_eq!(text.matches("SHAPE_ASPECT(").count(), 2);
    // Every id is written once, and the part still reads.
    let ids: Vec<&str> = text
        .lines()
        .filter(|l| l.starts_with('#'))
        .filter_map(|l| l.split_once(' ').map(|p| p.0))
        .collect();
    let unique: std::collections::HashSet<&&str> = ids.iter().collect();
    assert_eq!(unique.len(), ids.len());
    let back = read_step(text.as_bytes()).unwrap();
    assert!((back.bodies[0].mass_properties(0.01).volume - 6000.0).abs() < 1e-6);
    assert_eq!(with_notes(plain.clone(), &[]), plain);
}
