---
id: FR-010
title: "Propagate cancellation through selected runtime operations"
type: FR
relationships:
  - target: ix://agent-ix/filament-contract-runtime/FR-006
    type: depends_on
  - target: ix://agent-ix/filament-specification/NFR-071
    type: implements
---
# FR-010: Propagate cancellation through selected runtime operations

## Description

When a selected operation is cancelled, the runtime shall propagate the original
cause through the shared kernel stop. Tests may cancel the invocation's handle
deterministically before an operation or after entry. The operation shall
publish no partial value or later selected work and release its temporary leases.
A separate invocation with an admitted context may execute successfully.

## Acceptance Criteria

| ID | Criteria | Verification |
|---|---|---|
| FR-010-AC-1 | Cancellation at an exercised runtime-owned operation reaches the caller as the kernel's typed cancellation cause, without a partial result, later selected work or leaked temporary storage. | Test (TC-031) |
| FR-010-AC-6 | The same invocation handle is used for nested operations. Deterministic cancellation after entry observes the requested cause without replacing the handle or translating it into a semantic failure. | Test (TC-031) |

## Dependencies

- [FR-006](./FR-006-exact-outcomes-and-accounting.md)
