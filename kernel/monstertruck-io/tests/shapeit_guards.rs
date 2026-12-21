//! Added by ShapeIt: files fuzzing found, refused instead of crashing.
#![cfg(feature = "step")]

use monstertruck_io::step::load::Table;

#[test]
fn a_curve_that_names_itself_is_refused() {
    let path = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../tests/corpus/step/regress-self-reference.step"
    );
    let Ok(bytes) = std::fs::read(path) else {
        // The kernel built outside the ShapeIt repository.
        return;
    };
    let result = Table::from_step_bytes(&bytes);
    assert!(result.is_err());
}
