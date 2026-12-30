---
id: interface_008
title: "Exact scalar operations and lossless operating stops"
type: interface
relationships:
  - target: ix://agent-ix/filament-contract-runtime/interface_003
    type: references
  - target: ix://agent-ix/filament-contract-runtime/FR-006
    type: references
---
# [interface-008] Exact scalar operations and lossless operating stops

## Contract

```yaml
name: MonitorScalarOperations
ownership: filament-contract-runtime
feature: exact
associated_types: [Operation, StepBudget, StepResourceStop]
operations:
  - name: execute_integer_operation
    inputs: [program, budget]
    output: Value
    semantics: execute the shared exact integer operation under explicit native operating limits
invariants:
  - integer values are mathematical integers rather than host-width counters
  - the shared leaf owns arithmetic, ordering and semantic bounds; Runtime owns workspace admission
  - native operating and cancellation stops remain distinct from temporal verdicts
  - the original typed kernel stop and source site are retained
```

## Operations

### execute_integer_operation

The closed ordinary capabilities `IntegerAdd { left, right }`,
`IntegerSubtract { left, right }`, `IntegerMultiply { left, right }`,
`IntegerNegate { value }`, and `IntegerOrder { operator, left, right }` carry
resolved expression addresses. `operator` is the shared exact `OrderingOperator`.
Binary operands evaluate left before right; unary operands evaluate once.
Arithmetic delegates to `evaluate_integer_arithmetic` with the declared result
interval, if any. Ordering delegates to `order_numbers`. No host-width arithmetic
or independent numeric evaluator substitutes for either operation.

Each `StepBudget` supplies `scalar: ValueLimits`. Every selected scalar operation uses
shared `&Bounds` with the actual invocation cancellation handle. Operations that retain
computed values also use the invocation `&StorageBudget`; scalar arithmetic and ordering
use the Exact kernel's bounds-only APIs. Inactive branches perform no scalar operation.
Value limits and any physical storage/allocator stops retain their original kernel Stop in
the resource channel; a cancellation observed at a kernel poll preserves its cause in the
cancellation channel. Semantic failures retain their original typed cause and source site
as terminal executor invariant evidence. Native kernel stops cannot become values or
property verdicts. No partial value is exposed.

Computed values use canonical shared `Value` storage, not a second scalar model.
Their live addresses consume scratch. A resource or cancellation stop releases invocation
scratch and commits no state or input; later invocation can reuse the machine.
Program semantic capacities, State schema, root bindings, static function
identity and temporal outcome kinds are unchanged.

| Param | Type | Multiplicity | Constraints |
| --- | --- | --- | --- |
| program | Program | 1..1 | |
| budget | StepBudget | 1..1 | |

Returns: Value[1..1]

## Features

| Feature | Kind |
| --- | --- |
| execute_integer_operation | operation |

## Acceptance Criteria

| ID | Criteria | Verification |
| --- | --- | --- |
| interface-008-AC-1 | Arithmetic and all four order relations agree with independent exact expectations, including integers beyond host width and bounded result refusal. | Test |
| interface-008-AC-2 | Selected scalar operations share the actual value bounds and cancellation handle; operations that retain computed values share the invocation storage owner. Inactive branches do no work. Value-limit and applicable storage denials retain original typed kernel stops and source evidence; cancellation observed at a kernel poll retains its cause. No stop exposes a value or temporal verdict. Semantic failures remain terminal with their typed cause/site. | Test |
| interface-008-AC-3 | Computed values consume scratch; ordinary interpreter stops retain their exact units, and a stopped invocation cannot commit state or contaminate later execution. | Test |
