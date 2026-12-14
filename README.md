# TDR — Type-Driven Review

TDR reviews how Swift, Rust and Kotlin data models represent domain states. It finds
types that allow states the domain forbids, such as two Boolean flags that should never
both be true.

It has two parts:

- **`tdr`**, a deterministic command-line tool. It parses source, lists candidates, checks
  review decisions, and counts the invalid states of a constraint you state.
- **The `tdr` agent skill** (`skills/tdr/`). It tells an agent such as Claude Code how to
  run `tdr`, decide each candidate from evidence, and report the results.

The CLI is useful alone; the skill only calls it.

> **Status: early (0.1).** One rule, TDR001, is implemented. On its first evaluation case
> the skill passed 54 of 54 blind runs by an AI reviewer, in Swift, Rust and Kotlin. One
> case is a small sample: expect false positives and gaps.

## Example

```swift
struct Parcel {
    let isInTransit: Bool
    let isDelivered: Bool   // can a parcel be both?
}
```

`tdr scan` lists `Parcel` as a candidate over `isInTransit` and `isDelivered`. If the
domain says a parcel is exactly one of the two, `tdr verify` with that constraint reports 2 of the 4
combinations as invalid: both `true` and both `false`. A better model is an enum:

```swift
enum ParcelState { case inTransit, delivered }
```

## Install

Needs a Rust toolchain (the version pinned in `rust-toolchain.toml` is installed
automatically by `rustup`) and a C compiler for the parsers.

```bash
cargo install --path crates/tdr-cli
```

Check it:

```bash
tdr --version
```

## Use the CLI

```bash
tdr scan path/to/project --format json --output scan.json
```

```bash
tdr verify --scan scan.json --constraint '{"model_ref": "Parcel", "expr": {"op": "exactly_one", "fields": ["isInTransit", "isDelivered"]}}'
```

| Command | What it does |
|---|---|
| `tdr scan` | Lists candidates, every file's parse status and what was not analyzed. Never modifies or runs the project. |
| `tdr validate` | Checks a review (`review.json`) against its scan: every candidate decided, evidence well formed. |
| `tdr verify` | Computes the invalid combinations of a constraint (`exactly_one`, `at_most_one`), with example states. |

Exit codes: `0` done, `1` a failed check, `2` an error (unreadable input), `3` incomplete
under `--strict` (for example, a file that could not be parsed).

## Use the skill

1. Install `tdr` (see [Install](#install)) and check that `tdr --version` works.
2. Copy the skill to where your agent finds skills. For Claude Code, in one project:

   ```bash
   cp -R skills/tdr your-project/.claude/skills/tdr
   ```

   Or copy it to `~/.claude/skills/tdr` to use it in every project.
3. Start a new agent session in your project and ask:

   > Review the data models in this project with TDR.

The agent scans the project, decides each candidate from evidence in the code and docs,
and reports confirmed, dismissed and uncertain findings with their evidence. It does not
change your project; it writes its files (`scan.json`, `review.json`, `validation.json`,
`verification.json`) to a separate output directory.

The verdicts are validated by blind evaluation on one case so far, so treat them as
suggestions to check.

## Rules

| Rule | Finds |
|---|---|
| TDR001 | A struct or class with two or more stored Boolean fields: independent flags that may stand for mutually exclusive states. |

## Known limitations

- Types come from syntax only; there is no compiler type inference. A Swift or Kotlin
  property without a written type counts as Boolean only when it is initialized with
  `true` or `false`.
- Kotlin destructuring and Swift tuple-pattern properties are listed as
  `unsupported_syntax`, not analyzed.
- Kotlin one-line class bodies (`class A { val x: Int = 1 }`) are reported as parse
  errors by the current grammar, and the class is skipped.
- Swift: in `let a: Bool, b: Bool` only `a` is read; types nested in an `extension` are
  not named after the extended type.
- Rust: modules in other files are not resolved; tuple structs are not read.
- Kotlin scripts (`.kts`) are listed as unsupported.

A scan says what it could not analyze; it never claims that no findings means correct
code.

## Tests

The tests here use small neutral examples. Tests on TDR's evaluation cases stay private:
an AI reviewer is scored blind on those cases, and the score should show that the skill
helps review real code, not that the reviewer has seen the answers.

## License

Licensed under the [Apache License 2.0](LICENSE).
