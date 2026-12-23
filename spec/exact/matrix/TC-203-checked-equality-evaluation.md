---
id: TC-203
title: "Inspect checked equality ownership"
type: TC
relationships:
  - target: ix://agent-ix/filament-contract-runtime/FR-277
    type: verifies
---
# TC-203: Inspect checked equality ownership

## Description

Inspect RT's ownership boundary for checked equality after the runtime has removed its duplicate
evaluator. FR-277-AC-7 specifies the bounded consumer evidence.

## Test Procedure

1. Inspect the locked FSV evaluator's direct call to the bounded kernel equality entry on
the evaluated operands and its use of that call's Boolean relation. Confirm RT has no local
`CheckedEquality` or pair walker (FR-277-AC-8).
2. Exercise the existing bounded operand population with equal and unequal operands, insufficient
workspace and cancellation. Verify the shared relation or original stop and temporary lease release
(FR-277-AC-7).

## Expected Results

Inspection confirms FSV directly consumes the kernel equality operation and RT defines no local
checked-equality evaluator or pair walker. Proof credit requires the actual owning proof run.
