---
id: FR-011
title: "Preserve runtime operation semantics and release temporary storage at a stop"
type: FR
relationships:
  - target: ix://agent-ix/filament-contract-runtime/FR-006
    type: depends_on
  - target: ix://agent-ix/filament-specification/FR-044
    type: implements
---
# FR-011: Preserve runtime operation semantics and release temporary storage at a stop

## Description

A runtime-owned operation SHALL return the original typed semantic, limit,
physical or cancellation stop. Temporary storage leases are released when an
operation departs. No partially formed result is retained. A lazy connective
evaluates its right operand only when the left does not decide its result.
The selected right operand's stop propagates unchanged; when a result is
decided, the runtime uses the kernel's Boolean operation under the same bounds
and storage owner.

## Acceptance Criteria

| ID | Criteria | Verification |
|---|---|---|
| FR-011-AC-3 | For every connective and decided operand pair, the right operand is skipped when the left decides the completed result. A selected operand is evaluated once. | Test (TC-032) |
| FR-011-AC-8 | A selected right operand's stop propagates unchanged. There is no retained result; temporary storage is released and a later admitted invocation is independent. | Test (TC-032) |

## Dependencies

- [FR-006](./FR-006-exact-outcomes-and-accounting.md)
