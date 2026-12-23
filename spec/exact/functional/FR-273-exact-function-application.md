---
id: FR-273
title: "Apply checked total pure functions under exact semantics"
type: FR
relationships:
  - target: ix://agent-ix/filament-contract-runtime/FR-006
    type: depends_on
  - target: ix://agent-ix/filament-contract-runtime/FR-008
    type: depends_on
  - target: ix://agent-ix/filament-contract-runtime/FR-009
    type: depends_on
  - target: ix://agent-ix/filament-specification/FR-146
    type: implements
  - target: ix://agent-ix/filament-contract-codegen/FR-021
    type: references
---
# FR-273: Apply checked total pure functions under exact semantics

## Description

When the `exact` feature is enabled, the runtime shall apply a checked package's named function, and
evaluate a checked standalone expression, through `filament_contract_runtime::exact::CheckedPackage::call`
and `CheckedPackage::evaluate` against a package this crate's `PackageDeclarations::check` (`CheckMode::Linked`) admitted, a
package whose functions the authority's `PackageDeclarations::check` proved pure, total and
definedness-safe on every reachable path, with semantic outcomes, refusals and losses equal to the filament-specification authority (FR-146) on every shared-corpus
vector, and equal to the filament-spec-language authority that carries it. As with FR-006
through FR-008, the runtime is an implementation of that definition, not a second semantic authority:
`filament_spec_language::value` decides every semantic application and refusal question. This
requirement ports the call surface only, into `filament_contract_runtime::exact` under the authority's
own names and order: admission, argument validation, bounded frame admission and the
`Evaluation` envelope. Admission keeps the authority's `PackageDeclarations::check` name and role
but not its proofs: the runtime's `PackageDeclarations::check` admits only the facts a generated
package carries — its declared types, unique names and a termination measure the producer states it
discharged upstream (`measure_discharged`) — and refuses `CheckMode::Kernel`. The authority's
typer, fact derivation, termination prover, task machine and expression IR are not ported: function
bodies, and the root of a `CheckedExpression`, will be resumable states the generated oracle supplies,
already lowered to Rust by the code generator, so `evaluate` drives a generated body and is call surface,
not an expression interpreter. The generated oracle, which links this `#![no_std]` crate alone,
calls the ported surface.

## Inputs

- A `CheckedPackage` produced by a prior `PackageDeclarations::check` under `CheckMode::Linked`, and
  either a function name with a `Vec<Value>` of arguments (`call`) or a `CheckedExpression` with a
  `Vec<Value>` for its parameters (`evaluate`).
- An `ObjectEnvironment` giving every `Value::Reference` argument a universe to be validated against.
- Shared immutable `&Bounds` and the caller's `&StorageBudget` for frame, suspended-state,
  pending-operand and retained result storage.

## Outputs

- `Result<Evaluation, InputRefusal>` from both `call` and `evaluate`. `Evaluation` carries the call's `Outcome<Value>`, an optional
  source `Location` and any `LocatedLoss` values the call's Boolean or arithmetic connectives lost.
- `InputRefusal` is the closed input-refusal set `Arity`, `WrongValueKind`, `DanglingReference` and
  `UnknownFunction`. An input refusal publishes no value or body effect.

## Behavior

