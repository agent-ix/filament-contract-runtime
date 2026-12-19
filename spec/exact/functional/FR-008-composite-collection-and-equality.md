---
id: FR-008
title: "Evaluate composite, collection and equality families under the same bounded outcome contract"
type: FR
relationships:
  - target: ix://agent-ix/filament-contract-runtime/FR-006
    type: depends_on
  - target: ix://agent-ix/filament-contract-runtime/FR-007
    type: depends_on
---
# FR-008: Evaluate composite, collection and equality families under the same bounded outcome contract

## Description

When the `exact` feature is enabled, the runtime shall construct composite and collection values,
compare values for equality, build finite values from a containment graph, and carry terminal object
references, with values and outcome kinds equal to the filament-spec-language authority
on every shared-corpus vector, with the shared value and workspace bounds. As with FR-006 and FR-007, the runtime shall use `filament_exact`'s `Value`,
`ValueType`, collection, membership, canonical-key and equality operations
directly and shall define no second value representation or walker. RT's direct consumer controls exercise the shared checked equality path in TC-203. Collection consumer evidence remains a separate RT-owned obligation.

## Inputs

- A `TypeEnvironment` admitting a checked package's closed record, tuple and object-type
  declarations, and the `ValueType` (`Boolean`, `Integer`, `Int`, `Rational`, `Decimal`, `Float`,
  `Quantity`, `Text`, `Enum`, `Option`, `Composite`, `Collection`, `Reference`) named outside a
  declaration.
- Deferred field, position and collection-element expressions (`Deferred`, `FieldExpression`) that
  run only when construction reaches them, and completed occurrences for the non-deferred
  constructors.
- A `CollectionType` (`kind<element>[bound]`) and its `CardinalityBound`; two `EqualityOperand`s and
  an `EqualityOperator`; a `ValueGraph` of named `GraphNode`s for containment construction; and a
  shared `&Bounds` and `&StorageBudget`.

## Outputs

- An FR-006 `Outcome<Value>` for each composite or collection construction and each containment
  graph build, and an FR-006 `Outcome<bool>` for each equality evaluation.
- Static refusals reported beside the outcome: `ConstructionRefusal` (with its `Component` and
  `ConstructionCause`), `InvalidDeclaration` (with its `DeclarationCause` and `RecursionEdges`),
  `GraphRefusal` (with its `GraphCause`), and `IllTyped` from `TypeEnvironment::check_type` and
  `check_equality`.

## Behavior

- A `TypeEnvironment` admits its composites and object types only after `check_member_types` and two
  `check_recursion` passes both succeed; it refuses a `Reference<T>` whose target is not a model
  object type, and a set, bag or ordered-set element type that bears an IEEE value at any depth
  (`OperatorIneligible`), through `check_type` and `contains_ieee`. Its named-declaration check
  covers composite and object-reference declarations admitted by that environment, not enum
  declarations. The filament-spec-language checker owns enum declaration admission against its
  package scope: an authored enum type name absent from that scope is refused as a typed
  `MissingName` during type-form resolution, while `Typer::check_declared_type` refuses an enum
  shape absent from the admitted enum bindings as `IllTyped(TypeMismatch)`. The runtime consumes
  the resulting checked type and does not maintain a second enum-declaration registry. `record`
  and `tuple` construct from already-completed fields or positions; `evaluate_record` and
  `evaluate_tuple` run deferred
  field and position expressions in declaration order under the first-stopped rule, admit retained storage and check the completed value's bounds before exposing it.
- Deferred collection construction evaluates elements in declaration order, stops at the first
  non-completing element and runs no later element. Formation validates element types, admits
  source occurrences and workspace before growth, coalesces equal members according to kind,
  checks the declared cardinality bound against the retained count and checks the semantic
  occurrence limit before publishing the retained result.
- Each kind's retained order is both its canonical representation and its visiting order. A sequence
  retains every occurrence in the order supplied. An ordered set retains the first occurrence of
  each distinct member, in first-occurrence order. A set retains one occurrence of each distinct
  member, in ascending canonical-key order. Under ix://agent-ix/filament-specification/FR-144
  and FR-144-AC-21, a bag groups equal occurrences as one member whose multiplicity is
  their number. It retains every occurrence in ascending canonical-key order by that
  multiplicity, representing each with the member's first-supplied value.
- Every type that admits `=` has a total, type-owned canonical key: two values of that type have
  equal keys exactly when they are ix://agent-ix/filament-specification/FR-149 equal. The key fixes set and bag canonical and visiting
  order; it is not a general ordering operator and is not exposed for any type that does not admit
  `=`. Absent orders before null, which orders before a present value
  (`Absent < Null < Present`). Comparison is iterative over an explicit task stack, so value depth
  never reaches the host stack.
