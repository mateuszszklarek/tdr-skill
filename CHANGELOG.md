# Changelog

The `tdr` CLI and the `tdr` skill are released together under one version.

## 0.1.1 — 2026-12-14

- The skill tells the agent to run each `tdr` command on its own (no `cd`, `&&`, `;`,
  pipes or shell variables) and to rerun a refused command, so it works where only
  `tdr` commands are allowed.
- `tdr validate` and `tdr verify` look candidates up by ID instead of searching the list
  for each decision, so large reviews no longer slow down quadratically. Output is
  unchanged.
- The skill passed blind evaluation on TDR001's first case: 54 of 54 runs.

## 0.1.0 — 2026-12-04

First public version.

- `tdr scan`, `tdr validate` and `tdr verify` for Swift, Rust and Kotlin.
- One rule, TDR001: a struct or class with two or more stored Boolean fields, which may
  stand for mutually exclusive states.
- `verify` supports the `exactly_one` and `at_most_one` constraints.
- A scan reports what it could not analyze: unsupported files, parse errors and
  unsupported syntax (Kotlin destructuring, Swift tuple-pattern properties).
- The `tdr` agent skill: scan, decide each candidate from evidence, validate and verify.
  Its verdicts are not yet validated by blind evaluation.
