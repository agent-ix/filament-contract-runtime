---
id: TC-194
title: "Apply checked functions with bounded explicit frames"
type: TC
relationships:
  - target: ix://agent-ix/filament-contract-runtime/FR-273
    type: verifies
---
# TC-194: Apply checked functions with bounded explicit frames

## Description

Exercise checked-package application through the shared bounds and storage context.
RT evidence: `tests/exact_function_application.rs`; identity-dependent cases remain in
filament-integration TC-096.

## Test Procedure

1. Admit a package under CheckMode::Linked, apply a well-typed call and standalone expression;
   reject unsupported checking mode.
2. Exercise the four input refusal variants. Verify arity first, then argument kinds and
   references in parameter order; no body runs on refusal.
3. Exercise nested argument expressions; confirm left then right then enclosing body.
   A standalone literal root runs without a child call.
4. Apply an expression checked against another package, a missing checked child name,
   and direct host re-entry. Assert each typed invariant cause and no nested body effects.
5. Run a decreasing function at depths 1, 128 and 4,096 on a 64 KiB native stack.
   Assert at most one active body transition and that child results resume the intended parent.
6. Run a chain of 64 owner-admitted frames. With the exact live storage needed, assert its
   result. With one byte below the required frame/state storage, assert the typed storage
   stop before the next state is created, no later transition and full temporary lease release.
   Retry with sufficient storage and assert the same result and static totality.
7. Cancel after entry during an argument or a nested child invocation. Check the actual cause,
   no subsequent argument or enclosing body execution, no parent resumption, and lease release.
8. Request malformed child arguments; verify typed rejection and no child body.
9. Verify that a generated state and its suspended owner retain live locals and child-result
   destinations under the bounded context. Inspect that scheduler transitions return to one loop.
10. After AD-004 step 5, run admitted checked inputs and generated resumable bodies through
    the consumed no_std evaluation leaf. Compare semantic outcome, refusal, location and ordered
    loss with the FSL reference. Exercise nonempty Decimal, IeeeFlags and IeeeExact losses.
    A stop at an executed node preserves its location. Stop before the root executes and check
    no node location or losses. Completed evaluations have no stop location.
11. On a 512 KiB native stack, run checked and generated count(100000) with sufficient frame
    state storage, one below needed storage, then sufficient storage again. Check matching
    successful semantic results, a typed storage stop, temporary lease release and successful retry.
17. For FR-273-AC-14, RT-local tests validate identity-free ordinary and nested declared
    types through both package admission and standalone-expression checking. Include nested
    populations and IEEE-bearing set/bag elements; compare semantic cause, location and
    declaration order. The linked `filament-integration` consumer PR adds unknown-composite
    controls using identities obtained from a genuine producer-admitted package, preserving
    first-refusal order without RT-minted identity fixtures or RT dependencies on FSL or IR.
    In RT's dedicated failing-allocator binary, construct fixtures before arming denial and
    deny an actual shared type-check worklist allocation separately at the package parameter,
    package result, expression parameter and expression result calls. Assert the typed native
    cause and its owner request information, no checked output, and the absence of any partial result.
    Inspect the prepared diagnostic capacity and location to verify that refusal projection
    allocates no storage. Retry the same fixture with allocation enabled. Separately project
    owner physical allocation, capacity and workspace stops with distinct request information; assert
    their native distinction and no configured ceiling, without counting those projection
    controls as real allocator denials.


## Expected Results

Checked input refusal, checked-invariant causes, source locations and ordered losses retain
their meaning. Explicit frames admit live storage before creation. Nested cancellation or a
resource stop exposes no partial value, releases suspended state, and runs no later continuation.
Deep successful execution uses the shared bounded context without native recursion.

## Status

PLANNED for revised bounded consumer evidence and the deferred FSL-owned evaluation leaf.