- `TypeEnvironment::check_equality` admits each `convert<T>(e)` operand only through the closed
  `admits_equality_conversion` table, refuses `=` on any type that bears an IEEE value in either
  operand at any depth as `operator-ineligible`, and selects one `EqualitySchedule` from the common
  comparison type. A reference pair whose universes differ carries the typed `ForeignReference` refusal.
  `CheckedEquality::evaluate` performs selected conversions in operand order and the shared
  kernel comparison for the admitted type. Payload, type graph, and pending pair workspace is
  admitted before growth. The kernel polls the caller's cancellation handle during traversal.
- IR-882 changes three observable pair results at the kernel cutover: composites
  from different declarations compare unequal instead of refusing with
  `ValueKindMismatch`; enums compare by variant identity only instead of
  refusing for different declarations; and membership passes the collection's retained member
  before the probed candidate to the kernel comparison, reversing `ForeignReference`
  `required` and `supplied` relative to RT's current membership walker. The
  owner and consumer tests must assert each result on the real entry points.
- `TypeEnvironment::build` constructs the finite value rooted at one `GraphNodeId` of a `ValueGraph`
  bottom-up: a node reached through more than one slot becomes one shared immutable value, and a
  node that contains itself through value containment refuses as `ContainmentCycle` at the node that
  closes the cycle. Sharing a contained value never creates object identity.
- A `Reference<T>` value is terminal: its kernel identity is the supplied
  `(UniverseId, EffectiveId, ObjectId)` triple. Equality never inspects referenced state, and no source form
  constructs one from a component value.
- The value carries no structural equality; the ix://agent-ix/filament-specification/FR-149 relation reached through
  `CheckedEquality::evaluate` is the only equality, because a structural comparison would be a second,
  unbounded relation and would be wrong for signed zero, NaN-bearing values, decimal values retained
  at differing scales, and reference pairs from different universes.
- Occurrence and cardinality counts retain their mathematical meaning. A size refusal retains
  the kernel's typed needed information and unit, including unrepresentable sizes.
- Every operation that walks a value's occurrence tree — canonical-key comparison, equality traversal, and containment-graph construction — is iterative over an explicit
  worklist, never host-stack recursive, so no admitted value depth can exhaust the call stack.
- The kernel `Value` has hand-written, iterative `Debug` and nested-node `Drop` over an explicit worklist, not
  derived: on the governed `thumbv7em-none-eabi` target a host-stack overflow is silent memory
  corruption, not a panic, so a value nested past a recursive walk's stack limit must still format
  and free without recursing, in time and allocation proportional to the value's size. The
  `Debug` output is checked against an exact literal string, in both compact and alternate
  form, on small fixed composite and collection values.
- The kernel `ValueType` uses bounded checked copy and equality operations and stack-safe
  destruction across `Option` and `Collection` nesting. Production `Debug` is diagnostic
  and completes without stack overflow, including when an enclosing declaration or collection
  type formats its `ValueType` member. Its text has no semantic contract. Equality retains
  every declared type component at every depth.
- The runtime reports a closed compiler or evaluator refusal vocabulary (`InvalidDeclaration`,
  `ConstructionRefusal`, `GraphRefusal`, `IllTyped`, the extended `Refusal` and `Undefined`) exactly
  as the authority names it; it never re-derives, renames or infers a refusal the authority does not
  already carry.
- The `Undefined` and `Refusal` vocabularies are extended to their ix://agent-ix/filament-specification/FR-149 / ix://agent-ix/filament-specification/FR-144 complete authority
  shape: `Undefined::EmptyReduction` and `Undefined::NoneValue` (reachable only from direct kernel
  evaluation of an unlinked expression, which this crate does not yet expose — see Out of Scope);
  `Refusal::ForeignReference`; `Refusal::CardinalityOutOfBound { violation, kind, bound, count }`
  with its `BoundViolation::{BelowMinimum, AboveMaximum}`; and `Refusal::CheckedInvariant { cause }`, reachable
  only when a checked-program invariant fails and unreachable from any admitted vector. `Refusal`
  gains a `cause()` method carrying the closed ix://agent-ix/filament-specification/FR-272 cause tag beside `code()`, populated for
  `CardinalityOutOfBound` and empty for every other variant.
