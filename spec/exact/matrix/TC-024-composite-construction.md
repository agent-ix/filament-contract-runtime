---
id: TC-024
title: "Construct composite values and their declaration environment"
type: TC
relationships:
  - target: ix://agent-ix/filament-contract-runtime/FR-008
    type: verifies
---
# TC-024: Construct composite values and their declaration environment

## Description

Check FSV `TypeEnvironment` admission, shared composite construction,
`ValueGraph`/`build` containment over `filament_exact::Value`, and bounded construction. IR-882 removed RT's duplicate implementation and its former
`tests/exact_composite.rs` controls. The remaining procedures below require owner evidence and
RT consumer controls to be mapped before they receive acceptance credit. Enum
declaration admission belongs to the filament-spec-language checker and needs a
direct missing-enum type-form control there, not an RT `TypeEnvironment::check_type` test.

## Test Procedure

1. Inspect direct kernel/semantic-value construction ownership and the shared bounds and storage API.
2. Admit a declaration set with a duplicate key, a duplicate field/attribute name, an unnamed-edge
   cycle and a non-escaping-edge cycle; check each refuses at its originating declaration with the
   named `DeclarationCause` and, for the two recursion cases, the exact offending cycle.
3. Check `check_type` refuses a `Reference<T>` to a non-object-type declaration as `type-mismatch`
   and a set/bag/ordered-set element type bearing an IEEE value as `operator-ineligible`, and
   `contains_ieee` finds a `Float32`/`Float64` at any depth through nested record and tuple
   declarations. Inspect the shared value environment's `check_type` to confirm its named-key
   lookup covers composite and object-reference declarations. At the filament-spec-language checker,
   resolve an authored enum type name absent from the admitted scope and assert a typed
   `MissingName`; inspect `Typer::check_declared_type` for the separate typed
   `IllTyped(TypeMismatch)` guard on an enum shape absent from its admitted bindings.
4. Build records and tuples with a missing required field, a `null` for a required field, an
   undeclared or duplicated field, and a wrong tuple arity; check each `ConstructionRefusal` names
   its `Component` and `ConstructionCause`. Run `evaluate_record`/`evaluate_tuple` with deferred
   field expressions and check they run in declaration order under the first-stopped rule, and that
   the completed value is admitted under semantic bounds and retained storage limits before exposure.
   Have one deferred field return a value outside its declared type and assert
   `CheckedInvariant { cause: DeferredResultNotAdmitted }`.
5. Build a `ValueGraph` where two slots name the same node and check the built value is shared with
   no object identity created; check a graph naming two nodes with one id refuses as `DuplicateNode`
   and a slot or root naming no node refuses as `UnknownNode`; build a graph whose containment closes
   a cycle and check the refusal names the closing node as `ContainmentCycle`; build a graph nested
   past typical host recursion limits and check `build` completes with no stack overflow.
6. Refuse a construction at a one-over value or workspace boundary. Check the typed Stop,
   no partial value and release of temporary reservations. Exercise cancellation before a later
   field and check its original cause.
7. On a bounded small-stack thread and a default-stack child process, construct an under-source-cap
   deeply nested `ValueType` through `Option` and `Collection`, then checked-copy and compare under bounded context, format and
   drop it. Exercise compact and alternate `Debug` of a deep descriptor, enclosing collection
   and shallow descriptor; distinguish unequal leaves, collection kinds and bounds.

## Expected Results

Every declaration and construction refusal names its typed cause and originating component; deferred
evaluation follows declaration order and stops at the first non-completing member; containment
graphs build bottom-up with sharing and no recursion-depth failure; the limit or cancellation stop exposes no
partial value, and `CheckedInvariant` is unreachable from every admitted vector in this test's corpus.
The deliberately invalid deferred field carries `DeferredResultNotAdmitted`.
Deep type metadata survives bounded copying, comparison, formatting and freeing without host-stack
recursion. Diagnostic formatting completes without imposing a particular text representation.

## Status

Procedure 7 has RT consumer evidence from `tests/exact_deep_value_type.rs` and
the default-stack child, using the shared kernel descriptor operations. The
remaining procedures stay planned under FR-275-AC-14 after removal of the
duplicate implementation. Deleted RT tests provide no current evidence.
