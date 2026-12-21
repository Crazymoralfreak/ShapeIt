# The geometry kernel of ShapeIt

A fork of [monstertruck](https://github.com/virtualritz/monstertruck)
(Apache-2.0), which is itself a fork of
[truck](https://github.com/ricosjp/truck) (Apache-2.0). The trial that chose
it is in [`docs/kernel-probe.md`](../docs/kernel-probe.md).

- **Upstream:** monstertruck `467ac2f50bdca4dd75c6f3d220909443d8853d04`
  (23 November 2026).
- **Taken:** `monstertruck-{assembly, core, derive, fillet, geometry,
  healing, io, mesh, meshing, modeling, solid, topology, traits}`, with
  `LICENSE`, `CHANGELOG.md` and `TRUCK-PARITY.md`.
- **Left out:** the GPU renderer (`-gpu`, `-render`: ShapeIt draws with its
  own viewport), `-wasm`, the `monstertruck` umbrella crate, the retired
  `-step` re-export, and the IGES fixture `robot-rodney.igs`, which has no
  licence to redistribute.
- **Changed:** crates are `publish = false`; `homepage` is dropped from the
  manifests; the nightly `rust-toolchain.toml` and workspace dependencies of
  the dropped crates are gone. Every file ShapeIt changes gets a line
  saying so at its top, and this list grows:
  - `monstertruck-geometry/tests/circle.rs`: the two "honors hint" tests
    compare with `TOLERANCE`, not `TOLERANCE²`; the search is accurate to
    about 1e-12 near t = π and failed at random.
  - `monstertruck-io/src/step/load/guards.rs` (new) and `Table::from_step`:
    a STEP file is refused if its parentheses nest deeper than 64 levels or
    its references loop or chain deeper than 200, instead of overflowing
    the stack; integers, entity numbers and exponents longer than 18 digits
    are refused before the `step-p21` parser panics on them; a file without
    a DATA section is an error, not a panic. Found by fuzzing
    (`tests/corpus/step/regress-*.step`).
  - `step-p21/` (new): a copy of
    [step-p21](https://github.com/virtualritz/step-p21) 0.1.1 (Apache-2.0),
    the STEP reader monstertruck uses, taken from crates.io without its
    tests (they need crates that were not published). In
    `src/tables.rs` a reference to a value or a constant (`@1`, `#NAME`)
    is an error instead of `unimplemented!`, and in `src/ast/de/subsuper.rs`
    a value without its key is an error instead of `unreachable!`. Found by
    fuzzing (`tests/corpus/step/regress-not-an-entity-reference.step`).
    The whole copy is formatted with rustfmt, since `cargo fmt --all` in
    the ShapeIt workspace reaches it; that changes no behaviour.
  - `monstertruck-traits/src/algo/surface/division_budget_tests.rs`: the
    work-meter test checks the process-wide totals with `>=`; other tests
    running beside it add to them, and it failed at random.

## A workspace of its own

`kernel/Cargo.toml` is a separate workspace, so the crates keep their
upstream manifests and lints. ShapeIt depends on them by path. `cargo fmt`,
`clippy` and `test` of the ShapeIt workspace do not touch the kernel; CI
tests it on its own:

```
cargo test --workspace --locked --manifest-path kernel/Cargo.toml
```

## Test models

Many kernel tests read the models of
[resources4truck](https://github.com/ricosjp/resources4truck). They are not
in this repository: the models come without a licence that allows passing
them on. Fetch them for the tests:

```
git clone https://github.com/ricosjp/resources4truck kernel/resources
git -C kernel/resources checkout 9bf9de1426c5fc2f2b8d63f501dca0d3c53ebd91
```

`kernel/resources/` is ignored by git.

## Keeping up with upstream

Like monstertruck with truck, we do not merge: useful upstream commits are
ported one by one, with the upstream SHA in the commit message, and checked
with the kernel tests and `shapeit-kernel-probe`.