- A checked equality operand that violates its source admission, reaches a nonintegral decimal
  conversion to integer, has its quantity conversion rejected, receives a nonexact quantity
  placement, reaches no conversion arm, or fails target admission carries the corresponding
  `CheckedInvariantCause::{EqualityOperandSourceNotAdmitted, EqualityOperandNonIntegralDecimal,
  EqualityQuantityConversionRejected, EqualityQuantityNonExactPlacement,
  EqualityConversionShapeMismatch, EqualityOperandTargetNotAdmitted}` from kernel `ix://agent-ix/filament-exact/FR-369`.
  `EqualityQuantityConversionRejected` retains the conversion's `IllTypedCause` payload. These
  checked-program faults remain distinct from ordinary input refusals.
- Composite and collection construction and equality consume the same bounded kernel context.
- The expression machine and total pure functions (`FunctionDeclaration`,
  `PackageDeclarations::check`, `CheckedPackage::{check_expression, call, evaluate}`,
  `CheckingLimits`, `CheckRefusal`, `Evaluation`), and object environments and attribute dereference
  (`ObjectEnvironment`, `ObjectEnvironmentCause`, `ObjectEnvironmentRefusal`), are outside this
  requirement; [FR-273](./FR-273-exact-function-application.md) admits the application surface and the
  object environment it validates reference arguments against. Temporal and
  protocol encodings and replay are out of scope (agent-ix/filament-spec-language#121). Library
  resolution and package identity (`resolve_libraries`, `PackageId::of_preimage`, `check_migration`)
  are not this crate's work at all: recomputing a package id from a preimage is compiler work, and
  this runtime never recomputes a key it was given — a permanent boundary, not a deferral.

## Acceptance Criteria

| ID | Criteria | Verification |
|----|----------|--------------|
| FR-008-AC-3 | Deferred construction stops at the first non-completing element with no later element run. A completed element outside its checked type carries `CollectionElementNotAdmitted`. Formation refuses a type mismatch, checks the declared bound and semantic occurrence limit, and stores sets and bags in ascending canonical-key order. | Test |
| FR-008-AC-10 | Formation admits source occurrences and workspace before growth. Duplicate-heavy set/ordered-set sources count distinct retained members toward the result bound, while sequences/bags retain occurrence multiplicity. A limit or cancellation exposes no partial value. | Test |
| FR-008-AC-11 | When a collection is retained, the runtime stores a sequence in supplied occurrence order, an ordered set as the first occurrence of each distinct member in first-occurrence order, a set as one occurrence of each distinct member in ascending canonical-key order, and a bag as every occurrence in ascending canonical-key order by multiplicity: equal occurrences are one member whose multiplicity is their number, and each is represented by that member's first-supplied value, as in ix://agent-ix/filament-specification/FR-144 and FR-144-AC-21. | Test |
| FR-008-AC-12 | The runtime uses the shared kernel's retained sequence of elements for further formation and delegates equality traversal to the shared owner without reversing or replacing the collection's canonical order. The kernel owns the equality visitation-order contract for all four kinds. | Inspection |
| FR-008-AC-4 | The type-owned canonical key totally orders every keyed type, ranks `Absent < Null < Present`, fixes set and bag canonical and visiting order, and is evaluated iteratively at a depth that would overflow a recursive host-stack walk. | Test |
| FR-008-AC-13 | For an `Option`/`Collection`-nested `ValueType` whose depth exceeds a recursive host-stack walk under the admitted source-size cap, bounded checked copy, equality, production `Debug` and `Drop` complete on a small-stack thread and a default-stack child process without host-stack overflow. Unequal leaf, collection kind and bound remain unequal. Exercise compact and alternate production `Debug` on deep and shallow descriptors and an enclosing collection type; diagnostic text has no semantic contract. | Test (TC-024) |

## Kernel ownership

The consumed kernel owns value construction and equality bounds, workspace and cancellation.
TC-203 checks the direct FSV equality path. Owner operation evidence and RT/FSL agreement
remain separate obligations.

The behaviour above that `filament-exact` implements (interface-001, "Exact kernel surface") is the
behaviour of that one kernel, which the runtime consumes and does not copy ([FR-275](./FR-275-single-exact-kernel.md)).
This requirement stays in force and binds the `exact` feature as a whole; where its evidence
moves to the kernel's repository the matrix says so and keeps the row, without deleting any
acceptance criterion.

## Dependencies

- **Upstream**: [FR-006](./FR-006-exact-outcomes-and-accounting.md); [FR-007](./FR-007-exact-scalar-families.md);
  `ix://agent-ix/filament-specification` (value limits and stops); filament-spec-language.
