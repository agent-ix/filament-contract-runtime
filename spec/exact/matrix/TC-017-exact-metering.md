---
id: TC-017
title: "Check bounded scalar admission and typed stops"
type: TC
relationships:
  - target: ix://agent-ix/filament-contract-runtime/FR-006
    type: verifies
---
# TC-017: Check bounded scalar admission and typed stops

## Description

Bounded execution consumer evidence.

## Test Procedure

1. Run a shared scalar operation whose semantic result fits its admitted limit; compare the result.
   Lower the specific limit by one unit. Check the named ValueLimit and needed information.
2. Admit near-bound operands whose result is smaller. Check actual-result semantics.
3. Provide insufficient workspace storage and distinguish the physical stop from a semantic
   value-limit refusal and allocator failure.
4. Check cancellation, including the observed cause, using the caller's shared handle.
5. Check temporary storage release on failure and successful reuse with sufficient storage.

## Expected Results

FR-006-AC-3 and AC-4 are tested at the actual consumed boundary. No stopped operation publishes a
partial value. Kernel-owned operation families and allocator controls remain the owner's evidence.

## Status

PLANNED until the bounded consumer controls execute.