- Purity, termination (by the function's `decreases` measure) and every definedness obligation on
  every reachable path are proved once, statically, by the authority's own
  `PackageDeclarations::check` in filament-spec-language. That proof lives outside this crate and
  outside its own Kani proof surface (AD-002, Risks): this crate depends on it rather than
  reproducing it. It is a precondition on the producer and code generator: the runtime trusts its
  producer to admit only bodies the authority proved. This crate's own `PackageDeclarations::check`
  enforces only: every declared parameter and result type is well typed in the package's type
  environment, function names are unique, each function's `measure_discharged` flag is set, and
  `CheckMode::Kernel` is refused. Nothing links a runtime `CheckedPackage` to an authority proof,
  and a body is arbitrary host Rust. `call` and `evaluate` never re-derive these proofs and never
  accept a package this crate's `PackageDeclarations::check` refused.
  `CheckMode::Kernel` (typing only, no definedness proof) stays out of scope, as it does for every
  earlier exact requirement.
- `PackageDeclarations::check` and `CheckedPackage::check_expression` SHALL validate each
  declared parameter and result through the shared
  `TypeEnvironment::try_check_type`. A `TypeCheckError::Refused(IllTyped { cause })` SHALL
  retain the existing `CheckCause::IllTyped(cause)`, source location and first-refusal order.
  `TypeCheckError::Stopped(stop)` SHALL preserve the owner's typed kernel stop,
  including cancellation, value-limit and physical storage or allocator causes, without
  allocation to project the error. RT SHALL publish no partially checked package or expression on failure. RT SHALL consume the owner error
  directly without a second type checker or an infallible compatibility entry.
- Application is total, never short-circuiting: every supplied argument is validated — its value kind
  against the checked parameter type, and every `Value::Reference` it carries at any depth against the
  supplied `ObjectEnvironment` — in parameter order, and the declared arity is decided before any
  per-argument check, before the function's body runs. The runtime polls the actual invocation's cancellation and
  admits live frame and suspended-state storage before creating or pushing body state. This mirrors AD-001's separation of total from short-circuit
  evaluation and contrasts with FR-007's short-circuit Boolean connectives: a function reads every one
  of its arguments as a completed value, so no argument's value can cause another to go unread.
- The code generator shall lower source-level applications to the runtime-managed call-frame
  mechanism. Both a standalone expression root and function call receive shared bounds and storage;
  each nested request uses the same context.
- `evaluate` on an expression checked against a different package returns
  a stopped evaluation carrying `ForeignCheckedExpression` before entering the body, and
  `check_expression` checks parameter and result types only.
- A checked body that requests a function absent from its own package returns
  `CheckedInvariant { cause: UnknownCheckedFunction }`. Direct host re-entry into an active checked
  package returns `CheckedInvariant { cause: PackageReentry }` before any nested body runs. These checked-program failures retain their
  distinct causes and remain internal faults.
- A function whose declared operator requirements no registered backend can discharge settles
  `unsupported` with a warning naming the required capability. FR-009's negotiators decide that
  disposition over the function's declared requirements, before any application and without evaluating a body; it is a provider disposition, so it is never an `Outcome` variant, never an
  `InputRefusal`, and never a value `call` or `evaluate` returns.
- `InputRefusal` is decided before the function's body runs: an unknown function
  name, an argument count or kind mismatch against the checked signature, or an argument
  `Value::Reference` the supplied `ObjectEnvironment` cannot resolve, each refuse call input without entering the body.
- The runtime SHALL use `Body` as a factory for resumable state in place of a synchronous
  evaluator closure and `Frame::call`. For each invocation the
  generated producer creates owned state containing its next instruction, bound values and the
  destination for a child's result. The runtime invokes one transition at a time with either the
  initial arguments or a completed child value; a transition returns either a request to
  call a named checked function with completed arguments, or a final `Outcome<Value>`. The suspended
  parent state remains in an explicit runtime-owned call-frame stack. The runtime validates the child call, polls cancellation and admits storage before creating or
  pushing its state, and resumes the parent with the child's value after
  successful completion. A stopped child outcome propagates without evaluating later arguments or body
  work. The scheduler SHALL return to its loop between transitions; neither a generated transition
  nor the scheduler recursively invokes another body transition. `CheckedPackage::call` and
  `CheckedPackage::evaluate` seed that scheduler, while generated nested applications use only its
  call request. There is no synchronous nested-call path in the generated-body contract.
- The generated-oracle producer owns the lowering of every function and standalone-expression root
  into that resumable state, including left-to-right argument evaluation and result destinations.
  It SHALL emit finite transitions free of direct recursive applications and supply the retained
  size of opaque generated state, including additional owned payload. The caller's storage owner
  admits the concrete state allocation and that declared payload before creating a state. Generated
  body implementation remains responsible for resource admission inside its transition and truthful
  declared storage. Arbitrary host bodies are outside the generated-program guarantee; interface
  conformance alone does not prove their totality.
- The runtime-managed frame stack grows independently of the native stack. A finite owner-local
  storage budget bounds live frames, suspended body states and pending arguments/results. Admission
  covers the state and pending payload before growth and releases temporary leases on pop, refusal,
  physical stop or cancellation. A retained lease follows transferred ownership. The runtime polls
  cancellation on entry and before each transition and child call, propagating the observed cause.
  A stopped child never resumes its parent. Resource and cancellation stops do not alter static
  totality. Direct host re-entry into an active package retains `PackageReentry`.

The existing `filament_contract_runtime::exact` names above describe the current
ported surface. At AD-004 step 5 the accepted consumer calls the FSL-owned
evaluation leaf through IR-583's shared interface with IR-590's usable
`no_std + alloc` implementation; RT does not retain an evaluator copy or
compatibility path. RT acceptance covers both an admitted checked input and a
CG-generated resumable body. The native execution check uses a 512 KiB thread
stack with admitted frame and state storage, and tests a bounded refusal and cleanup.

## Acceptance Criteria

| ID | Criteria | Verification |
|----|----------|--------------|
| FR-273-AC-1 | `CheckedPackage::call` and `CheckedPackage::evaluate` are called only against a package `PackageDeclarations::check` admitted under `CheckMode::Linked`; a package this crate's `PackageDeclarations::check` rejects is never applied. | Test (TC-194) |
| FR-273-AC-2 | Declared arity is decided before per-argument checks; each argument's value kind and references are validated in parameter order before running the function body. Frame and state storage is admitted and cancellation polled before body entry. | Test (TC-194) |
| FR-273-AC-3 | Arity, value-kind and dangling-reference input mismatches and an unknown function name each return the matching `InputRefusal` without body effects. | Test (TC-194) |
| FR-273-AC-4 | A function whose declared operator requirements no registered backend can discharge negotiates `unsupported`, naming the required capability, before any application; the disposition is never an `Outcome` variant, never an `InputRefusal`, and takes no execution context. | Test (TC-195) |
| FR-273-AC-6 | `CheckMode::Kernel` application is out of scope: no test in this requirement's corpus applies a package checked only under `CheckMode::Kernel`. | Inspection (TC-194) |
| FR-273-AC-7 | A checked, decreasing function completes 4,096 runtime-managed calls on a 64 KiB native stack with sufficient frame/state storage. Across depths 1, 128 and 4,096, at most one generated-body transition is active and inspection shows the scheduler returns to one loop between transitions. | Test (TC-194) |
| FR-273-AC-8 | Foreign checked expression, unknown function requested within a checked body and direct host package re-entry carry `ForeignCheckedExpression`, `UnknownCheckedFunction` and `PackageReentry` respectively. Host re-entry refuses before nested body effects; none is an ordinary input refusal. | Test (TC-194) |
| FR-273-AC-9 | An admitted chain of calls completes at its exact frame/state storage bound; one below the needed storage refuses before creating the next state, with a typed physical storage stop. Temporary leases are reclaimed on stop and success, and a subsequent admitted invocation succeeds. Static totality remains unchanged. | Test (TC-194) |
| FR-273-AC-10 | In a call with two argument applications and an enclosing application, execution is left argument, right argument, then enclosing body. Cancellation observed after entry before the next selected transition propagates directly, runs no later body or parent continuation, and releases the suspended states. | Test (TC-194) |
| FR-273-AC-11 | A resumable body transition returns a child-call request while its owned parent state retains live locals and the child-result destination; after the child completes, the runtime resumes that parent with the child's value and does not invoke a second body transition from within the first. A stopped child propagates without resuming the parent. | Test (TC-194) |
| FR-273-AC-12 | After AD-004 step 5, the RT consumer invokes both an admitted checked input and a CG-generated resumable body through the same FSL-owned evaluation-leaf interface with `std` disabled; for each shared input the semantic outcome or typed refusal, source location and loss equal FSL's std reference. Shared inputs include a completed decimal rounding with a nonempty `ValueLoss::Decimal`, a completed IEEE operation or conversion with a nonempty `ValueLoss::IeeeFlags` or `ValueLoss::IeeeExact`, and an outcome stopped at an executed expression node whose `Evaluation.location` equals that node's declaration origin and child-index path. Completed evaluations have `location: None`, and their `LocatedLoss` entries retain producing-node locations in evaluation order. A call stopped before any expression node runs has `location: None` and no losses. No RT-local evaluator body or compatibility route supplies either result. | Test (TC-194) |
| FR-273-AC-13 | On a native thread with a 512 KiB stack, the admitted checked decreasing `count(100000)` and a generated-body call for the same input through the consumed no_std evaluator each return `100000` with sufficient frame/state storage. One below the required storage stops with the typed physical storage cause, releases temporary storage and succeeds when retried with sufficient storage. The successful semantic outcome agrees with FSL's std reference. | Test (TC-194) |
| FR-273-AC-14 | RT-local identity-free package function parameter/result checks and standalone-expression parameter/result checks preserve admitted types and the original semantic refusal cause, location and order through `try_check_type`. A dedicated allocator test denies actual owner worklist allocation after fixture construction at each of these four consumer positions; the result is the typed native reservation cause, retains `Allocation` with the owner's request unit and amount, publishes no checked result, and returns without aborting or allocating to project the error. An identical retry with allocation enabled succeeds. Explicit owner-error projection controls distinguish physical capacity, allocation and workspace limit stops while preserving the original needed information; they do not substitute for real allocation-denial evidence. The linked `filament-integration` consumer PR supplies the unknown-composite identity-bearing controls from actual producer-admitted values; RT neither mints their identities nor depends on FSL or IR. | Test, Inspection |

## Kernel ownership

The function-application surface (`Frame`, `Body`, `CheckedPackage`, `Evaluation`, `plan_call`) is
not in `filament-exact` today. Under [FR-275](./FR-275-single-exact-kernel.md) the runtime's copy of it
is part of the residue: ported FSL code that is not authorized, with no exception, no expiry and no
approval. It runs over the `filament-exact` `Value`, `Bounds`, `StorageBudget` and `Outcome`. It is to be deleted; FSL
is to own it (QSL-358, as relayed) and the runtime is to consume it. How the runtime handles the copy until then is an open
owner decision. The "port of the authority" wording above describes that source.

## Dependencies

- **Upstream**: [FR-006](./FR-006-exact-outcomes-and-accounting.md); [FR-008](./FR-008-composite-collection-and-equality.md);
  [FR-009](./FR-009-i13-backend-negotiation.md);
  `ix://agent-ix/filament-specification` (FR-146, `expressions/FR-146-check-total-pure-functions.md`);
  filament-spec-language. The kernel owns the typed checked-invariant and stop vocabulary.
- **Producer**: `ix://agent-ix/filament-contract-codegen/FR-021` owns emitted resumable body states,
  argument order and continuation slots. Its current synchronous-closure contract requires an
  amendment to use the runtime's new stepping interface before a generated oracle can satisfy this
  requirement.
