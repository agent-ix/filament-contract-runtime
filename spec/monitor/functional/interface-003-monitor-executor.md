---
id: interface_003
title: "Owned monitor initializer and bounded entry machine"
type: interface
relationships:
  - target: ix://agent-ix/filament-contract-runtime/FR-276
    type: references
  - target: ix://agent-ix/filament-contract-runtime/interface_002
    type: references
---
# [interface-003] Owned monitor initializer and bounded entry machine

## Contract

```yaml
name: MonitorExecutor
ownership: filament-contract-runtime
feature: exact
associated_types:
  - BuildPlan
  - StepBudget
  - StepResource
  - StepResourceStop
  - Monitor
  - MonitorFailureCode
  - MonitorFailure
  - ExecutionSite
  - ExecutorInvariantCode
  - ExecutorInvariantFailure
  - AdmissionFailure
operations:
  - name: build_monitor
    inputs: [plan, cancel]
    output: Monitor
    semantics: retain the fixed owner, prepare bounded scratch, and execute init once
  - name: inspect_monitor_state
    inputs: [monitor]
    output: Value
    semantics: borrow the complete canonical state returned by init
  - name: inspect_monitor_program
    inputs: [monitor]
    output: Program
    semantics: borrow the fixed retained owner without a rebind operation
  - name: inspect_step_budget
    inputs: [monitor]
    output: StepBudget
    semantics: inspect explicit operating limits independent of semantic premises
  - name: replace_step_budget
    inputs: [monitor, budget, cancel]
    output: Monitor
    semantics: replace operating scratch and limits atomically without changing state or owner
invariants:
  - the machine stores operand addresses rather than mirrored semantic values
  - no source package parser, formula reconstruction or host body callback
  - shared membership and shared type equality own conformance
  - execution visits the selected entry path, not a package-wide node census
  - operating stops are not temporal outcomes or executor invariant failures
```

## Operations

### build_monitor

`monitor::build(BuildPlan { program, budget }, cancel: &Cancel)` returns `Result<Monitor,
MonitorFailure>`. The input Program is the immutable owner of interface-002;
the reader/driver has already admitted and independently bound its complete program.
Build consumes no event, produces no obligation result and runs the selected init
entry once. Each successful build owns a separate mutable state replacement slot.
Immutable canonical Arc-backed values may share their underlying storage.

Failure returns no usable partial monitor. Allocation or budget exhaustion uses the
resource channel. Cancellation uses the independent cancelled channel and retains the observed
cause. A broken evaluated program uses the terminal invariant channel and original typed cause/site.
Native membership failures retain the original SuppliedAdmissionError and resolvable arena in
`admission`; the arena's native storage lease remains live until the diagnostic drops. A
successful admission releases its temporary arena before further value measurement. Its typed
stop retains the actual limit, physical or cancellation cause. Before an
arena exists, `path_capacity` retains the native path capacity request. No arbitrary allocator-OOM
recovery is promised.

| Param | Type | Multiplicity | Constraints |
| --- | --- | --- | --- |
| plan | BuildPlan | 1..1 | |
| cancel | Cancel | 1..1 | |

Returns: Monitor[1..1]

BuildPlan has exactly `program: ValueArc<Program>` and `budget: StepBudget`. StepBudget
contains `work: u64`, `scalar: ValueLimits`, `stack_frames: usize`,
`scratch_elements: usize`, `scratch_bytes: usize` and `retained_bytes: usize`.
Zero is a real ceiling. Each invocation uses shared bounds containing the caller's actual
cancellation handle. Native scalar failures retain their `Stop` and site in `ScalarFailure`;
`StepResourceStop` represents discrete interpreter and membership limits, stack/scratch
and path capacity. A discrete stop after selection retains its `ExecutionSite`, limit,
spent use and requested amount. The retained Program qualifies that site and
`source_node()` resolves the original source key. Direct machine stops retain their original Stop. The State,
including its exact Integer event_position, remains canonical.

One continuation dispatch counts one discrete visit. A nontrivial conformance walk counts
its shared supplied-membership events against the same remaining visit budget. Stack and scratch
limits bound explicit continuations, operands and projection addresses. Invocation scratch and
retained canonical storage use owner-local leases acquired before growth. Temporary leases release
on rollback, and retained leases cover committed State, progress and every outstanding
returned MonitorStep. Their bytes release from the current retained owner on replacement
of State/progress or drop of the step. The caller's
handle is polled on entry and during interpreter, membership and collection traversal. Resource or
cancellation stops leave input, baseline and State unchanged and allow retry with an admitted
context. Semantic and invariant failures retain their terminal behavior.

