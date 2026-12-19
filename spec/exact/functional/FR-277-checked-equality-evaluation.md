---
id: FR-277
title: "Exercise checked equality through the bounded runtime consumer"
type: FR
relationships:
  - target: ix://agent-ix/filament-exact/FR-375
    type: depends_on
---
# FR-277: Exercise checked equality through the bounded runtime consumer

## Description

The runtime SHALL consume `filament_semantic_value::declaration::CheckedEquality::evaluate`
over `filament_exact::Value`. The owner evaluates the admitted operands under the caller's
`&Bounds` and `&StorageBudget`, with direct kernel bounded equality traversal.

## Behavior

RT defines no local equality evaluator or pair walker. FSV checked construction
rejects unlike static composite declarations before evaluation. The consumed kernel
relation determines the Boolean result, retains typed causes, admits workspace
before growth and observes cancellation during traversal. Runtime tests exercise
both equal and first-head-unequal depth-four admitted sequence operands and stops
on a constrained or cancelled context. No partial value is published.

## Acceptance Criteria

| ID | Criteria | Verification |
| --- | --- | --- |
| FR-277-AC-7 | For the existing bounded operand population and proof ceiling, the equality consumer returns the kernel relation for equal and first-head-unequal operands. A constrained workspace or observed cancellation retains the typed stop and releases temporary storage. | Test |
| FR-277-AC-8 | Inspection of FSV's real checked evaluation path establishes direct use of bounded kernel equality on the evaluated operands and its returned relation or typed stop. RT defines no equality evaluator or pair walker. | Inspection (TC-203) |

## Dependencies

- [FR-008](./FR-008-composite-collection-and-equality.md)
- filament-exact and filament-semantic-value own the bounded equality implementation.
