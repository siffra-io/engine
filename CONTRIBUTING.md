# Contributing

Thank you for helping. A few things to know first:

- The engine's behaviour is set by [engine/SPEC.md](engine/SPEC.md) and
  [FORMULAS.md](FORMULAS.md). Every rule has a number, and the code cites it.
  A change that alters a rule starts as an issue, so we can agree on the rule
  first.
- Before you open a pull request, run in `engine/` (and `importer/` if you
  changed it):

  ```sh
  cargo fmt --check
  cargo clippy --all-targets -- -D warnings
  cargo test
  ```

  and in `js/`, if you changed it: `pnpm install && pnpm test`.
- To raise the Rust version, change `channel` in `rust-toolchain.toml` and fix
  what the new Clippy finds, in a pull request of its own.
- Every public item has a doc comment, and every `unsafe` block says why it
  is sound. The linters enforce both.
- `.grid` golden files in `engine/tests/files/` never change: a format change
  adds a new version and an upgrade step.
- By contributing, you agree that your contribution is licensed under the
  Apache License 2.0, as the rest of this repository is.
