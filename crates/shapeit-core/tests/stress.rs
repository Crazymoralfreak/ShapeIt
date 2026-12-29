//! Long chains of operations on random shapes: whatever the input, an
//! operation answers or refuses, and never panics (MY-82 rule 27, Д-33).
//! Run with `cargo test --release -p shapeit-core --test stress --
//! --ignored`.

#![allow(clippy::unwrap_used, clippy::panic)]

use std::time::Duration;

use shapeit_core::isolate::{self, Cancel};
use shapeit_core::{Body, Boolean, EdgeProfile, ErrorKind, Primitive};

struct Dice(u64);

impl Dice {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }

    /// A round number of millimetres from `low` to `high`: round numbers
    /// make the faces that touch and the edges that coincide.
    fn size(&mut self, low: i64, high: i64) -> f64 {
        (low + (self.next() % (high - low + 1) as u64) as i64) as f64
    }

    fn shape(&mut self) -> (Primitive, [f64; 3]) {
        let at = [
            self.size(-2, 2) * 5.0,
            self.size(-2, 2) * 5.0,
            self.size(-1, 1) * 5.0,
        ];
        let primitive = match self.next() % 4 {
            0 => Primitive::Box {
                size: [
                    self.size(1, 6) * 5.0,
                    self.size(1, 6) * 5.0,
                    self.size(1, 6) * 5.0,
                ],
            },
            1 => Primitive::Cylinder {
                radius: self.size(1, 4) * 2.5,
                height: self.size(1, 6) * 5.0,
            },
            2 => Primitive::Sphere {
                radius: self.size(1, 4) * 2.5,
            },
            _ => Primitive::Torus {
                major: self.size(3, 5) * 5.0,
                minor: self.size(1, 2) * 2.5,
            },
        };
        (primitive, at)
    }
}

#[test]
#[ignore = "takes minutes"]
fn random_operations_never_panic() {
    let mut panics = Vec::new();
    for seed in 1..=400_u64 {
        let mut dice = Dice(seed.wrapping_mul(0x9e37_79b9_7f4a_7c15) | 1);
        let (first, at) = dice.shape();
        let Ok(mut body) = first.build(at) else {
            continue;
        };
        for step in 0..4 {
            let (other, at) = dice.shape();
            let (min, max) = body.bounding_box();
            let point = [0, 1, 2]
                .map(|i| [min[i], (min[i] + max[i]) / 2.0, max[i]][(dice.next() % 3) as usize]);
            let amount = dice.size(1, 6) * 0.5;
            let which = dice.next() % 9;
            let input = body.clone();
            let outcome = isolate::run(Duration::from_secs(20), &Cancel::new(), move || {
                let tool = || other.build(at);
                let made: shapeit_core::Result<Body> = match which {
                    0 => input.boolean(Boolean::Union, &tool()?),
                    1 => input.boolean(Boolean::Difference, &tool()?),
                    2 => input.boolean(Boolean::Intersection, &tool()?),
                    3 => input.fillet(&[point], amount, EdgeProfile::Round, amount + 2.0),
                    4 => input.fillet(&[point], amount, EdgeProfile::Chamfer, amount + 2.0),
                    5 => input.shell(&[point], amount, 2.0),
                    6 => input.offset_faces(&[point], amount - 1.0, 2.0),
                    7 => input.delete_faces(&[point], 2.0),
                    _ => input.split(point, [1.0, amount, 0.5]).map(|(a, _)| a),
                };
                let made = made?;
                made.mesh(0.2);
                Ok(made)
            });
            match outcome {
                Ok(made) => body = made,
                Err(e) if e.kind == ErrorKind::Crashed => {
                    panics.push(format!("seed {seed} step {step} op {which}: {}", e.detail));
                    break;
                }
                Err(_) => {}
            }
        }
    }
    assert!(panics.is_empty(), "{}", panics.join("\n"));
}
