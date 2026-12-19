---
id: AD-002
title: Function application boundary
type: ArchitectureDescription
status: accepted
owner: runtime-maintainers
system: filament-contract-runtime v0.1
relationships:
  - target: ix://agent-ix/filament-contract-runtime/FR-273
    type: realizes
---
# Function application boundary

## System Boundary

The optional `exact` feature retains the existing function-application implementation
in `src/exact/expression.rs`, exposed by `src/exact/mod.rs`. Exact values, operations,
outcomes and value/storage bounds belong to `filament-exact`; type environments, object closures and
stop conversion belong to `filament-semantic-value`. RT is not a second semantic authority
for those shared values.

The remaining expression implementation is a temporary staged exception under
[IR-1009](https://linear.app/agent-ix/issue/IR-1009), recorded by IR-1293. It preserves
existing function application while the usable shared `no_std + alloc` evaluator is
deferred. IR-590 and IR-584 are not newly planned or staffed by this decision. This
exception authorizes no new evaluator copy, semantic expansion or compatibility layer.

## Views

The caller supplies declarations and generated resumable body states. Admission through
`PackageDeclarations::check` refuses unsupported checking mode, duplicate names and
undischarged measure declarations before publishing a callable package. RT does not
inspect an upstream AST or prove an arbitrary host body pure, terminating or defined;
those are the upstream admission obligations. `CheckingLimits::nodes` is carried but
cannot count a generated body that exposes no AST.

`plan_call` and `plan_evaluation` validate arguments and the checked-expression/package
association before body execution. `CheckedPackage::call` validates the inputs, polls the shared
cancellation handle and admits live storage before starting the generated body. `evaluate` uses the
same context for its root and all requested children. Both retain typed input refusals, shared kernel
stops and location/loss evidence.

Execution owns suspended states in an explicitly admitted heap stack. A state factory declares
its additional owned storage so the runtime can acquire a lease before creating the state.
Pending inputs and retained results have corresponding owner leases. The loop invokes one
transition at a time and polls the original cancellation handle before dispatch and child entry.
On pop or stop, suspended-state storage is released. A stopped child does not resume its parent.
A package re-entry remains a typed invariant refusal. The runtime propagates fallible storage
admission and allocation causes directly. RT introduces no ambient I/O.

## Decisions

Function calls are distinct from the runtime-owned lazy Boolean connective. Backend
negotiation remains in `scalar` under FR-009 and outside function evaluation. Only
`CheckMode::Linked` admits a callable package; `Kernel` is refused. Caller-supplied
upstream-discharge markers are admission inputs, not proofs reconstructed by RT.

The existing port and its public path remain only within IR-1009's recorded exception.
The exception expires when the shared evaluator implementation/ownership lands and
passes RT's governed `no_std` target acceptance for checked-input and generated-body
execution. The RT/paired-CG adoption removes the local expression implementation and
old public path in that cutover. An interface alone does not satisfy this expiry.
The end state has one shared owner; it introduces no alias, fallback or compatibility
wrapper. FR-273 and FR-275's deferred end-state criteria retain their meaning and
remain open until their actual evidence lands.

Runtime-maintainers own the exception review when this source, a dependency or shared
evaluator availability changes. AD-003 defines the reviewed dependency-direction check.

## Risks

A generated host body is not an admitted source AST, so the runtime cannot independently
establish its semantic proof obligations. The current `Evaluation` paths return no
location and an empty losses list; this architecture acceptance does not claim otherwise.
The package-instance counter is finite and wraps at its integer width; it is not a
permanent content identity. These limits remain visible during the IR-1009 staged period.

The explicit scheduler and shared payloads have native controls under FR-273/FR-278;
architecture review is not a Kani or IEEE qualification. Former CBMC-oriented
`DepthGuard` and inline-value-size descriptions do not describe the current source.
