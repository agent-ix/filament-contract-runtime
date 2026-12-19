---
id: TM-001
title: "Exact subsystem test matrix"
type: TestMatrix
---

# Exact subsystem test matrix

The producer-origin RT consumer cases removed by IR-1162 run in
[`filament-integration` TC-096](https://github.com/agent-ix/filament-integration/pull/31).
Its `producer_origin_identity`, `producer_origin_quantity_residual`,
`producer_origin_equality`, and `producer_origin_function` test targets obtain
identities from a live FSL checked-package producer and the IR reader. The PR's
moved-symbol map names each restored assertion and its observed result. The
RT source inspection `tc_033_rt_does_not_construct_semantic_identities` remains
here. Rows below retain 🚧 where a separate criterion or owner mapping is open.

## Functional Requirement Coverage

| Functional Req | Acceptance Criteria | Test Cases | Status |
|---|---|---|---|
| FR-006 | FR-006-AC-1 | TC-016 | 🚧 Planned: direct bounded outcome consumer test for completed Boolean values and each typed stop category (TC-016). |
| FR-006 | FR-006-AC-6 | — (Inspection) | 🚧 Planned: inspection of direct kernel typed semantic and invariant cause consumption. |
| FR-006 | FR-006-AC-3 | TC-016, TC-017 | 🚧 Planned: actual-result bound, one-over workspace, typed physical and semantic limits and lease cleanup under the real consumer context (TC-016/017). |
| FR-006 | FR-006-AC-4 | TC-017 | 🚧 Planned: shared invocation cancellation and typed propagation (TC-017/031). |
| FR-006 | FR-006-AC-7 | — (Inspection) | 🚧 planned: RT-local host floating-point inspection has no bound evidence symbol |
| FR-006 | FR-006-AC-8 | TC-199 | 🚧 planned: `build-exact-no-std-msrv` exists but has no bound criterion evidence symbol |
| FR-006 | FR-006-AC-9 | — (`compile_fail` and Inspection) | 🚧 planned: per-child private-path doctests and direct-public-definition inspection are not yet bound |
| FR-006 | FR-006-AC-10 | — (Inspection) | 🚧 planned: RT-local non-test panic-site inspection has no bound evidence symbol |
| FR-008 | FR-008-AC-3, FR-008-AC-4 | — | 🚧 RT collection and canonical-key consumer evidence remains planned; owner mapping is outstanding |
| FR-008 | FR-008-AC-13 | TC-024 | ✅ RT consumer tests exercise 100,000-level shared type copy, equality, diagnostic formatting and drop on small and default stacks; unequal leaf, kind and bound remain unequal. |
| FR-008 | FR-008-AC-10, FR-008-AC-11 | TC-096 (`filament-integration`) | 🚧 Prior semantic collection ordering and canonical-member evidence is retained. Revised source/workspace admission and cancellation controls require current bounded owner evidence. |
| FR-008 | FR-008-AC-12 | Inspection | RT delegates bounded traversal and reformation directly to the shared kernel owner. Inspect delegation and shared owner occurrence order. |
| FR-007 | FR-007-AC-8 | TC-034 | 🚧 RT-local tests cover all six literal spellings and their consumed `RoundingMode` mapping, the consumed enum's `Exact` default, all six modes on positive and negative ties, and explicit `Exact` refusal; compiler package omission selecting `Exact` remains unbacked here |
| FR-007 | FR-007-AC-13 | TC-035 | ✅ `tests/exact_unit_owner.rs` pins the consumed FSV `CompoundUnit` Debug rendering; other boxed exact-kernel Debug obligations are specified by filament-exact. |
| FR-007 | FR-007-AC-15 | TC-034 | ✅ RT-local test checks all three quotient-sign vectors, rounded coefficients and exact loss |
| FR-007 | FR-007-AC-18 | TC-034 | ✅ RT-local test checks all four Euclidean `mod` sign vectors and typed out-of-domain refusal |
| FR-007 | FR-007-AC-19 | TC-034 | ✅ RT-local test checks both admitted exposed members and both typed refusals under every division profile |
| FR-009 | FR-009-AC-1, FR-009-AC-2, FR-009-AC-3, FR-009-AC-4 | TC-030 | ✅ implemented |
| FR-009 | FR-009-AC-5 | TC-195 | ✅ implemented: the `compile_fail` doctest on `IeeeDisposition` in `src/scalar/ieee.rs` fails to compile a conversion into `Outcome`, and `cargo test --doc --features exact` runs it (plain `cargo test --doc` does not collect it); Quire has no doctest binder, so `quire coverage` lists the row as unbacked although the check is delivered |
| FR-010 | FR-010-AC-1 | TC-031 | 🚧 Planned: actual cancellation at the selected runtime operation (TC-031). |
| FR-010 | FR-010-AC-6 | TC-031 | 🚧 Planned: cancellation after entry reaches the original shared handle through nested operations (TC-031). |
| FR-011 | FR-011-AC-3, FR-011-AC-8 | TC-032 | 🚧 Planned: lazy connective controls preserve typing, selected order, original stop and cleanup. |
| FR-012 | FR-012-AC-6 | TC-033 | ✅ `tc_033_runtime_has_no_local_node_key_constructor` recursively inspects all RT Rust source, excluding test-only items; the local key, constructors and their parser/round-trip tests are deleted. RT library code contains no key construction or hex decoder. |
| FR-012 | FR-012-AC-8 | Inspection (RT); TC-033 (`filament-integration`) | ✅ RT source inspection `tc_033_rt_does_not_construct_semantic_identities` rejects byte- and part-built fixture identities; TC-096's producer-origin tests obtain identities from a live FSL package admitted by IR. |
| FR-012 | FR-012-AC-3 | TC-033; TC-096 (`filament-integration`) | 🚧 RT retains AC-3 definition and refusal controls. |
| FR-012 | FR-012-AC-7 | TC-033 | ✅ `tc_033_definition_refusals_have_only_the_fsv_owner` checks deletion of the RT module and its export, and checks FSV's three valid `invalid_package` causes; source inspection confirms no RT alias, re-export or adapter and direct FSV test imports. |
| FR-273 | FR-273-AC-1, FR-273-AC-2, FR-273-AC-3, FR-273-AC-6 | TC-194 | 🚧 RT retains linked-only application, arity, wrong-kind, unknown-function and child-call controls. Identity-dependent dangling-reference and competing-refusal ordering now run in filament-integration TC-096. |
| FR-273 | FR-273-AC-8 | TC-194 | 🚧 Planned: foreign expression, missing checked child and direct package re-entry retain distinct typed invariant causes and no nested body effect. |
| FR-273 | FR-273-AC-12, FR-273-AC-13 | TC-194 | 🚧 PLANNED/UNRUN (IR-1009, blocked by IR-590; AD-004 step 5): no_std checked-input and generated-body agreement, loss/location and 100,000-call/512-KiB bounded live storage acceptance. |
| FR-273 | FR-273-AC-7, FR-273-AC-9, FR-273-AC-10, FR-273-AC-11 | TC-194 | 🚧 Planned: runtime scheduler tests cover depths 1, 128 and 4,096, one active transition, exact-fit and one-over frame storage, ordered child calls, cancellation after entry, no parent resumption on stop, cleanup and successful retry. CG-generated agreement remains separate. |
| FR-273 | FR-273-AC-4 | TC-195 | ✅ implemented: negotiation uses only the item requirements and capabilities, and the compile-fail disposition conversion doctest remains independent of execution. |
| FR-275 | FR-275-AC-1, FR-275-AC-2, FR-275-AC-3, FR-275-AC-4, FR-275-AC-5, FR-275-AC-12, FR-275-AC-13, FR-275-AC-14, FR-275-AC-15, FR-275-AC-16, FR-275-AC-17, FR-275-AC-18, FR-275-AC-19 | TC-197 | 🚧 RT now consumes the kernel Value, ValueType, CollectionType, bounded equality and FSV checker directly, with no RT export for those names. TC-203 consumer-evaluator evidence now runs in filament-integration TC-096. IR-349 keeps independent AD-004 steps 1 through 4; IR-1009 receives step 5 and dependent empty-`exact` closure. AC-1, AC-13, AC-16 and AC-18 remain unmet while expression residue exists. AC-14 preserves TC-024 through  as planned artifacts after their duplicate source tests were removed. The footprint gate remains TC-199; TC-197 retains direct inspection of AC-5 lock entries. |
| FR-275 | FR-275-AC-7, FR-275-AC-8 | TC-198 | 🚧 `deny.toml` and `make deny-mutations` (Rust `check_deny_source`) contain the FSL Git source guard and normal, build and dev dependency mutation checks; the traced Rust test checks diagnostic discrimination, while the real dependency injections remain the gate evidence. AC-7 is an inspection; IR-499 remains open for strict-coverage evidence |
| FR-275 | FR-275-AC-29, FR-275-AC-30 | TC-199, TC-194 | 🚧 PLANNED/UNRUN (IR-1009, blocked by IR-590; AD-004 step 5): evaluation-leaf no_std target/host consumers and separate default versus exact-profile footprint receipts. |
| FR-275 | FR-275-AC-9, FR-275-AC-10, FR-275-AC-11, FR-275-AC-20, FR-275-AC-21 | TC-199 | 🚧 `make test-features`, `make size` and `make msrv` contain the exact no-std, footprint graph, size and toolchain checks; AC-20 is an inspection, while AC-9 through AC-11, AC-21 and TC-199 have no Quire test-symbol binder. IR-499 remains open for strict-coverage evidence |
| FR-275 | FR-275-AC-22 | TC-205 | ✅ `tests/ir882_fsv_vocabulary.rs` rejects local semantic-node vocabulary definitions and aliases, including renamed copies |
| FR-277 | FR-277-AC-7, FR-277-AC-8 | TC-203 | 🚧 Planned: direct owner bounded equality, typed stop and ownership inspection. Proof credit requires owner evidence. |
| FR-278 | FR-278-AC-1 | — | 🚧 RT function producer controls remain to be bound. |
## Test Case Summary

| Test ID | Title | Type | Priority | Traces To | Status |
|---|---|---|---|---|---|
| TC-016 | Inspect the exact outcome envelope and vocabulary | Unit | P0 | FR-006-AC-1, FR-006-AC-3 | 🚧 Planned: direct kernel completed and typed stopped consumer outcomes |
| TC-017 | Check bounded scalar admission and typed stops | Unit | P0 | FR-006-AC-3, FR-006-AC-4 | 🚧 Planned: exact fit and one-over bounds, typed storage and value limits, direct cancellation and release |
| TC-024 | Construct composite values and their declaration environment | Unit | P0 | FR-008-AC-13 | 🚧 Procedure 7 has RT consumer evidence in `tests/exact_deep_value_type.rs` and its child; remaining owner procedures require mapping. |
| TC-030 | Dispose negotiation items independently and in input order | Unit | P0 | FR-009-AC-1, FR-009-AC-2, FR-009-AC-3, FR-009-AC-4 | ✅ implemented |
| TC-031 | Observe cancellation through runtime operation boundaries | Unit | P0 | FR-010-AC-1, FR-010-AC-6 | 🚧 Planned: shared-handle cancellation at selected boundaries |
| TC-032 | Preserve lazy control flow and stop cleanup | Unit | P0 | FR-011-AC-3, FR-011-AC-8 | 🚧 Planned: direct runtime lazy connective and original-stop propagation |
| TC-033 | Carry the compiler vocabulary byte-exactly | Integration | P0 | FR-012-AC-3, FR-012-AC-6, FR-012-AC-7, FR-012-AC-8 | 🚧 RT definition/refusal controls, constructor absence, owner-only refusal vocabulary and identity-fixture inspection remain. |
| TC-034 | Pin the retained exact scalar semantics | Unit | P0 | FR-007-AC-8, FR-007-AC-15, FR-007-AC-18, FR-007-AC-19 | 🚧 RT retains rounding, mod and integer-division consumer controls. |
| TC-035 | Pin the consumed CompoundUnit Debug rendering | Unit | P1 | FR-007-AC-13 | ✅ `tests/exact_unit_owner.rs` pins the consumed FSV `CompoundUnit` Debug rendering. |
| TC-194 | Apply checked functions with bounded explicit frames | Unit | P0 | FR-273-AC-1, FR-273-AC-2, FR-273-AC-3, FR-273-AC-6, FR-273-AC-7, FR-273-AC-8, FR-273-AC-9, FR-273-AC-10, FR-273-AC-11, FR-273-AC-12, FR-273-AC-13 | 🚧 Planned: linked input refusal, typed checked invariants, deep frames, storage and cancellation controls. Producer-dependent cases remain with integration and later shared evaluator acceptance. |
| TC-195 | Negotiate a function's undischargeable capability as unsupported | Unit | P0 | FR-273-AC-4, FR-009-AC-5 | ✅ implemented |
| TC-197 | Inspect that the runtime holds one kernel and no copy | Integration | P0 | FR-275-AC-1, FR-275-AC-2, FR-275-AC-3, FR-275-AC-4, FR-275-AC-5, FR-275-AC-12, FR-275-AC-13, FR-275-AC-14, FR-275-AC-15, FR-275-AC-16, FR-275-AC-17, FR-275-AC-18, FR-275-AC-19 | 🚧 planned across IR-349 (independent steps 1–4) and IR-1009 (step 5 and dependent end state): FR-275-AC-22 has its own inspection in TC-205. Function-application deletion awaits IR-590 target acceptance; step 7 fails while residue exists |
| TC-198 | Fail the build on a dependency from the FSL Git source | Integration | P0 | FR-275-AC-7, FR-275-AC-8 | 🚧 source rejection gate exists in `deny.toml` and `make deny-mutations`; the traced Rust test checks the diagnostic discriminator, and the real mutation gate supplies dependency evidence |
| TC-199 | Build the exact profile no_std and keep the default footprint | Integration | P0 | FR-006-AC-8, FR-275-AC-9, FR-275-AC-10, FR-275-AC-11, FR-275-AC-20, FR-275-AC-21, FR-275-AC-29, FR-275-AC-30 | 🚧 exact profile and footprint gates exist in `make test-features`, `make size` and `make msrv`; Quire has no test-symbol binder for TC-199 |
| TC-203 | Inspect checked equality ownership | Unit | P0 | FR-277-AC-7, FR-277-AC-8 | 🚧 AC-8 RT owner-deletion inspection remains; AC-7 Kani proof remains separate. |
| TC-205 | Inspect FSV semantic-node vocabulary ownership | Integration | P0 | FR-275-AC-22 | ✅ `tests/ir882_fsv_vocabulary.rs` inspects all runtime source for local semantic-node definitions and aliases and rejects representative copies |

FR-009-AC-5 and FR-273-AC-4 use compile-fail doctests. TC-198 and TC-199 use
the gate targets named below. Current bounded consumer evidence must exercise the
actual shared owner context and retain the original stop. Prior cumulative accounting
qualification is superseded and supplies no evidence of bounded admission or cancellation.

## Evidence at the kernel move

FR-275 requires RT to consume `filament-exact` directly. This code slice removes the
local scalar kernel and its duplicate tests. RT evaluation residue remains for open IR-349
step 2, IR-583 and IR-590 RT target acceptance. The status rows above describe the ownership boundary: owner tests bind
matching kernel behaviors in filament-exact, while the RT coverage matrix only counts local
trace tags. FR-362-AC-10 remains planned and untagged (IR-667), and FSL two-sided agreement
remains IR-669 work.

The retained TC-032 lazy connective test is RT-owned under FR-011-AC-3/AC-8. RT also
retains quantity, graph, declaration and function-package residue pending its assigned
follow-up work. The table records the current source dispositions.

| Test file | Test cases | Disposition | Reason |
|---|---|---|---|
| `tests/exact_function_application.rs` | TC-194, TC-195 | retained | RT retains identity-free function application and backend negotiation tests; producer-origin argument and refusal controls now run in filament-integration TC-096, while agreement remains IR-669 work |
| `tests/exact_negotiation.rs` | TC-030 | retained | RT backend negotiation stays |
| `tests/exact_vocabulary.rs` | TC-033 | retained | RT retains definition/selection controls and identity-free source inspections; enum/graph producer-origin controls now run in filament-integration TC-096 |
| `tests/exact_equality.rs` | — | removed in IR-882 | duplicate RT evaluator tests retired with the local source; current FSV consumer evidence is in filament-integration TC-096 |
| `tests/exact_composite.rs` | TC-024 | removed in IR-882 | duplicate RT composite tests retired with local source; TC-024 retained pending owner and consumer mapping |
| `tests/exact_arithmetic.rs`, `tests/exact_allocation.rs` | TC-016, TC-017 | removed | duplicate scalar kernel test files; matching owner cases are in filament-exact |
| `tests/exact_outcomes.rs` | TC-031 | one retained test | current bounded consumer controls require revised stop evidence |
| `tests/exact_collection.rs` | — | removed in IR-882 | duplicate RT collection tests retired with the local source |
| the runtime lazy connective stop tests | TC-032 | retained subset | RT's lazy connective test remains; quantity and graph cases left with FSV ownership |
| `tests/exact_semantics.rs` | TC-034 | retained subset | RT retains rounding, single-member division and Euclidean `mod`; FSV quantity consumer cases now run in filament-integration TC-096 |
| `tests/exact_quantity_conversion.rs`, `tests/exact_quantity_owner.rs`, `tests/exact_unit_owner.rs` | TC-033 | RT fixture cleanup IR-1162 | Identity-dependent FSV consumer controls now run in filament-integration TC-096; RT retains TC-035 dimensionless CompoundUnit Debug control |
| `tests/exact_debug_parity.rs` | TC-035 | removed | RT's boxed `CompoundUnit` owner was deleted; `tests/exact_unit_owner.rs` pins the consumed FSV rendering instead |
| `src/exact_accounting_tests.rs`, `src/exact_integer_tests.rs` | TC-031, TC-032 | removed | in-crate tests of the deleted RT kernel implementation |

For the kernel, RT keeps the consumption checks TC-197 to TC-199 in the end state: direct
consumption, no copied code, guarded edges and direct inspection of AC-5 lock entries. RT also keeps evidence of its own lazy connective
in TC-032 and backend negotiation in TC-030/TC-195; kernel deletion shall not remove those checks.

## Evidence Locations

- TC-198: `deny.toml` (`[sources] unknown-git = "deny"`, the three shared own-repository
  `allow-git` entries, the compile-time first-party `ix-trace-rs` tooling entry
  (optional normal proc-macro dependency and dev dependency) and
  `[graph] all-features = true`) and the Rust `check_deny_source` binary, run by
  `make deny-mutations`, which adds FSL Git dependencies in normal, build and dev tables in scratch
  copies and requires cargo-deny's `source-not-allowed` error for that repository. TC-199:
  `tools/runtime-gates/` (row `build-exact-no-std-msrv`, `make test-features`),
  `make msrv` and `make size` (linked band, panic relocations and the footprint-graph check that
  `filament-exact`, `filament-semantic-value`, `filament-canonical` and `filament-canonical-derive` are absent).
  Neither has a Rust test.
- TC-194, TC-195: `tests/exact_function_application.rs` (`--features exact`), landed under
  agent-ix/filament-contract-runtime#34. FR-273-AC-4's evidence is a `compile_fail` doctest on
  `IeeeDisposition` (`src/scalar/ieee.rs`), mirroring the separate outcome type checks.
- TC-030: `tests/exact_negotiation.rs`; retained TC-032 RT quantity, lazy and graph
  cases: `tests/exact_meter_state.rs`; TC-033: `tests/exact_vocabulary.rs`;
  retained TC-034 cases: `tests/exact_semantics.rs`; TC-035 `CompoundUnit` Debug evidence:
  `tests/exact_unit_owner.rs`.
- TC-031, TC-016, TC-017 and TC-032: bounded runtime consumer and shared owner evidence.
  Trace markers bind their revised acceptance criteria after the actual controls execute.
