// SPDX-License-Identifier: AGPL-3.0-or-later
//! Monitor ownership and initializer execution. Entry dispatch shares the same machine.

use alloc::boxed::Box;
use core::fmt;

use filament_exact::{Bounds, Cancel, FieldValue, NodeKey, Stop, StorageBudget, Value, ValueArc};
use filament_semantic_value::supplied_membership::{
    MembershipPathArena, PathArenaCapacity, SuppliedAdmissionError,
};
use ix_trace_rs::implements;

use super::{
    budget::{RetainedLease, RetainedStorage},
    vm, ExpressionId, FunctionId, Program, StepBudget, StepResourceStop,
};

/// Immutable admitted program and explicit operating budget for one fresh monitor.
pub struct BuildPlan {
    /// The one retained executable owner, independent of driver preparation.
    pub program: ValueArc<Program>,
    /// Operating limits, without changing any semantic plan premise.
    pub budget: StepBudget,
}

/// An arena address qualified by its retained program owner.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ExecutionSite {
    /// An expression's source key and inline path remain in the retained arena.
    Expression(ExpressionId),
    /// A function's complete source key remains in the retained arena.
    Function(FunctionId),
}

impl From<vm::Site> for ExecutionSite {
    fn from(site: vm::Site) -> Self {
        match site {
            vm::Site::Expression(id) => Self::Expression(id),
            vm::Site::Function(id) => Self::Function(id),
        }
    }
}

/// Stable class of an impossible evaluated-program condition.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ExecutorInvariantCode {
    /// A retained arena address cannot be resolved.
    Address,
    /// An argument escaped its owning invocation.
    ArgumentOwner,
    /// An invocation has the wrong number of operands.
    Arity,
    /// A continuation did not leave exactly its one result.
    ValueStack,
    /// An evaluated condition or Boolean operand is not Boolean.
    Condition,
    /// A selected record or tuple slot broke its admitted projection contract.
    Projection,
    /// A native scalar operation did not complete under its admitted contract.
    Scalar,
    /// A lexical binding was inactive or belonged to a different invocation.
    Binding,
    /// A body produced a value outside its admitted signature.
    Membership,
    /// A returned State holds more buffer or activation elements than the plan admits.
    StateBound,
}

/// A terminal executor defect, distinct from resources and temporal outcomes.
pub struct ExecutorInvariantFailure {
    /// Stable machine-readable class.
    pub code: ExecutorInvariantCode,
    /// Address within the retained owner; it is not a semantic identity.
    pub site: ExecutionSite,
    program: ValueArc<Program>,
}

impl ExecutorInvariantFailure {
    /// Borrow the original full source identity without minting another key.
    pub fn source_node(&self) -> Option<&NodeKey> {
        source_node(&self.program, self.site)
    }
}

impl fmt::Debug for ExecutorInvariantFailure {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ExecutorInvariantFailure")
            .field("code", &self.code)
            .field("site", &self.site)
            .finish_non_exhaustive()
    }
}

/// Native shared value-admission failure and its still-resolvable path arena.
pub struct AdmissionFailure {
    /// Source operation whose conformance check stopped.
    pub site: ExecutionSite,
    /// Native distinction between invalid data, limits, unsupported helpers and cancellation.
    pub failure: SuppliedAdmissionError,
    /// The original arena; no diagnostic path is flattened into a string.
    pub arena: MembershipPathArena,
    program: ValueArc<Program>,
}

impl AdmissionFailure {
    /// Borrow the operation's original source identity.
    pub fn source_node(&self) -> Option<&NodeKey> {
        source_node(&self.program, self.site)
    }
}

impl fmt::Debug for AdmissionFailure {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("AdmissionFailure")
            .field("site", &self.site)
            .field("failure", &self.failure)
            .finish_non_exhaustive()
    }
}

/// Original shared scalar result and retained source evidence of a stopped operation.
///
/// Only non-completed outcomes appear here; no partial scalar value is exposed.
pub struct ScalarFailure {
    /// Source operation whose native evaluation stopped.
    pub site: ExecutionSite,
    /// Original typed stop.
    pub stop: Stop,
    program: ValueArc<Program>,
}

impl ScalarFailure {
    /// Borrow the operation's complete original source identity.
    pub fn source_node(&self) -> Option<&NodeKey> {
        source_node(&self.program, self.site)
    }
}

impl fmt::Debug for ScalarFailure {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ScalarFailure")
            .field("site", &self.site)
            .field("stop", &self.stop)
            .finish_non_exhaustive()
    }
}

