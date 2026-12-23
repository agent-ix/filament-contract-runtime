---
id: TC-197
title: "Inspect that the runtime holds one kernel and no copy"
type: TC
relationships:
  - target: ix://agent-ix/filament-contract-runtime/FR-275
    type: verifies
---
# TC-197: Inspect that the runtime holds one kernel and no copy

## Description

Check the end state of the kernel move: `filament-exact` resolves once, the runtime defines no item the
kernel exports, and no substitute for the removed copy exists. IR-349 supplies independent
AD-004 steps 1 through 4; IR-1009 supplies step 5 and the dependent empty-`exact` end state.
Every procedure below remains required and planned until its full end-state evidence exists.

## Test Procedure

1. List every public item the runtime defines with `exact` enabled, in every module, and the items
   `filament-exact` and `filament-semantic-value` export (`cargo doc` or `cargo public-api` over each); expect
   no name defined in the runtime that either crate exports (FR-275-AC-1, FR-275-AC-2), none defined twice
   under an alias, no `exact` module and no `pub use` of `filament-exact`, `filament-semantic-value` or the
   evaluation leaf crate (FR-275-AC-16).
   After IR-882, inspect quantity, enum and reference payloads: they must use FSV's
   `UnitTable::get(UnitId)`, `TypeEnvironment::object_type(EffectiveId)`,
   `EnumMemberIndex::resolve(VariantId)` and `EnumDeclaration` directly, with no RT-owned
   identity resolver, enum or object-type registry, FSV owner copy or adapter (FR-275-AC-2).
2. Read `Cargo.toml` and `Cargo.lock`; expect `filament-exact` and `filament-semantic-value` optional, enabled only by `exact`,
   each using its own Git repository at one source shared with the other consumers of that crate in the build (on `main`, a
   `rev` of a commit on that repository's `main` until the project release, then a release `tag`), and no
   `branch`, `path` or `[patch]`
   in `Cargo.toml`, and each resolved from that one source in `Cargo.lock` (FR-275-AC-3, FR-275-AC-4).
3. Inspect the committed `Cargo.lock`; expect exactly one entry each for `filament-exact`,
   `filament-semantic-value`, `filament-canonical` and `filament-canonical-derive` (FR-275-AC-5).
   Run `make deny` separately for the retained cargo-deny source, licence and ban policy;
   TC-198 exercises the FSL source refusal.
4. List the files under `tests/`, `src/` and any fixture directory; expect no test that runs a second
   kernel implementation, no use of the FSL Git repository, and no file copied from the
   FSL repository (FR-275-AC-12, FR-275-AC-13).
5. Diff the specification against its state before the move; expect no requirement, acceptance
   criterion or test case deleted, and every row whose evidence left the runtime marked planned with
   its reason (FR-275-AC-14, FR-275-AC-15).
6. Compare every item the runtime defines under the `exact` feature, other than the `scalar` items,
   with FR-275's residue list; expect each is listed, and none is recorded as an exception, with an expiry or with an
   approval (FR-275-AC-17).
7. Expect no `exact` module, the `scalar` module to define only the negotiators and their types and
   the lazy Boolean connective, nothing under `src/exact`, and an empty residue list (FR-275-AC-16, FR-275-AC-18). This step fails while the
   residue exists.
8. Expect `negotiate_integer_division`, `negotiate_ieee` and their types defined in the runtime's
   own source with no FSL crate behind them (FR-275-AC-19).

## Expected Results

One lock entry for each shared first-party crate, no kernel definition in the runtime, no agreement test, no deleted
requirement.
