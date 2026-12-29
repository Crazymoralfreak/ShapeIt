#![allow(clippy::unwrap_used)]

use super::*;

/// `x[a] - x[b] - d`.
struct Diff {
    vars: [usize; 2],
    d: f64,
}
impl Equation for Diff {
    fn vars(&self) -> &[usize] {
        &self.vars
    }
    fn eval(&self, x: &[f64]) -> f64 {
        x[self.vars[0]] - x[self.vars[1]] - self.d
    }
}

/// `x[a] - v`, with a weight.
struct Value {
    vars: [usize; 1],
    v: f64,
    w: f64,
}
impl Equation for Value {
    fn vars(&self) -> &[usize] {
        &self.vars
    }
    fn eval(&self, x: &[f64]) -> f64 {
        x[self.vars[0]] - self.v
    }
    fn weight(&self) -> f64 {
        self.w
    }
}

/// Distance between points (x0,y0) and (x1,y1) is `d`.
struct Distance {
    vars: [usize; 4],
    d: f64,
}
impl Equation for Distance {
    fn vars(&self) -> &[usize] {
        &self.vars
    }
    fn eval(&self, x: &[f64]) -> f64 {
        let [a, b, c, d] = self.vars;
        (x[c] - x[a]).hypot(x[d] - x[b]) - self.d
    }
}

fn fix(v: usize, value: f64) -> Value {
    Value {
        vars: [v],
        v: value,
        w: 1.0,
    }
}

#[test]
fn a_defined_system_solves_with_no_freedom() {
    let a = fix(0, 2.0);
    let b = Diff {
        vars: [1, 0],
        d: 3.0,
    };
    let s = solve(&[0.0, 0.0], &[&a, &b], Options::default());
    assert!(s.solved);
    assert!((s.x[0] - 2.0).abs() < 1e-9 && (s.x[1] - 5.0).abs() < 1e-9);
    assert_eq!(s.dof, 0);
    assert_eq!(s.free, vec![false, false]);
}

#[test]
fn freedom_is_counted_per_variable() {
    // x1 - x0 = 3: one freedom, both variables can move; x2 is unread.
    let b = Diff {
        vars: [1, 0],
        d: 3.0,
    };
    let s = solve(&[0.0, 0.0, 7.0], &[&b], Options::default());
    assert!(s.solved);
    assert_eq!(s.dof, 2);
    assert_eq!(s.free, vec![true, true, true]);
    assert_eq!(s.x[2], 7.0, "untouched");
}

#[test]
fn a_circle_of_points_moves_as_little_as_it_must() {
    // A point at distance 5 from a fixed origin, starting at (3, 3).
    let (ox, oy) = (fix(0, 0.0), fix(1, 0.0));
    let d = Distance {
        vars: [0, 1, 2, 3],
        d: 5.0,
    };
    let s = solve(&[0.0, 0.0, 3.0, 3.0], &[&ox, &oy, &d], Options::default());
    assert!(s.solved);
    // Along the ray it started on, not anywhere on the circle.
    assert!((s.x[2] - s.x[3]).abs() < 1e-6, "{:?}", s.x);
    assert_eq!(s.dof, 1);
    assert_eq!(s.free, vec![false, false, true, true]);
}

#[test]
fn conflicts_are_named_and_other_parts_still_solve() {
    let a = fix(0, 1.0);
    let b = fix(0, 2.0);
    let c = Diff {
        vars: [2, 1],
        d: 4.0,
    };
    let s = solve(&[0.0, 0.0, 0.0], &[&a, &b, &c], Options::default());
    assert!(!s.solved);
    assert_eq!(s.conflicting, vec![0, 1]);
    assert!(
        (s.x[2] - s.x[1] - 4.0).abs() < 1e-9,
        "the other part solved"
    );
}

#[test]
fn redundant_but_consistent_equations_are_not_conflicts() {
    let a = fix(0, 1.0);
    let b = fix(0, 1.0);
    let s = solve(&[0.0], &[&a, &b], Options::default());
    assert!(s.solved);
    assert_eq!(s.redundant, 1);
    assert_eq!(s.dof, 0);
}

#[test]
fn a_pull_moves_free_variables_but_not_held_ones() {
    // x1 - x0 = 3, x0 fixed at 0; pull x1 to 10: it cannot go.
    // x3 - x2 = 3 with x2 free; pull x3 to 10: the pair slides.
    let held = fix(0, 0.0);
    let d0 = Diff {
        vars: [1, 0],
        d: 3.0,
    };
    let pull0 = Value {
        vars: [1],
        v: 10.0,
        w: 1e-3,
    };
    let d1 = Diff {
        vars: [3, 2],
        d: 3.0,
    };
    let pull1 = Value {
        vars: [3],
        v: 10.0,
        w: 1e-3,
    };
    let s = solve(
        &[0.0, 3.0, 0.0, 3.0],
        &[&held, &d0, &pull0, &d1, &pull1],
        Options::default(),
    );
    assert!(s.solved, "{s:?}");
    assert!((s.x[1] - 3.0).abs() < 1e-7, "{:?}", s.x);
    assert!(
        (s.x[3] - 10.0).abs() < 1e-3 && (s.x[2] - 7.0).abs() < 1e-3,
        "{:?}",
        s.x
    );
    assert!(s.conflicting.is_empty());
}

#[test]
fn a_hundred_equations_solve_fast() {
    // A chain of 50 points 2 apart along a line, from a fixed start.
    let n = 100;
    let mut eqs: Vec<Box<dyn Equation>> = vec![Box::new(fix(0, 0.0)), Box::new(fix(1, 0.0))];
    for i in 0..49 {
        let (ax, ay, bx, by) = (2 * i, 2 * i + 1, 2 * i + 2, 2 * i + 3);
        eqs.push(Box::new(Diff {
            vars: [by, ay],
            d: 0.0,
        }));
        eqs.push(Box::new(Distance {
            vars: [ax, ay, bx, by],
            d: 2.0,
        }));
    }
    let x: Vec<f64> = (0..n)
        .map(|i| if i % 2 == 0 { i as f64 * 0.9 } else { 0.3 })
        .collect();
    let refs: Vec<&dyn Equation> = eqs.iter().map(|e| e.as_ref()).collect();
    // NFR 5.1.1 asks for 50 ms with 100 constraints. Timing means something
    // only in a release build, which the budget job runs; the best of three,
    // as the runners are shared.
    let mut best = std::time::Duration::MAX;
    for _ in 0..3 {
        let started = std::time::Instant::now();
        let s = solve(&x, &refs, Options::default());
        best = best.min(started.elapsed());
        assert!(s.solved);
    }
    if !cfg!(debug_assertions) {
        assert!(best.as_millis() < 50, "{best:?}");
    }
}

proptest::proptest! {
    #[test]
    fn any_start_reaches_a_fixed_distance(x0 in -100.0..100.0f64, y0 in -100.0..100.0f64, d in 0.5..50.0f64) {
        proptest::prop_assume!(x0.hypot(y0) > 1e-3);
        let (ox, oy) = (fix(0, 0.0), fix(1, 0.0));
        let dist = Distance { vars: [0, 1, 2, 3], d };
        let s = solve(&[0.0, 0.0, x0, y0], &[&ox, &oy, &dist], Options::default());
        proptest::prop_assert!(s.solved);
        proptest::prop_assert!((s.x[2].hypot(s.x[3]) - d).abs() < 1e-6);
    }
}