/// Stable build or entry failure channel; no partial transition is committed.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum MonitorFailureCode {
    /// Attached input data or its independent association was refused.
    Input,
    /// A source-body invariant has already terminated this monitor.
    Terminated,
    /// An operating budget or real storage request stopped initialization.
    Resource,
    /// The shared invocation cancellation handle stopped execution.
    Cancelled,
    /// An initializer broke the retained executable contract.
    Invariant,
    /// The shared conformance boundary returned its native failure.
    Admission,
}

/// A monitor failure is neither a Boolean verdict nor a temporal Incomplete/Failed.
#[derive(Debug)]
pub struct MonitorFailure {
    /// Stable category of the failed operation.
    pub code: MonitorFailureCode,
    /// Stable input-association refusal, when entry execution never began.
    pub input: Option<super::InputRefusal>,
    /// Present for an operating stop, preserving its actual request.
    pub resource: Option<Box<StepResourceStop>>,
    /// Present for a non-completed native scalar operation, retaining its original cause.
    pub scalar: Option<Box<ScalarFailure>>,
    /// A direct machine storage or cancellation stop, outside a scalar or membership operation.
    pub stop: Option<Box<Stop>>,
    /// Present for an evaluated-program defect.
    pub invariant: Option<Box<ExecutorInvariantFailure>>,
    /// Present for a native shared membership failure.
    pub admission: Option<Box<AdmissionFailure>>,
    /// Native path-arena identifier capacity refusal, before any arena exists.
    pub path_capacity: Option<Box<PathArenaCapacity>>,
}

impl fmt::Display for MonitorFailure {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "monitor operation stopped: {:?}", self.code)
    }
}
impl core::error::Error for MonitorFailure {}

/// One initialized state slot bound to one immutable executable owner.
///
/// Canonical values are immutable; cloning their Arc-backed record does not
/// create shared mutable monitor state. Each build owns its own replacement slot.
pub struct Monitor {
    pub(super) program: ValueArc<Program>,
    pub(super) state: Value,
    pub(super) budget: StepBudget,
    pub(super) machine: vm::Machine,
    pub(super) retained: RetainedStorage,
    pub(super) state_lease: RetainedLease,
    pub(super) progress_lease: Option<RetainedLease>,
    pub(super) baseline: Option<u64>,
    pub(super) progress: Option<filament_exact::Integer>,
    pub(super) terminated: bool,
}

impl Monitor {
    /// The complete canonical state returned by this monitor's initializer.
    pub fn state(&self) -> &Value {
        &self.state
    }
    /// Borrow this monitor's fixed program owner; no live rebind exists.
    pub fn program(&self) -> &ValueArc<Program> {
        &self.program
    }
    /// The explicitly selected operating limits.
    pub const fn step_budget(&self) -> StepBudget {
        self.budget
    }
    /// Replace operating limits atomically, preserving the program and state.
    ///
    /// A failed scratch reservation keeps the old machine and limits intact.
    #[implements("interface-003-AC-4")]
    pub fn set_step_budget(
        &mut self,
        budget: StepBudget,
        cancel: &Cancel,
    ) -> Result<(), MonitorFailure> {
        let bounds = Bounds::new(budget.scalar, cancel.clone());
        let machine = vm::Machine::new(&self.program, budget, &bounds)
            .map_err(|failure| build_failure(&self.program, failure))?;
        let workspace = machine
            .workspace()
            .map_err(|stop| build_failure(&self.program, stop.into()))?;
        // Validate unchanged retained values against new semantic constraints,
        // then atomically move the entire live aggregate to the new ceiling.
        // Outstanding MonitorStep leases remain linked to the same owner.
        self.state
            .checked_retained_bytes(&bounds, &workspace.storage)
            .map_err(|stop| build_failure(&self.program, stop.into()))?;
        if let Some(progress) = &self.progress {
            progress_bytes(progress, &bounds)
                .map_err(|failure| build_failure(&self.program, failure))?;
        }
        bounds
            .poll()
            .map_err(|stop| build_failure(&self.program, stop.into()))?;
        self.retained
            .replace_bound(filament_exact::length_amount(budget.retained_bytes))
            .map_err(|stop| build_failure(&self.program, stop.into()))?;
        self.machine = machine;
        self.budget = budget;
        Ok(())
    }
}

