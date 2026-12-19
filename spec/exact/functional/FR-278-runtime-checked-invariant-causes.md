---
id: FR-278
title: "Emit typed checked-invariant causes at runtime producer sites"
type: FR
relationships:
  - target: ix://agent-ix/filament-exact/FR-369
    type: depends_on
---
# FR-278: Emit typed checked-invariant causes at runtime producer sites

## Description

Every runtime checked-invariant producer SHALL emit the precise shared filament-exact `CheckedInvariantCause` assigned to its condition, retaining nested `IllTypedCause` payloads.

## Inputs

- Checked package, function, collection, composite, equality and quantity operations in runtime.

## Outputs

- Typed kernel stops at the existing stop boundary.

## Behavior

The runtime SHALL use the filament-exact FR-369 cause table for the producer sites it owns. No producer SHALL flatten a typed nested cause to a message. Value-limit, cancellation and physical storage stops retain their own typed causes. FR-278-AC-1 covers the RT function producer controls and carrier shape; the explicit frame and storage behavior is owned by RT FR-273.

## Acceptance Criteria

| ID | Criteria | Verification |
| --- | --- | --- |
| FR-278-AC-1 | Unknown checked function, foreign checked expression and direct host package re-entry return `UnknownCheckedFunction`, `ForeignCheckedExpression` and `PackageReentry` respectively. The runtime uses explicit frames under FR-273 and preserves value-limit, storage and cancellation stops as their typed kernel variant. | Test |

## Dependencies

- [filament-exact FR-369](ix://agent-ix/filament-exact/FR-369) owns the shared cause vocabulary.
- [filament-semantic-value FR-122](ix://agent-ix/filament-semantic-value/FR-122) owns checked equality producer causes under AC-1 and AC-4.
- [IR-878](https://linear.app/agent-ix/issue/IR-878) tracks the owner allocation.

## Status

PARTIAL: FR-278-AC-1 has direct tags on the retained TC-194 function controls
for foreign expressions, missing children, host re-entry, invalid child arguments,
explicit-frame storage admission failures and cancellation. The kernel API consumer
checks the shared vocabulary; a vocabulary inspection does not replace native failure evidence.

The deferred evaluator cutover is unchanged.
