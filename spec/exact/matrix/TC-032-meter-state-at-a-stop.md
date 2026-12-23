---
id: TC-032
title: "Preserve lazy control flow and stop cleanup"
type: TC
relationships:
  - target: ix://agent-ix/filament-contract-runtime/FR-011
    type: verifies
---
# TC-032: Preserve lazy control flow and stop cleanup

## Description

Bounded execution consumer evidence.

## Test Procedure

1. For every Boolean connective, exercise deciding left operands. Assert the expected
   completed Boolean and that the right operand is not evaluated.
2. For nondeciding left operands, assert the selected right operand runs once.
3. Return each relevant typed stop from a selected operand; assert the exact stop reaches
   the caller and no result is retained.
4. Stop an exercised operation with a limit or cancellation; verify temporary storage
   release and later admitted invocation success.

## Expected Results

FR-011-AC-3 and AC-8 preserve short circuit, no partial publication and the original stop.

## Status

PLANNED until the bounded consumer controls execute.
