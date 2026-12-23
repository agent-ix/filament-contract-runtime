---
id: FR-006
title: "Return typed exact outcomes under bounded execution"
type: FR
relationships:
  - target: ix://agent-ix/filament-contract-runtime/FR-002
    type: depends_on
---
# FR-006: Return typed exact outcomes under bounded execution

## Description

When a generated oracle evaluates a complete-V1 scalar operation through the optional
`exact` feature, the runtime shall consume the authoritative `filament-exact` value
bounds and typed stop contract. Semantic values and refusals agree with the language
authority (FR-007). Cancellation and physical storage admission propagate directly
from the operation's actual execution context.

## Inputs

- Operands and the declared result domain, where applicable.
- Shared immutable `&Bounds` and owner-local `&StorageBudget`. Operation entry
  points borrow the caller's context and retain the original cancellation handle.

## Outputs

- The shared `Outcome<T>` is either `Completed(T)` or `Stopped(Stop)`. The
  typed stop distinguishes value-limit, cancellation, semantic and physical failures.
- Static ill-typed operand combinations retain their typed diagnostic at the
  applicable checking boundary.

## Behavior

- A completed Boolean false is a value. A stop exposes no partial value or verdict.
- The kernel checks semantic operand/result bounds and raw-input constraints, and
  admits operation-specific workspace before growing it. The workspace owner
  releases temporary storage on departure and transfers retained leases with values.
- Cancellation propagates the observed cause. No failure is recovered by translating
  a stop into a generic semantic refusal. Semantic undefinedness and typed refusals
  retain their nested cause, including checked invariants and loss on completed values.
- Result-domain checking and mathematical operator semantics remain authoritative.
  A value-limit refusal carries the kernel's typed limit, bound and needed information.
- The optional exact surface remains no_std, without unsafe code or intentional panic.

## Acceptance Criteria

| ID | Criteria | Verification |
|----|----------|--------------|
| FR-006-AC-1 | Completed true and false are values. Each stopped operation carries the original kernel Stop variant and cause, including semantic undefinedness/refusal, value-limit, cancellation, and physical denial. The runtime uses the owner types directly. | Test (TC-016) |
| FR-006-AC-3 | Consumer operations use the caller's semantic bounds and storage owner, distinguish value-limit from physical storage/allocator failure, and expose neither a partial result nor leaked temporary storage on denial. | Test (TC-017) |
| FR-006-AC-4 | Cancellation before or during a selected operation propagates its observed cause directly, with no partial value or later selected operation. | Test (TC-017, TC-031) |
| FR-006-AC-6 | Inspection identifies filament-exact as the owner of typed semantic refusal and checked-invariant causes. RT preserves the owner cause without a separate vocabulary or lossy mapping. | Inspection |
| FR-006-AC-7 | Inspection of `src/exact/` finds no host floating-point types, fields, casts or operations in the exact surface, including `f32` and `f64` uses. | Inspection |
| FR-006-AC-8 | With `exact` enabled and `std` disabled, the runtime builds for `thumbv7em-none-eabi` with the root `rust-toolchain.toml` compiler through the `build-exact-no-std-msrv` row of `make test-features`. | compile-time-check (TC-199, `make test-features`) |
| FR-006-AC-9 | Every public item exposed through `filament_contract_runtime::exact` is re-exported by `src/exact/mod.rs` from a private child module; child module paths are inaccessible to consumers. | compile-time-check |
| FR-006-AC-10 | Non-test code in `src/exact/` has no panic site. | Inspection |

## Verification

For FR-006-AC-7, search and read `src/exact/` for host floating-point types, fields,
casts and operations. For FR-006-AC-10, search and read non-test `src/exact/` code for
`unwrap`, `expect`, `panic!`, `unreachable!`, `todo!`, `unimplemented!`, `assert*!`, direct
slice or array indexing, and unchecked arithmetic that can overflow. A reachable
occurrence of any of these is a panic site; code under `#[cfg(test)]` is excluded.
NFR-001-AC-2 owns the crate-wide `#![forbid(unsafe_code)]` check, and NFR-002-AC-1
owns the public API no-intentional-panic behavior. For FR-006-AC-9, add one `compile_fail`
doctest importing each private child path under `filament_contract_runtime::exact`:
`boolean`, `collection`, `composite`, `containment`, `definition`, `division`,
`enumeration`, `equality`, `expression`, `ieee`, `key`, `node`, `quantity`,
`reference`, `stop`, and `unit`. Compare this list against every child declaration in
`src/exact/mod.rs` so a newly added child cannot be omitted. Each doctest must fail
because its path is private, not because the import is malformed or the module is absent.
Inspect `mod.rs` for direct public definitions, including `pub fn` and `pub struct`;
any such definition fails the re-export-only clause.

**Note:** FR-006-AC-7 through FR-006-AC-10 bind `src/exact/` while that module exists.
Under FR-275 they retire together with that module and are replaced by the kernel's
equivalent criteria; they must never pass vacuously against an absent directory.

## Kernel ownership

FR-275 requires direct consumption of the kernel's value, bounds, storage and
outcome types. TC-016 exercises the runtime Boolean consumer, and TC-017 and
TC-031 exercise actual bounded operation and cancellation failures at runtime
consumer boundaries. Upstream kernel tests establish arithmetic and workspace
details at their owning operations. Cross-language semantic agreement remains
a separate integration obligation.

## Dependencies

- [FR-002](../../core/functional/FR-002-safe-operators.md)
- [FR-275](./FR-275-single-exact-kernel.md)
- filament-exact bounded operations and the standard's value limits and stops.