/// Retain the program, prepare bounded interpreter storage, and execute init once.
///
/// Build consumes no event and produces no obligation result. It does not promise
/// recovery from arbitrary allocator exhaustion. No driver borrow or host callback
/// completes the executable program.
#[implements("interface-003-AC-1", "interface-003-AC-2", "interface-003-AC-3")]
pub fn build(plan: BuildPlan, cancel: &Cancel) -> Result<Monitor, MonitorFailure> {
    let bounds = Bounds::new(plan.budget.scalar, cancel.clone());
    let mut machine = vm::Machine::new(&plan.program, plan.budget, &bounds)
        .map_err(|failure| build_failure(&plan.program, failure))?;
    let workspace = machine
        .workspace()
        .map_err(|stop| build_failure(&plan.program, stop.into()))?;
    let value = machine
        .invoke(
            &plan.program,
            plan.program.layout().entries.init,
            &[],
            plan.budget,
            &bounds,
            &workspace,
        )
        .map_err(|failure| build_failure(&plan.program, failure))?;
    let Value::Composite(_) = value else {
        return Err(build_failure(
            &plan.program,
            vm::Failure::Invariant {
                site: vm::Site::Function(plan.program.layout().entries.init),
                cause: vm::Broken::ValueStack,
            },
        ));
    };
    let layout = plan.program.layout();
    if let Some(cause) = state_defect(layout, &value) {
        return Err(build_failure(
            &plan.program,
            vm::Failure::Invariant {
                site: vm::Site::Function(layout.entries.init),
                cause,
            },
        ));
    }
    let retained = RetainedStorage::new(filament_exact::length_amount(plan.budget.retained_bytes))
        .map_err(|stop| build_failure(&plan.program, stop.into()))?;
    let state_lease = retain_value(&value, &bounds, &workspace.storage, &retained)
        .map_err(|failure| build_failure(&plan.program, failure))?;
    let state = value;
    Ok(Monitor {
        program: plan.program,
        state,
        budget: plan.budget,
        machine,
        retained,
        state_lease,
        progress_lease: None,
        baseline: None,
        progress: None,
        terminated: false,
    })
}

#[implements("interface-003-AC-3", "FR-276-AC-10")]
pub(super) fn retain_value(
    value: &Value,
    bounds: &Bounds,
    scratch: &StorageBudget,
    retained: &RetainedStorage,
) -> Result<RetainedLease, vm::Failure> {
    let bytes = value.checked_retained_bytes(bounds, scratch)?;
    Ok(retained.reserve(filament_exact::length_amount(bytes))?)
}

pub(super) fn retain_progress(
    value: &filament_exact::Integer,
    bounds: &Bounds,
    retained: &RetainedStorage,
) -> Result<RetainedLease, vm::Failure> {
    Ok(retained.reserve(progress_bytes(value, bounds)?)?)
}

fn progress_bytes(value: &filament_exact::Integer, bounds: &Bounds) -> Result<u64, vm::Failure> {
    bounds.poll()?;
    let bits = value.magnitude_bits();
    if bits > bounds.limits().integer_bits {
        return Err(Stop::ValueLimit {
            limit: filament_exact::LimitKind::IntegerBits,
            bound: bounds.limits().integer_bits,
            needed: filament_exact::Needed::Exact(bits),
        }
        .into());
    }
    let bytes = bits
        .div_ceil(8)
        .checked_add(filament_exact::length_amount(core::mem::size_of::<
            filament_exact::Integer,
        >()))
        .ok_or(Stop::Physical(filament_exact::PhysicalStop::Capacity {
            requested: filament_exact::Needed::Unrepresentable,
        }))?;
    Ok(bytes)
}

/// Compare sequence lengths with the plan capacities.
///
/// Each buffer may hold its capacity plus the one summary cell of an unbounded
/// past operator; activations hold at most the activation capacity.
pub(super) fn lengths_within_bounds<'a>(
    mut buffers: impl Iterator<Item = (usize, &'a filament_exact::Integer)>,
    activations: (usize, &filament_exact::Integer),
) -> bool {
    buffers.all(|(len, capacity)| filament_exact::Integer::from(len.saturating_sub(1)) <= *capacity)
        && filament_exact::Integer::from(activations.0) <= *activations.1
}

/// Read a returned State's sequence lengths against the plan capacities.
///
/// `None` means the State lacks a planned sequence slot (a shape defect, not a
/// bound violation). Entries are never interpreted.
pub(super) fn state_within_bounds(
    buffer_plan: &[super::Buffer],
    activation_capacity: &filament_exact::Integer,
    state: &Value,
) -> Option<bool> {
    let Value::Composite(record) = state else {
        return None;
    };
    let slots = record.slots();
    // Slots: now, history_start, buffer_0.., activations, event_position.
    let length = |index: usize| match slots.get(index.saturating_add(2)) {
        Some(FieldValue::Present(Value::Collection(sequence))) => Some(sequence.elements().len()),
        _ => None,
    };
    let mut buffers_hold = true;
    for (index, buffer) in buffer_plan.iter().enumerate() {
        buffers_hold &= lengths_within_bounds(
            core::iter::once((length(index)?, &buffer.capacity)),
            (0, activation_capacity),
        );
    }
    let activations = length(buffer_plan.len())?;
    Some(
        buffers_hold
            && lengths_within_bounds(core::iter::empty(), (activations, activation_capacity)),
    )
}

