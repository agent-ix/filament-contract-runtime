---
id: TC-016
title: "Inspect the exact outcome envelope and vocabulary"
type: TC
relationships:
  - target: ix://agent-ix/filament-contract-runtime/FR-006
    type: verifies
---
# TC-016: Inspect the exact outcome envelope and vocabulary

## Description

Bounded execution consumer evidence.

Exercise the actual runtime Boolean consumer using its caller's bounds and storage owner.

## Test Procedure

1. Complete true and false; assert both are completed values.
2. Exercise semantic undefinedness and a typed semantic refusal. Check the original nested reason.
3. Exercise a value-limit, physical storage denial and observed cancellation through a selected
   operation. Compare the original kernel Stop, including its bound/needed information or cause.
4. Inspect direct owner imports and match the typed stop vocabulary. Confirm no partial value
   or alternative runtime outcome-reason vocabulary.

## Expected Results

The consumer preserves value and typed stop distinctions without converting any stop to false
or losing its cause. FR-006-AC-1 and AC-3 retain direct consumer evidence.

## Status

PLANNED until the bounded consumer controls execute.
