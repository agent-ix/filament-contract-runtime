---
id: TC-031
title: "Observe cancellation through runtime operation boundaries"
type: TC
relationships:
  - target: ix://agent-ix/filament-contract-runtime/FR-010
    type: verifies
---
# TC-031: Observe cancellation through runtime operation boundaries

## Description

Bounded execution consumer evidence.

## Test Procedure

1. Cancel the invocation handle before a selected runtime operation. Assert the original
   cancellation cause without a completed value.
2. Arrange deterministic cancellation after entry into an exercised nested operation. Assert
   the same cause reaches the caller, no subsequent selected operation runs, and temporary
   reservations are released.
3. Re-execute with an uncancelled, sufficiently bounded context. Confirm normal completion.

## Expected Results

FR-010-AC-1 and AC-6 preserve cancellation, original cause, and absence of partial values or
later selected work. The invocation does not replace the handle with a fresh one.

## Status

PLANNED until the bounded consumer controls execute.