/// The invariant a returned State breaks, if any: a missing planned sequence
/// is a projection defect and only a length violation is `StateBound`.
pub(super) fn state_defect(layout: &super::Layout, state: &Value) -> Option<vm::Broken> {
    match state_within_bounds(&layout.buffers, &layout.activation_capacity, state) {
        Some(true) => None,
        Some(false) => Some(vm::Broken::StateBound),
        None => Some(vm::Broken::Projection),
    }
}

pub(super) fn source_node(program: &Program, site: ExecutionSite) -> Option<&NodeKey> {
    match site {
        ExecutionSite::Expression(id) => program.expression(id).map(|node| &node.key),
        ExecutionSite::Function(id) => program.function(id).map(|node| &node.key),
    }
}

#[implements("interface-003-AC-3", "interface-008-AC-2")]
pub(super) fn build_failure(program: &ValueArc<Program>, failure: vm::Failure) -> MonitorFailure {
    let mut result = MonitorFailure {
        code: MonitorFailureCode::Resource,
        input: None,
        resource: None,
        scalar: None,
        stop: None,
        invariant: None,
        admission: None,
        path_capacity: None,
    };
    match failure {
        vm::Failure::Input(native) => {
            let mut failure = build_failure(program, *native);
            if !matches!(
                failure.code,
                MonitorFailureCode::Resource | MonitorFailureCode::Cancelled
            ) {
                failure.code = MonitorFailureCode::Input;
                failure.input = Some(super::InputRefusal::Values);
                failure.invariant = None;
            }
            return failure;
        }

        vm::Failure::Scalar { site, stop } => {
            result.code = stop_code(&stop);
            if result.code == MonitorFailureCode::Invariant {
                result.invariant = Some(Box::new(ExecutorInvariantFailure {
                    code: ExecutorInvariantCode::Scalar,
                    site: site.into(),
                    program: ValueArc::clone(program),
                }));
            }
            result.scalar = Some(Box::new(ScalarFailure {
                site: site.into(),
                stop: *stop,
                program: ValueArc::clone(program),
            }));
        }

        vm::Failure::Kernel(stop) => {
            result.code = stop_code(&stop);
            result.stop = Some(Box::new(stop));
        }

        vm::Failure::Stop(mut stop) => {
            stop.program = stop.site.map(|_| ValueArc::clone(program));
            result.resource = Some(Box::new(stop));
        }
        vm::Failure::PathCapacity { site, capacity } => {
            let mut stop = StepResourceStop::storage(capacity.requested, Some(site.into()));
            stop.program = Some(ValueArc::clone(program));
            result.resource = Some(Box::new(stop));
            result.path_capacity = Some(Box::new(capacity));
        }
        vm::Failure::MembershipStop { mut stop, native } => {
            stop.program = Some(ValueArc::clone(program));
            result.resource = Some(Box::new(stop));
            result.admission = Some(Box::new(AdmissionFailure {
                site: native.site.into(),
                failure: native.failure,
                arena: native.arena,
                program: ValueArc::clone(program),
            }));
        }
        vm::Failure::Invariant { site, cause } => {
            result.code = MonitorFailureCode::Invariant;
            let code = match cause {
                vm::Broken::Address => ExecutorInvariantCode::Address,
                vm::Broken::ArgumentOwner => ExecutorInvariantCode::ArgumentOwner,
                vm::Broken::Arity => ExecutorInvariantCode::Arity,
                vm::Broken::ValueStack => ExecutorInvariantCode::ValueStack,
                vm::Broken::Condition => ExecutorInvariantCode::Condition,
                vm::Broken::Binding => ExecutorInvariantCode::Binding,
                vm::Broken::Projection => ExecutorInvariantCode::Projection,
                vm::Broken::StateBound => ExecutorInvariantCode::StateBound,
            };
            result.invariant = Some(Box::new(ExecutorInvariantFailure {
                code,
                site: site.into(),
                program: ValueArc::clone(program),
            }));
        }
        vm::Failure::Membership(native) => {
            let vm::MembershipFailure {
                site,
                failure,
                arena,
            } = *native;
            result.code = match &failure {
                SuppliedAdmissionError::Stopped { stop, .. } => stop_code(stop),
                SuppliedAdmissionError::Invalid { .. } => MonitorFailureCode::Invariant,
                SuppliedAdmissionError::Limit { .. } => MonitorFailureCode::Resource,
                SuppliedAdmissionError::UnsupportedHelper { .. } => MonitorFailureCode::Admission,
            };
            if result.code == MonitorFailureCode::Invariant {
                result.invariant = Some(Box::new(ExecutorInvariantFailure {
                    code: ExecutorInvariantCode::Membership,
                    site: site.into(),
                    program: ValueArc::clone(program),
                }));
            }
            result.admission = Some(Box::new(AdmissionFailure {
                site: site.into(),
                failure,
                arena,
                program: ValueArc::clone(program),
            }));
        }
    }
    result
}

