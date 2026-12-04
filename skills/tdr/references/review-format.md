# Review document format (schema 0.1)

`tdr validate` rejects unknown keys, so spell every key as shown.

```json
{
  "schema_version": "0.1",
  "scan_id": "<scan_id from scan.json, copied exactly>",
  "decisions": [
    {
      "candidate_id": "<candidate_id from scan.json>",
      "verdict": "confirmed",
      "classification": "structural_weakness",
      "impact": "defect",
      "rationale": "docs/shipping.md states that a parcel is either in transit or delivered, never both and never neither.",
      "evidence": [
        {"kind": "domain_contract", "span": {
          "path": "docs/shipping.md", "start_byte": 120, "end_byte": 196,
          "start_line": 8, "start_column": 1, "end_line": 8, "end_column": 77}}
      ],
      "constraint": {
        "model_ref": "Parcel",
        "expr": {"op": "exactly_one", "fields": ["inTransit", "delivered"]}
      },
      "recommendation": "Replace the two flags with an enum ParcelStatus { inTransit, delivered }."
    }
  ],
  "agent_findings": []
}
```

## Verdicts and what each needs

| Verdict | `evidence` | `classification`, `impact` | Other |
|---|---|---|---|
| `confirmed` | required | required | `constraint` when the rule is supported |
| `dismissed` | required | not allowed | |
| `uncertain` | as available | required | non-empty `missing_information` |
| `not_applicable` | optional | not allowed | `rationale` says what is wrong with the candidate |

Every decision needs a non-empty `rationale`.

## Classifications

- `structural_weakness` — the type permits invalid states; no path that creates one is
  shown.
- `reachable_invalid_state` — a constructor, decoder or mutation can produce an invalid
  state. Requires `construction_path` or `mutation_path` evidence.
- `missing_valid_state` — a legitimate domain state cannot be represented.
- `incomplete_handling` — meaningful cases are not handled.
- `invariant_enforced` — the invariant holds because construction and mutation enforce
  it. Impact `improvement` or `none`, never `defect`.
- `unknown` — the kind cannot be determined.

Impact: `defect` (a real modeling bug), `improvement` (a non-blocking suggestion),
`none`.

## Evidence

`kind` is one of `domain_contract`, `documentation`, `source`, `test`, `caller`,
`construction_path`, `mutation_path`. `span.path` is relative to the scanned project,
with `/` separators and no `..`. Lines and columns start at 1; columns count characters;
`end_*` is just past the last character.

## Constraints

`model_ref` is the candidate's `model` exactly as the scan writes it. `fields` are names
from the candidate's `facts.boolean_fields`, each at most once. Operators:

- `exactly_one` — exactly one of the fields is true.
- `at_most_one` — at most one of the fields is true; none is allowed.

Constrain only the fields the evidence groups together. Fields no constraint mentions
are unconstrained. Groups of more than 10 fields are reported `unknown`.

## Agent findings

```json
{"summary": "...", "rationale": "...", "impact": "improvement", "evidence": [ ... ]}
```
