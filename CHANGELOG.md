# Changelog

The `tdr` CLI and the `tdr` skill are released together under one version.

## 0.1.0 — unreleased

First public version.

- `tdr scan`, `tdr validate` and `tdr verify` for Swift, Rust and Kotlin.
- One rule, TDR001: a struct or class with two or more stored Boolean fields, which may
  stand for mutually exclusive states.
- `verify` supports the `exactly_one` and `at_most_one` constraints.
- A scan reports what it could not analyze: unsupported files, parse errors and
  unsupported syntax (Kotlin destructuring, Swift tuple-pattern properties).
- The `tdr` agent skill: scan, decide each candidate from evidence, validate and verify.
  Its verdicts are not yet validated by blind evaluation.