fn stop_code(stop: &Stop) -> MonitorFailureCode {
    match stop {
        Stop::Cancelled { .. } => MonitorFailureCode::Cancelled,
        Stop::ValueLimit { .. } | Stop::Physical(_) => MonitorFailureCode::Resource,
        Stop::Semantic(_) => MonitorFailureCode::Invariant,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use filament_exact::{
        CancelCause, Integer, LimitKind, Needed, PhysicalStop, Refusal, SemanticStop, StorageClass,
        ValueLimits,
    };
    use ix_trace_rs::trace;

    fn within(buffer: usize, activations: usize) -> bool {
        let capacity = Integer::from(22_u64);
        lengths_within_bounds(
            core::iter::once((buffer, &capacity)),
            (activations, &Integer::from(2_u64)),
        )
    }

    #[trace("TC-200", "FR-276-AC-12")]
    #[test]
    fn state_bound_admits_capacity_plus_summary_cell_and_activation_capacity() {
        assert!(within(0, 0));
        assert!(within(22, 2));
        assert!(within(23, 2));
    }

    #[trace("TC-200", "FR-276-AC-12")]
    #[test]
    fn state_bound_refuses_one_buffer_element_or_activation_beyond() {
        assert!(!within(24, 2));
        assert!(!within(23, 3));
    }

    #[trace("interface-003-AC-3")]
    #[test]
    fn retained_replacement_admits_new_owner_before_prior_release() {
        let bounds = Bounds::new(
            ValueLimits {
                integer_bits: 32,
                decimal_digits: 32,
                scale_expansion: 32,
                text_input_bytes: 32,
                text_scalars: 32,
                normalized_scalars: 32,
                unit_edges: 32,
                value_occurrences: 32,
            },
            Cancel::new(),
        );
        let scratch = StorageBudget::new(StorageClass::Workspace, 4096);
        let value = Value::Boolean(true);
        let bytes =
            filament_exact::length_amount(value.checked_retained_bytes(&bounds, &scratch).unwrap());
        let retained = RetainedStorage::new(bytes).unwrap();
        let prior = retain_value(&value, &bounds, &scratch, &retained)
            .ok()
            .unwrap();
        assert!(
            matches!(retain_value(&Value::Boolean(false), &bounds, &scratch, &retained),
            Err(vm::Failure::Kernel(Stop::Physical(PhysicalStop::WorkspaceLimit {
                class: StorageClass::Retained, bound, requested: Needed::Exact(requested)
            }))) if bound == bytes && requested == bytes.saturating_mul(2))
        );
        assert_eq!(retained.live(), bytes);
        drop(prior);
        assert!(retain_value(&Value::Boolean(false), &bounds, &scratch, &retained).is_ok());
    }

    #[trace("interface-003-AC-3", "interface-008-AC-2")]
    #[test]
    fn shared_stops_keep_cancellation_resource_and_semantic_classes_distinct() {
        assert_eq!(
            stop_code(&Stop::Cancelled {
                cause: CancelCause::Deadline
            }),
            MonitorFailureCode::Cancelled
        );
        assert_eq!(
            stop_code(&Stop::ValueLimit {
                limit: LimitKind::IntegerBits,
                bound: 2,
                needed: Needed::Exact(3)
            }),
            MonitorFailureCode::Resource
        );
        assert_eq!(
            stop_code(&Stop::Physical(PhysicalStop::Allocation {
                requested_bytes: 16
            })),
            MonitorFailureCode::Resource
        );
        assert_eq!(
            stop_code(&Stop::Semantic(SemanticStop::Refused(
                Refusal::CheckedInvariant {
                    cause: filament_exact::CheckedInvariantCause::CollectionElementNotAdmitted
                }
            ))),
            MonitorFailureCode::Invariant
        );
    }
}
