#![allow(clippy::unwrap_used)]

use super::brep::Spline;
use super::*;

#[test]
fn an_arc_goes_round_its_circle() {
    let arc = Spline::arc(
        [1.0, 2.0, 0.0],
        [1.0, 0.0, 0.0],
        [0.0, 1.0, 0.0],
        5.0,
        0.0,
        std::f64::consts::PI,
    );
    for i in 0..=10 {
        let p = arc.at(f64::from(i) / 10.0);
        let r = (p[0] - 1.0).hypot(p[1] - 2.0);
        assert!((r - 5.0).abs() < 1e-9, "{r}");
        assert!(p[1] >= 2.0 - 1e-9);
    }
}

#[test]
fn a_file_that_is_not_iges_is_refused_in_words() {
    assert!(to_step(b"hello").is_err());
}
