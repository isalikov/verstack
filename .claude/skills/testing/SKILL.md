---
name: testing
description: What deserves a test in Verstack, what does not, and how to run checks without a heavy load on the laptop. Use before you write a test or run builds and test suites.
---
# Testing

A test must fail on a mistake that somebody can really make, and that nothing else shows. Before you write a test, name that mistake. If you cannot, do not write the test.

## Test

- **The text engine.** Edits, undo, anchors, conversion between UTF-8 and UTF-16. One property test with random edits is better than many examples.
- **The data of the user.** Saving, a file that changed on disk, an undo over many files.
- **Contracts with programs that we do not control.** Messages of language servers and debuggers, broken answers, a server that stops.
- **A defect that happened.** One test, at the lowest level that shows it.

## Do not test

- getters, constructors, derives, constants, exact wording;
- the behaviour of GPUI, tree-sitter or other libraries;
- colours and layout: run the application and look;
- the same path two times, at two levels;
- our own code through mocks of our own code.

One behaviour has one test, through the public interface. A test does not sleep and does not use the network. If a test needs more than one second, make it smaller or make it a benchmark. Delete a test that no longer guards anything.

## Run

While you work, check only the crate that you change:

```bash
scripts/heavy cargo clippy -p <crate> --all-targets
scripts/heavy cargo test -p <crate> [name]
```

- The lead runs `mise run check` once before a push. Agents do not run it.
- Do not run a suite again if nothing that it covers has changed.
- Do not build a copy of the repository into the same `target`. Cargo then takes old code of the copy for new, and a program or a check can use it.
- Cargo 1.101 keeps built crates in `target/debug/build`. There is no `target/debug/deps`, and this does not mean that GPUI must compile again.
- Benchmarks are not a part of `check`. Run them only to answer a question about speed.
- Build the application with `scripts/heavy cargo build`, then start the binary from `target/debug`. `cargo run` under `scripts/heavy` holds the queue until the window closes.