Immutable already-admitted literals and arguments retain their type facts. Shared
`same_type` equality for each relevant expression edge is cached once at build using the
actual invocation `&Bounds`, so
identical-type helper calls do not repeatedly walk the entire State. A nonidentical
edge invokes shared bounded value admission. Selected type facts and union member lookups
also consume the invocation's `&Bounds` and preserve any native Stop at the selected site.
The equality caches contain only booleans over retained edges and are not another
executable representation. Preparing them is linear in the supplied relevant nodes
and edges, apart from the shared type comparisons themselves. No per-step package
scan, key sort or whole-function census occurs.

The initial machine executes the existing Literal, owning Argument, Call and lazy If
operations iteratively. Recursive calls spend the same budget and cannot recurse on
the Rust stack. Further capabilities follow the actual producer closure (FSL #2106),
using ordinary shared operations; no append or temporal opcode fills a gap. Event,
watermark and gap dispatch remain the rest of IR-722; this initializer slice does not
claim the complete FR-276/TC-200 acceptance.

Outcome values remain canonical shared values, without an RT kind-name allow-list
or parallel status enum. QSpec #597 (FR-487-AC-12) names the missing admitted atom projection outcome
`Incomplete(LimitReached{limit: atom_projection, value: <AtomId integer>,
setting: monitor.atom_projection})`. Retaining and returning it requires no new
carrier, State field, root binding or API. It must not be translated into the
operating StepResourceStop channel. Initializer controls do not qualify this
producer-owned temporal outcome.

### inspect_monitor_state

`Monitor::state()` borrows the exact shared Value currently owned by this monitor.

| Param | Type | Multiplicity | Constraints |
| --- | --- | --- | --- |
| monitor | Monitor | 1..1 | |

Returns: Value[1..1]

### inspect_monitor_program

`Monitor::program()` borrows its ValueArc owner. There is no live rebind method.

| Param | Type | Multiplicity | Constraints |
| --- | --- | --- | --- |
| monitor | Monitor | 1..1 | |

Returns: Program[1..1]

### inspect_step_budget

`Monitor::step_budget()` returns the selected operating limits.

| Param | Type | Multiplicity | Constraints |
| --- | --- | --- | --- |
| monitor | Monitor | 1..1 | |

Returns: StepBudget[1..1]

### replace_step_budget

`Monitor::set_step_budget(budget, cancel: &Cancel)` prepares replacement scratch and
re-admits the entire live retained total, including all outstanding returned
`MonitorStep` leases, before changing any live field. A storage refusal, including a
replacement ceiling below that total, leaves the old budget, state and owner intact.
After a successful replacement, those leases remain linked to the replacement owner and
release their bytes when the owning step drops, even if the monitor has already dropped.

| Param | Type | Multiplicity | Constraints |
| --- | --- | --- | --- |
| monitor | Monitor | 1..1 | |
| budget | StepBudget | 1..1 | |
| cancel | Cancel | 1..1 | |

Returns: Monitor[1..1]

The Rust method returns `Result<(), MonitorFailure>` and mutates only on success.

## Features

| Feature | Kind |
| --- | --- |
| build_monitor | operation |
| inspect_monitor_state | operation |
| inspect_monitor_program | operation |
| inspect_step_budget | operation |
| replace_step_budget | operation |

## Acceptance Criteria

| ID | Criteria | Verification |
| --- | --- | --- |
| interface-003-AC-1 | A retained admitted program builds after preparation drops, executes its actual initializer and keeps its complete canonical State and fixed owner. Two builds have independent state slots, consume no event and produce no obligation result. | Test |
| interface-003-AC-2 | Zero or insufficient work, stack and scratch limits stop initialization through the resource channel and return no Monitor. A lazy If does not execute its unselected branch; a helper chain spends bounded explicit continuations without Rust recursion. | Test |
| interface-003-AC-3 | A dynamically wrong function result or operand reaches the shared conformance boundary and returns its typed failure rather than a false property result. Native limit/storage failures preserve the resource channel; observed cancellation retains its cause and cancellation channel. The same invocation handle reaches conformance and scalar operations; cancellation after entry or a resource failure commits nothing and permits a successful retry. | Test |
| interface-003-AC-4 | Replacing operating limits leaves the canonical State and fixed Program unchanged. Hold one or more returned MonitorStep values and replace the retained ceiling with a limit one byte below the total live retained State, progress and step bytes: refusal preserves the old limits and live reservations. Exact-fit replacement succeeds, leaves no spare retained bytes, and dropping a previously returned step releases its bytes under the replacement limit. A further step can use the reclaimed capacity. The step leases remain valid through monitor drop. No compatibility default or live rebind is exposed. | Test |
