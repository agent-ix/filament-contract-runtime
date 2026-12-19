// SPDX-License-Identifier: AGPL-3.0-or-later
//! Iterative execution of ordinary retained expressions, with no source evaluator.

mod collections;
mod folding;
mod mapping;
mod unions;

use alloc::{boxed::Box, rc::Rc, vec::Vec};
use core::cell::Cell;
use ix_trace_rs::implements;

use filament_exact::{
    Bounds, CollectionValue, CompositeValue, FieldValue, Integer, IntegerArithmetic,
    IntegerInterval, LimitKind, Needed, OrderedOperands, Outcome, PhysicalStop, Stop,
    StorageBudget, StorageClass, StorageLease, UnionValue, Value, ValueArc, ValueType,
};
use filament_semantic_value::{
    declaration::{CompositeShape, TypeEnvironment},
    supplied_membership::{
        InvalidMembershipCause, MembershipLocus, MembershipPart, MembershipPathArena,
        PathArenaCapacity, SuppliedAdmissionError, SuppliedMembershipBudget,
    },
};

use super::budget::{StepBudget, StepResource, StepResourceStop};
use super::{ExpressionId, FunctionId, LocalId, Operation, Program};

#[derive(Clone, Copy, Debug)]
pub(super) enum Site {
    Expression(ExpressionId),
    Function(FunctionId),
}

#[derive(Clone, Copy, Debug)]
pub(super) enum Broken {
    Address,
    ArgumentOwner,
    Arity,
    ValueStack,
    Condition,
    Binding,
    Projection,
    StateBound,
}

pub(super) enum Failure {
    Input(Box<Failure>),
    Scalar {
        site: Site,
        stop: Box<Stop>,
    },
    Kernel(Stop),
    Stop(StepResourceStop),
    Invariant {
        site: Site,
        cause: Broken,
    },
    Membership(Box<MembershipFailure>),
    MembershipStop {
        stop: StepResourceStop,
        native: Box<MembershipFailure>,
    },
    PathCapacity {
        site: Site,
        capacity: PathArenaCapacity,
    },
}

pub(super) struct MembershipFailure {
    pub(super) site: Site,
    pub(super) failure: SuppliedAdmissionError,
    pub(super) arena: MembershipPathArena,
}

impl From<StepResourceStop> for Failure {
    fn from(stop: StepResourceStop) -> Self {
        Self::Stop(stop)
    }
}

impl From<Stop> for Failure {
    fn from(stop: Stop) -> Self {
        Self::Kernel(stop)
    }
}

fn scalar_stop(site: Site, stop: Stop) -> Failure {
    Failure::Scalar {
        site,
        stop: Box::new(stop),
    }
}

fn broken(site: Site, cause: Broken) -> Failure {
    Failure::Invariant { site, cause }
}

#[derive(Clone, Copy)]
enum Operand {
    Literal(ExpressionId),
    Supplied(usize),
    // Select one immutable canonical primitive; this is not another Value type.
    BooleanConstant(bool),
    Projection(usize),
    Computed(usize),
}

enum Projection {
    Sequence {
        owner: ValueArc<CollectionValue>,
        position: usize,
    },
    Composite {
        owner: ValueArc<CompositeValue>,
        position: usize,
    },
    Union {
        owner: ValueArc<UnionValue>,
        position: usize,
    },
}

impl Projection {
    fn value(&self) -> Option<&Value> {
        match self {
            Self::Sequence { owner, position } => owner.elements().get(*position),
            Self::Composite { owner, position } => match owner.slots().get(*position)? {
                FieldValue::Present(value) => Some(value),
                _ => None,
            },
            Self::Union { owner, position } => owner.payload().get(*position),
        }
    }
}

#[derive(Clone, Copy)]
struct Scope {
    function: FunctionId,
    start: usize,
    len: usize,
    invocation: u64,
}

#[derive(Clone, Copy)]
struct ActiveBinding {
    invocation: u64,
    operand: Operand,
}

enum Frame {
    FoldStart {
        expression: ExpressionId,
        scope: Scope,
    },
    FoldNext(folding::FoldState),
    FoldBody(folding::FoldState),
    MapStart {
        expression: ExpressionId,
        scope: Scope,
    },
    MapNext(mapping::MapState),
    MapBody(mapping::MapState),
    Unary {
        expression: ExpressionId,
    },
    Equality {
        expression: ExpressionId,
    },
    SequenceElement {
        expression: ExpressionId,
        position: usize,
        scope: Scope,
    },
    Construct {
        expression: ExpressionId,
        values: usize,
    },
    ConstructCheck {
        expression: ExpressionId,
        position: usize,
    },
    Scalar {
        expression: ExpressionId,
    },
    TupleElement {
        expression: ExpressionId,
    },
    BooleanLeft {
        expression: ExpressionId,
        scope: Scope,
    },
    BooleanRight {
        expression: ExpressionId,
    },
    Bind {
        expression: ExpressionId,
        scope: Scope,
    },
    Restore {
        expression: ExpressionId,
        slot: usize,
        previous: Option<ActiveBinding>,
        invocation: u64,
    },
    Evaluate {
        expression: ExpressionId,
        scope: Scope,
    },
    Choose {
        expression: ExpressionId,
        scope: Scope,
    },
    Check {
        expression: ExpressionId,
        edge: usize,
    },
    Apply {
        expression: ExpressionId,
        values: usize,
    },
    Return {
        function: FunctionId,
        arguments: usize,
        values: usize,
    },
}

impl Frame {
    fn site(&self) -> Site {
        match self {
            Self::FoldNext(state) | Self::FoldBody(state) => Site::Expression(state.expression()),
            Self::MapNext(state) | Self::MapBody(state) => Site::Expression(state.expression()),
            Self::FoldStart { expression, .. }
            | Self::MapStart { expression, .. }
            | Self::Unary { expression }
            | Self::Equality { expression }
            | Self::SequenceElement { expression, .. }
            | Self::Construct { expression, .. }
            | Self::ConstructCheck { expression, .. }
            | Self::Scalar { expression }
            | Self::TupleElement { expression }
            | Self::BooleanLeft { expression, .. }
            | Self::BooleanRight { expression }
            | Self::Bind { expression, .. }
            | Self::Restore { expression, .. }
            | Self::Evaluate { expression, .. }
            | Self::Choose { expression, .. }
            | Self::Check { expression, .. }
            | Self::Apply { expression, .. } => Site::Expression(*expression),
            Self::Return { function, .. } => Site::Function(*function),
        }
    }
}

struct Checks {
    expressions: Vec<Vec<bool>>,
    returns: Vec<bool>,
}

impl Checks {
    #[implements("interface-003-AC-3")]
    fn new(
        program: &Program,
        bounds: &Bounds,
        storage: &StorageBudget,
        lease: &mut StorageLease,
    ) -> Result<Self, Failure> {
        let mut expressions = reserved_vec(program.parts.expressions.len(), lease)?;
        for (index, expression) in program.parts.expressions.iter().enumerate() {
            let site = Site::Expression(ExpressionId(index));
            bounds.poll().map_err(|stop| scalar_stop(site, stop))?;
            let same = |left: &ValueType, right: &ValueType| {
                program
                    .types()
                    .same_type(left, right, bounds)
                    .map_err(|stop| scalar_stop(site, stop))
            };
            let mut edges = Vec::new();
            match &expression.operation {
                Operation::Literal(_)
                | Operation::Argument { .. }
                | Operation::BooleanNot { .. }
                | Operation::BooleanAnd { .. }
                | Operation::BooleanOr { .. }
                | Operation::TupleElement { .. }
                | Operation::RecordField { .. }
                | Operation::IntegerAdd { .. }
                | Operation::IntegerSubtract { .. }
                | Operation::IntegerMultiply { .. }
                | Operation::IntegerNegate { .. }
                | Operation::IntegerOrder { .. }
                | Operation::Equality { .. }
                | Operation::UnionIs { .. }
                | Operation::UnionPayload { .. }
                | Operation::SequenceSize { .. }
                | Operation::SequenceFlatten { .. }
                | Operation::SequenceFilter { .. } => {}
                Operation::Record { .. }
                | Operation::Tuple { .. }
                | Operation::Union { .. }
                | Operation::Sequence { .. } => {
                    let operands = super::construction::operands(program, ExpressionId(index))
                        .ok_or_else(|| broken(site, Broken::Address))?;
                    edges = reserved_vec(operands.len(), lease)?;
                    for (position, operand) in operands.iter().enumerate() {
                        let child = program
                            .expression(*operand)
                            .ok_or_else(|| broken(site, Broken::Address))?;
                        let expected = super::construction::expected(
                            program,
                            ExpressionId(index),
                            position,
                            bounds,
                            storage,
                        )
                        .map_err(|stop| scalar_stop(site, stop))?
                        .ok_or_else(|| broken(site, Broken::Address))?;
                        edges.push(same(&child.value_type, expected)?);
                    }
                }
                Operation::Local(binding) => {
                    let (_, source) = program
                        .bindings
                        .resolve(*binding)
                        .ok_or_else(|| broken(site, Broken::Binding))?;
                    let value_type = source
                        .value_type(&program.parts)
                        .ok_or_else(|| broken(site, Broken::Address))?;
                    edges = reserved_vec(1, lease)?;
                    edges.push(same(value_type, &expression.value_type)?);
                }
                Operation::SequenceMap { body, .. } => {
                    let value = program
                        .expression(*body)
                        .ok_or_else(|| broken(site, Broken::Address))?;
                    let ValueType::Collection(result) = &expression.value_type else {
                        return Err(broken(site, Broken::Address));
                    };
                    edges = reserved_vec(1, lease)?;
                    edges.push(same(&value.value_type, result.element())?);
                }
                Operation::SequenceFold { initial, body, .. } => {
                    edges = reserved_vec(2, lease)?;
                    for child in [initial, body] {
                        let value = program
                            .expression(*child)
                            .ok_or_else(|| broken(site, Broken::Address))?;
                        edges.push(same(&value.value_type, &expression.value_type)?);
                    }
                }
                Operation::Let { body, .. } => {
                    let value = program
                        .expression(*body)
                        .ok_or_else(|| broken(site, Broken::Address))?;
                    edges = reserved_vec(1, lease)?;
                    edges.push(same(&value.value_type, &expression.value_type)?);
                }
                Operation::If {
                    when_true,
                    when_false,
                    ..
                } => {
                    edges = reserved_vec(2, lease)?;
                    for child in [when_true, when_false] {
                        let child = program
                            .expression(*child)
                            .ok_or_else(|| broken(site, Broken::Address))?;
                        edges.push(same(&child.value_type, &expression.value_type)?);
                    }
                }
                Operation::Call {
                    function,
                    arguments,
                } => {
                    let function = program
                        .function(*function)
                        .ok_or_else(|| broken(site, Broken::Address))?;
                    if function.parameters.len() != arguments.len() {
                        return Err(broken(site, Broken::Arity));
                    }
                    let count = arguments
                        .len()
                        .checked_add(1)
                        .ok_or_else(|| StepResourceStop::storage(usize::MAX, Some(site.into())))?;
                    edges = reserved_vec(count, lease)?;
                    for (argument, expected) in arguments.iter().zip(&function.parameters) {
                        let argument = program
                            .expression(*argument)
                            .ok_or_else(|| broken(site, Broken::Address))?;
                        edges.push(same(&argument.value_type, expected)?);
                    }
                    edges.push(same(&function.result, &expression.value_type)?);
                }
            }
            expressions.push(edges);
        }
        let mut returns = reserved_vec(program.parts.functions.len(), lease)?;
        for (index, function) in program.parts.functions.iter().enumerate() {
            let site = Site::Function(FunctionId(index));
            bounds.poll().map_err(|stop| scalar_stop(site, stop))?;
            let body = program
                .expression(function.body)
                .ok_or_else(|| broken(Site::Function(FunctionId(index)), Broken::Address))?;
            returns.push(
                program
                    .types()
                    .same_type(&body.value_type, &function.result, bounds)
                    .map_err(|stop| scalar_stop(site, stop))?,
            );
        }
        Ok(Self {
            expressions,
            returns,
        })
    }
}

struct Resources {
    limits: StepBudget,
    work: u64,
    elements: Rc<Cell<usize>>,
    bounds: Bounds,
    storage: StorageBudget,
}

fn storage_capacity() -> Stop {
    Stop::Physical(PhysicalStop::Capacity {
        requested: Needed::Unrepresentable,
    })
}

fn vector_bytes<T>(count: usize) -> Result<usize, Stop> {
    count
        .checked_mul(core::mem::size_of::<T>())
        .ok_or_else(storage_capacity)
}

fn reserved_vec<T>(count: usize, lease: &mut StorageLease) -> Result<Vec<T>, Stop> {
    let bytes = vector_bytes::<T>(count)?;
    let requested = u64::try_from(bytes).map_err(|_| storage_capacity())?;
    let total = lease
        .bytes()
        .checked_add(requested)
        .ok_or_else(storage_capacity)?;
    lease.resize(total)?;
    let mut result = Vec::new();
    result.try_reserve_exact(count).map_err(|_| {
        Stop::Physical(PhysicalStop::Allocation {
            requested_bytes: bytes,
        })
    })?;
    Ok(result)
}

struct ScratchLease {
    elements: Rc<Cell<usize>>,
    count: usize,
    _bytes: StorageLease,
}

impl Drop for ScratchLease {
    fn drop(&mut self) {
        self.elements
            .set(self.elements.get().saturating_sub(self.count));
    }
}

impl Resources {
    fn new(limits: StepBudget, bounds: &Bounds, storage: StorageBudget) -> Self {
        Self {
            limits,
            work: 0,
            elements: Rc::new(Cell::new(0)),
            bounds: bounds.clone(),
            storage,
        }
    }
    fn poll(&self, site: Site) -> Result<(), Failure> {
        self.bounds.poll().map_err(|stop| scalar_stop(site, stop))
    }

    #[implements("interface-010-AC-3")]
    fn visit(&mut self, site: Site) -> Result<(), Failure> {
        self.poll(site)?;
        let next = self.work.checked_add(1);
        if next.is_none_or(|next| next > self.limits.work) {
            return Err(StepResourceStop {
                resource: StepResource::Work,
                limit: Some(u128::from(self.limits.work)),
                spent: u128::from(self.work),
                requested: Integer::one(),
                site: Some(site.into()),
                program: None,
            }
            .into());
        }
        self.work = next.ok_or_else(|| StepResourceStop::storage(1, Some(site.into())))?;
        Ok(())
    }
    #[implements("interface-003-AC-2", "interface-008-AC-3", "interface-010-AC-3")]
    fn reserve<T>(
        &self,
        live: usize,
        count: usize,
        site: Site,
    ) -> Result<(Vec<T>, ScratchLease), Failure> {
        self.poll(site)?;
        let used = live.saturating_add(self.elements.get());
        if used
            .checked_add(count)
            .is_none_or(|total| total > self.limits.scratch_elements)
        {
            return Err(StepResourceStop {
                resource: StepResource::ScratchElements,
                limit: Some(self.limits.scratch_elements as u128),
                spent: used as u128,
                requested: Integer::from(count),
                site: Some(site.into()),
                program: None,
            }
            .into());
        }
        let mut bytes = self
            .storage
            .reserve(0)
            .map_err(|stop| scalar_stop(site, stop))?;
        let values = reserved_vec(count, &mut bytes).map_err(|stop| scalar_stop(site, stop))?;
        self.elements.set(
            self.elements
                .get()
                .checked_add(count)
                .ok_or_else(storage_capacity)?,
        );
        Ok((
            values,
            ScratchLease {
                elements: Rc::clone(&self.elements),
                count,
                _bytes: bytes,
            },
        ))
    }

    fn check_occurrences(&self, count: u64, site: Site) -> Result<(), Failure> {
        let bound = self.bounds.limits().value_occurrences;
        if count > bound {
            return Err(scalar_stop(
                site,
                Stop::ValueLimit {
                    limit: LimitKind::ValueOccurrences,
                    bound,
                    needed: Needed::Exact(count),
                },
            ));
        }
        self.poll(site)
    }

    fn copy_value(&self, value: &Value, site: Site) -> Result<Value, Failure> {
        value
            .checked_copy(&self.bounds, &self.storage)
            .map_err(|stop| scalar_stop(site, stop))
    }

    /// Execute the selected arithmetic expression using this invocation's real
    /// owner. No completed value exists until the kernel returns success.
    #[implements("interface-008-AC-1", "interface-008-AC-2")]
    fn integer_arithmetic(
        &self,
        site: Site,
        operation: IntegerArithmetic<'_>,
        bound: Option<&IntegerInterval>,
    ) -> Result<Value, Failure> {
        match filament_exact::evaluate_integer_arithmetic(
            operation,
            bound,
            &self.bounds,
            &self.storage,
        ) {
            Outcome::Completed(value) => Ok(Value::Integer(value)),
            Outcome::Stopped(stop) => Err(scalar_stop(site, stop)),
        }
    }
}

/// Invocation addresses, cached native type facts and canonical computed values.
pub(super) struct Machine {
    storage: StorageBudget,
    fixed_storage: StorageLease,
    checks: Checks,
    frames: Vec<Frame>,
    values: Vec<Operand>,
    arguments: Vec<Operand>,
    bindings: Vec<Option<ActiveBinding>>,
    touched_flags: Vec<bool>,
    touched: Vec<usize>,
    active_bindings: usize,
    active_folds: usize,
    projections: Vec<Projection>,
    computed: Vec<Value>,
}

/// The invocation's scratch owner counts the already-admitted interpreter
/// buffers. Native allocations that survive publication keep this owner alive;
/// the monitor separately admits their logical retention before committing.
pub(super) struct InvocationWorkspace {
    pub(super) storage: StorageBudget,
    _fixed: StorageLease,
}

impl InvocationWorkspace {
    fn new(bound: u64, fixed_bytes: u64) -> Result<Self, Stop> {
        let storage = StorageBudget::new(StorageClass::Pending, bound);
        let fixed = storage.reserve(fixed_bytes)?;
        Ok(Self {
            storage,
            _fixed: fixed,
        })
    }
}

impl Machine {
    pub(super) fn new(
        program: &Program,
        limits: StepBudget,
        bounds: &Bounds,
    ) -> Result<Self, Failure> {
        bounds.poll()?;
        let storage = StorageBudget::new(
            StorageClass::Pending,
            filament_exact::length_amount(limits.scratch_bytes),
        );
        let mut lease = storage.reserve(0)?;
        let checks = Checks::new(program, bounds, &storage, &mut lease)?;
        let frames = reserved_vec(limits.stack_frames, &mut lease)?;
        let values = reserved_vec(limits.scratch_elements, &mut lease)?;
        let arguments = reserved_vec(limits.scratch_elements, &mut lease)?;
        let mut projections = Vec::new();
        if program.parts.expressions.iter().any(|node| {
            matches!(
                node.operation,
                Operation::TupleElement { .. }
                    | Operation::RecordField { .. }
                    | Operation::UnionPayload { .. }
                    | Operation::SequenceFold { .. }
                    | Operation::SequenceMap { .. }
                    | Operation::SequenceFilter { .. }
            )
        }) {
            projections = reserved_vec(limits.scratch_elements, &mut lease)?;
        }
        let mut computed = Vec::new();
        if program.parts.expressions.iter().any(|node| {
            matches!(
                node.operation,
                Operation::IntegerAdd { .. }
                    | Operation::IntegerSubtract { .. }
                    | Operation::IntegerMultiply { .. }
                    | Operation::IntegerNegate { .. }
                    | Operation::Record { .. }
                    | Operation::Tuple { .. }
                    | Operation::Union { .. }
                    | Operation::Sequence { .. }
                    | Operation::SequenceSize { .. }
                    | Operation::SequenceFlatten { .. }
                    | Operation::SequenceMap { .. }
                    | Operation::SequenceFilter { .. }
            )
        }) {
            computed = reserved_vec(limits.scratch_elements, &mut lease)?;
        }
        let count = program.bindings.len();
        let mut bindings = reserved_vec(count, &mut lease)?;
        let mut touched_flags = reserved_vec(count, &mut lease)?;
        let touched = reserved_vec(count, &mut lease)?;
        bindings.resize(count, None);
        touched_flags.resize(count, false);
        Ok(Self {
            storage,
            fixed_storage: lease,
            bindings,
            touched_flags,
            touched,
            active_bindings: 0,
            active_folds: 0,
            projections,
            computed,
            checks,
            frames,
            values,
            arguments,
        })
    }

    pub(super) fn workspace(&self) -> Result<InvocationWorkspace, Stop> {
        InvocationWorkspace::new(self.storage.bound(), self.fixed_storage.bytes())
    }

    #[implements("interface-010-AC-3")]
    fn frame(&mut self, frame: Frame, resources: &Resources) -> Result<(), Failure> {
        if self.frames.len() >= resources.limits.stack_frames {
            return Err(StepResourceStop {
                resource: StepResource::Stack,
                limit: Some(resources.limits.stack_frames as u128),
                spent: self.frames.len() as u128,
                requested: Integer::one(),
                site: Some(frame.site().into()),
                program: None,
            }
            .into());
        }
        self.frames.push(frame);
        Ok(())
    }

    #[implements("interface-010-AC-3")]
    fn slot(&self, resources: &Resources, site: Site) -> Result<(), Failure> {
        let used = self
            .values
            .len()
            .checked_add(self.arguments.len())
            .and_then(|n| n.checked_add(self.active_bindings))
            .and_then(|n| n.checked_add(self.active_folds))
            .and_then(|n| n.checked_add(self.projections.len()))
            .and_then(|n| n.checked_add(self.computed.len()))
            .and_then(|n| n.checked_add(resources.elements.get()));
        if used.is_none_or(|n| n >= resources.limits.scratch_elements) {
            return Err(StepResourceStop {
                resource: StepResource::ScratchElements,
                limit: Some(resources.limits.scratch_elements as u128),
                spent: used.unwrap_or(usize::MAX) as u128,
                requested: Integer::one(),
                site: Some(site.into()),
                program: None,
            }
            .into());
        }
        Ok(())
    }

    fn value(
        &mut self,
        operand: Operand,
        resources: &Resources,
        site: Site,
    ) -> Result<(), Failure> {
        self.slot(resources, site)?;
        self.values.push(operand);
        Ok(())
    }

    /// The caller already admitted each root argument against this exact signature.
    pub(super) fn invoke(
        &mut self,
        program: &Program,
        function: FunctionId,
        supplied: &[&Value],
        limits: StepBudget,
        bounds: &Bounds,
        workspace: &InvocationWorkspace,
    ) -> Result<Value, Failure> {
        self.invoke_with_input(program, function, supplied, None, limits, bounds, workspace)
    }

    #[implements("interface-006-AC-1")]
    pub(super) fn invoke_with_input(
        &mut self,
        program: &Program,
        function: FunctionId,
        supplied: &[&Value],
        required: Option<(&Value, &ValueType)>,
        limits: StepBudget,
        bounds: &Bounds,
        workspace: &InvocationWorkspace,
    ) -> Result<Value, Failure> {
        self.frames.clear();
        self.values.clear();
        self.arguments.clear();
        let mut resources = Resources::new(limits, bounds, workspace.storage.clone());
        resources.poll(Site::Function(function))?;
        let admitted = match required {
            Some((value, expected)) => admit_value(
                program.types(),
                value,
                expected,
                Site::Function(function),
                &mut resources,
            )
            .map_err(|failure| Failure::Input(Box::new(failure))),
            None => Ok(()),
        };
        let result = admitted
            .and_then(|()| self.run(program, function, supplied, &mut resources))
            .and_then(|operand| {
                let site = Site::Function(function);
                match resolve(
                    program,
                    supplied,
                    &self.projections,
                    &self.computed,
                    operand,
                    site,
                )? {
                    Value::Composite(value) => Ok(Value::Composite(ValueArc::clone(value))),
                    _ => Err(broken(site, Broken::ValueStack)),
                }
            });
        self.frames.clear();
        self.values.clear();
        self.arguments.clear();
        self.clear_bindings();
        self.active_folds = 0;
        self.projections.clear();
        self.computed.clear();
        result
    }

    fn run(
        &mut self,
        program: &Program,
        function: FunctionId,
        supplied: &[&Value],
        resources: &mut Resources,
    ) -> Result<Operand, Failure> {
        let declared = program
            .function(function)
            .ok_or_else(|| broken(Site::Function(function), Broken::Address))?;
        if declared.parameters.len() != supplied.len() {
            return Err(broken(Site::Function(function), Broken::Arity));
        }
        for index in 0..supplied.len() {
            self.slot(resources, Site::Function(function))?;
            self.arguments.push(Operand::Supplied(index));
        }
        let scope = Scope {
            function,
            start: 0,
            len: supplied.len(),
            invocation: 0,
        };
        self.frame(
            Frame::Return {
                function,
                arguments: 0,
                values: 0,
            },
            resources,
        )?;
        self.frame(
            Frame::Evaluate {
                expression: declared.body,
                scope,
            },
            resources,
        )?;
        while let Some(frame) = self.frames.pop() {
            resources.visit(frame.site())?;
            match frame {
                Frame::FoldStart { expression, scope } => {
                    self.fold_start(program, supplied, expression, scope, resources)?
                }
                Frame::FoldNext(state) => self.fold_next(program, supplied, state, resources)?,
                Frame::FoldBody(state) => self.fold_body(program, supplied, state, resources)?,
                Frame::MapStart { expression, scope } => {
                    self.map_start(program, supplied, expression, scope, resources)?
                }
                Frame::MapNext(state) => self.map_next(program, state, resources)?,
                Frame::MapBody(state) => self.map_body(program, supplied, state, resources)?,
                Frame::Equality { expression } => {
                    self.equality(program, supplied, expression, resources)?
                }
                Frame::Unary { expression } => {
                    self.unary(program, supplied, expression, resources)?
                }
                Frame::SequenceElement {
                    expression,
                    position,
                    scope,
                } => self.sequence_element(program, expression, position, scope, resources)?,
                Frame::Construct { expression, values } => {
                    self.construct(program, supplied, expression, values, resources)?
                }
                Frame::ConstructCheck {
                    expression,
                    position,
                } => self.construct_check(program, supplied, expression, position, resources)?,
                Frame::Scalar { expression } => {
                    self.scalar(program, supplied, expression, resources)?
                }
                Frame::TupleElement { expression } => {
                    self.tuple_element(program, supplied, expression, resources)?
                }
                Frame::BooleanLeft { expression, scope } => {
                    self.boolean_left(program, supplied, expression, scope, resources)?
                }
                Frame::BooleanRight { expression } => {
                    self.boolean_right(program, supplied, expression, resources)?
                }
                Frame::Bind { expression, scope } => {
                    self.bind(program, expression, scope, resources)?
                }
                Frame::Restore {
                    expression,
                    slot,
                    previous,
                    invocation,
                } => self.restore(expression, slot, previous, invocation)?,
                Frame::Evaluate { expression, scope } => {
                    self.evaluate(program, supplied, expression, scope, resources)?
                }
                Frame::Choose { expression, scope } => {
                    self.choose(program, supplied, expression, scope, resources)?
                }
                Frame::Apply { expression, values } => {
                    self.apply(program, supplied, expression, values, resources)?
                }
                Frame::Check { expression, edge } => {
                    self.check(program, supplied, expression, edge, resources)?
                }
                Frame::Return {
                    function,
                    arguments,
                    values,
                } => {
                    let site = Site::Function(function);
                    let operand = self
                        .values
                        .pop()
                        .ok_or_else(|| broken(site, Broken::ValueStack))?;
                    if self.values.len() != values {
                        return Err(broken(site, Broken::ValueStack));
                    }
                    let equal = *self
                        .checks
                        .returns
                        .get(function.0)
                        .ok_or_else(|| broken(site, Broken::Address))?;
                    if !equal {
                        let expected = &program
                            .function(function)
                            .ok_or_else(|| broken(site, Broken::Address))?
                            .result;
                        self.admit(program, supplied, operand, expected, site, resources)?;
                    }
                    self.arguments.truncate(arguments);
                    self.value(operand, resources, site)?;
                }
            }
        }
        let [operand] = self.values.as_slice() else {
            return Err(broken(Site::Function(function), Broken::ValueStack));
        };
        Ok(*operand)
    }

    fn evaluate(
        &mut self,
        program: &Program,
        supplied: &[&Value],
        expression: ExpressionId,
        scope: Scope,
        resources: &mut Resources,
    ) -> Result<(), Failure> {
        let site = Site::Expression(expression);
        let node = program
            .expression(expression)
            .ok_or_else(|| broken(site, Broken::Address))?;
        match &node.operation {
            Operation::Literal(value) => {
                value
                    .checked_retained_bytes(&resources.bounds, &resources.storage)
                    .map_err(|stop| scalar_stop(site, stop))?;
                self.value(Operand::Literal(expression), resources, site)
            }
            Operation::Local(binding) => {
                self.read_local(program, supplied, expression, *binding, scope, resources)
            }
            Operation::Let { value, .. } => {
                self.frame(Frame::Bind { expression, scope }, resources)?;
                self.frame(
                    Frame::Evaluate {
                        expression: *value,
                        scope,
                    },
                    resources,
                )
            }
            Operation::Argument { function, position } => {
                if *function != scope.function || *position >= scope.len {
                    return Err(broken(site, Broken::ArgumentOwner));
                }
                let index = scope
                    .start
                    .checked_add(*position)
                    .ok_or_else(|| broken(site, Broken::Address))?;
                let operand = *self
                    .arguments
                    .get(index)
                    .ok_or_else(|| broken(site, Broken::Address))?;
                self.value(operand, resources, site)
            }
            Operation::TupleElement { value, .. } | Operation::RecordField { value, .. } => {
                self.frame(Frame::TupleElement { expression }, resources)?;
                self.frame(
                    Frame::Evaluate {
                        expression: *value,
                        scope,
                    },
                    resources,
                )
            }
            Operation::SequenceFold {
                sequence, initial, ..
            } => {
                self.frame(Frame::FoldStart { expression, scope }, resources)?;
                self.frame(
                    Frame::Evaluate {
                        expression: *initial,
                        scope,
                    },
                    resources,
                )?;
                self.frame(
                    Frame::Evaluate {
                        expression: *sequence,
                        scope,
                    },
                    resources,
                )
            }
            Operation::SequenceMap { sequence, .. }
            | Operation::SequenceFilter { sequence, .. } => {
                self.frame(Frame::MapStart { expression, scope }, resources)?;
                self.frame(
                    Frame::Evaluate {
                        expression: *sequence,
                        scope,
                    },
                    resources,
                )
            }
            Operation::Equality { left, right, .. } => {
                self.frame(Frame::Equality { expression }, resources)?;
                self.frame(
                    Frame::Evaluate {
                        expression: *right,
                        scope,
                    },
                    resources,
                )?;
                self.frame(
                    Frame::Evaluate {
                        expression: *left,
                        scope,
                    },
                    resources,
                )
            }
            Operation::UnionIs { value, .. }
            | Operation::UnionPayload { value, .. }
            | Operation::SequenceSize { value }
            | Operation::SequenceFlatten { value } => {
                self.frame(Frame::Unary { expression }, resources)?;
                self.frame(
                    Frame::Evaluate {
                        expression: *value,
                        scope,
                    },
                    resources,
                )
            }
            Operation::Sequence { elements } => {
                self.frame(
                    Frame::Construct {
                        expression,
                        values: self.values.len(),
                    },
                    resources,
                )?;
                for position in (0..elements.len()).rev() {
                    self.frame(
                        Frame::SequenceElement {
                            expression,
                            position,
                            scope,
                        },
                        resources,
                    )?;
                }
                Ok(())
            }
            Operation::Record { .. } | Operation::Tuple { .. } | Operation::Union { .. } => {
                let operands = super::construction::operands(program, expression)
                    .ok_or_else(|| broken(site, Broken::Address))?;
                self.frame(
                    Frame::Construct {
                        expression,
                        values: self.values.len(),
                    },
                    resources,
                )?;
                for (position, child) in operands.iter().enumerate().rev() {
                    self.frame(
                        Frame::ConstructCheck {
                            expression,
                            position,
                        },
                        resources,
                    )?;
                    self.frame(
                        Frame::Evaluate {
                            expression: *child,
                            scope,
                        },
                        resources,
                    )?;
                }
                Ok(())
            }
            Operation::IntegerAdd { left, right }
            | Operation::IntegerSubtract { left, right }
            | Operation::IntegerMultiply { left, right }
            | Operation::IntegerOrder { left, right, .. } => {
                self.frame(Frame::Scalar { expression }, resources)?;
                self.frame(
                    Frame::Evaluate {
                        expression: *right,
                        scope,
                    },
                    resources,
                )?;
                self.frame(
                    Frame::Evaluate {
                        expression: *left,
                        scope,
                    },
                    resources,
                )
            }
            Operation::IntegerNegate { value } => {
                self.frame(Frame::Scalar { expression }, resources)?;
                self.frame(
                    Frame::Evaluate {
                        expression: *value,
                        scope,
                    },
                    resources,
                )
            }
            Operation::BooleanNot { value } => {
                self.frame(Frame::BooleanLeft { expression, scope }, resources)?;
                self.frame(
                    Frame::Evaluate {
                        expression: *value,
                        scope,
                    },
                    resources,
                )
            }
            Operation::BooleanAnd { left, .. } | Operation::BooleanOr { left, .. } => {
                self.frame(Frame::BooleanLeft { expression, scope }, resources)?;
                self.frame(
                    Frame::Evaluate {
                        expression: *left,
                        scope,
                    },
                    resources,
                )
            }
            Operation::If { condition, .. } => {
                self.frame(Frame::Choose { expression, scope }, resources)?;
                self.frame(
                    Frame::Evaluate {
                        expression: *condition,
                        scope,
                    },
                    resources,
                )
            }
            Operation::Call { arguments, .. } => {
                self.frame(
                    Frame::Apply {
                        expression,
                        values: self.values.len(),
                    },
                    resources,
                )?;
                for argument in arguments.iter().rev() {
                    self.frame(
                        Frame::Evaluate {
                            expression: *argument,
                            scope,
                        },
                        resources,
                    )?;
                }
                Ok(())
            }
        }
    }

    fn construct_check(
        &mut self,
        program: &Program,
        supplied: &[&Value],
        expression: ExpressionId,
        position: usize,
        resources: &mut Resources,
    ) -> Result<(), Failure> {
        let site = Site::Expression(expression);
        let equal = self
            .checks
            .expressions
            .get(expression.0)
            .and_then(|edges| edges.get(position))
            .copied()
            .ok_or_else(|| broken(site, Broken::Address))?;
        if !equal {
            let operand = self
                .values
                .last()
                .copied()
                .ok_or_else(|| broken(site, Broken::ValueStack))?;
            let expected = super::construction::expected(
                program,
                expression,
                position,
                &resources.bounds,
                &resources.storage,
            )
            .map_err(|stop| scalar_stop(site, stop))?
            .ok_or_else(|| broken(site, Broken::Address))?;
            let child = super::construction::operands(program, expression)
                .and_then(|values| values.get(position))
                .copied()
                .ok_or_else(|| broken(site, Broken::Address))?;
            self.admit(
                program,
                supplied,
                operand,
                expected,
                Site::Expression(child),
                resources,
            )?;
        }
        Ok(())
    }

    #[implements("interface-009-AC-3")]
    fn construct(
        &mut self,
        program: &Program,
        supplied: &[&Value],
        expression: ExpressionId,
        base: usize,
        resources: &mut Resources,
    ) -> Result<(), Failure> {
        let site = Site::Expression(expression);
        let operands = super::construction::operands(program, expression)
            .ok_or_else(|| broken(site, Broken::Address))?;
        let count = operands.len();
        if base.checked_add(count) != Some(self.values.len()) {
            return Err(broken(site, Broken::Arity));
        }
        if matches!(
            program.expression(expression).map(|node| &node.operation),
            Some(Operation::Sequence { .. } | Operation::Union { .. })
        ) {
            return self.construct_values(program, supplied, expression, base, count, resources);
        }
        let live = self
            .values
            .len()
            .checked_add(self.arguments.len())
            .and_then(|n| n.checked_add(self.active_bindings))
            .and_then(|n| n.checked_add(self.active_folds))
            .and_then(|n| n.checked_add(self.projections.len()))
            .and_then(|n| n.checked_add(self.computed.len()))
            .ok_or_else(|| StepResourceStop::storage(count, Some(site.into())))?;
        let (mut slots, lease) = resources.reserve::<FieldValue>(live, count, site)?;
        for operand in self
            .values
            .get(base..)
            .ok_or_else(|| broken(site, Broken::ValueStack))?
        {
            resources.visit(site)?;
            let value = resolve(
                program,
                supplied,
                &self.projections,
                &self.computed,
                *operand,
                site,
            )?;
            slots.push(FieldValue::Present(resources.copy_value(value, site)?));
        }
        let node = program
            .expression(expression)
            .ok_or_else(|| broken(site, Broken::Address))?;
        let ValueType::Composite(key) = &node.value_type else {
            return Err(broken(site, Broken::Projection));
        };
        // Native type facts or bounded membership checked every slot before materialization.
        // Native construction acquires the moved slot buffer under the same owner.
        drop(lease);
        let outcome = filament_exact::from_admitted_slots(
            key.clone(),
            slots.into_boxed_slice(),
            &resources.bounds,
            &resources.storage,
        );
        self.values.truncate(base);
        self.computed_result(outcome, site, resources)
    }

    #[implements("interface-008-AC-2", "interface-008-AC-3")]
    fn computed_result(
        &mut self,
        outcome: Outcome<Value>,
        site: Site,
        resources: &Resources,
    ) -> Result<(), Failure> {
        match outcome {
            Outcome::Completed(Value::Boolean(value)) => {
                self.value(Operand::BooleanConstant(value), resources, site)
            }
            Outcome::Completed(value) => {
                self.slot(resources, site)?;
                let index = self.computed.len();
                self.computed.push(value);
                self.value(Operand::Computed(index), resources, site)
            }
            Outcome::Stopped(stop) => Err(scalar_stop(site, stop)),
        }
    }

    #[implements("interface-008-AC-1", "interface-008-AC-2")]
    fn scalar(
        &mut self,
        program: &Program,
        supplied: &[&Value],
        expression: ExpressionId,
        resources: &mut Resources,
    ) -> Result<(), Failure> {
        let site = Site::Expression(expression);
        let node = program
            .expression(expression)
            .ok_or_else(|| broken(site, Broken::Address))?;
        let right = self
            .values
            .pop()
            .ok_or_else(|| broken(site, Broken::ValueStack))?;
        let unary = matches!(node.operation, Operation::IntegerNegate { .. });
        let left = if unary {
            right
        } else {
            self.values
                .pop()
                .ok_or_else(|| broken(site, Broken::ValueStack))?
        };
        let left = resolve(
            program,
            supplied,
            &self.projections,
            &self.computed,
            left,
            site,
        )?;
        let right = resolve(
            program,
            supplied,
            &self.projections,
            &self.computed,
            right,
            site,
        )?;
        let (Value::Integer(left), Value::Integer(right)) = (left, right) else {
            return Err(broken(site, Broken::ValueStack));
        };
        let bound = match &node.value_type {
            ValueType::Int(bound) => Some(bound),
            _ => None,
        };
        let arithmetic = match node.operation {
            Operation::IntegerAdd { .. } => Some(IntegerArithmetic::Add(left, right)),
            Operation::IntegerSubtract { .. } => Some(IntegerArithmetic::Subtract(left, right)),
            Operation::IntegerMultiply { .. } => Some(IntegerArithmetic::Multiply(left, right)),
            Operation::IntegerNegate { .. } => Some(IntegerArithmetic::Negate(left)),
            _ => None,
        };
        let outcome = if let Some(operation) = arithmetic {
            Outcome::Completed(resources.integer_arithmetic(site, operation, bound)?)
        } else if let Operation::IntegerOrder { operator, .. } = node.operation {
            match filament_exact::order_numbers(
                operator,
                OrderedOperands::Integers(left, right),
                &resources.bounds,
                &resources.storage,
            ) {
                Outcome::Completed(value) => Outcome::Completed(Value::Boolean(value)),
                Outcome::Stopped(stop) => Outcome::Stopped(stop),
            }
        } else {
            return Err(broken(site, Broken::Address));
        };
        self.computed_result(outcome, site, resources)
    }

    #[implements("interface-006-AC-1", "interface-007-AC-1")]
    fn tuple_element(
        &mut self,
        program: &Program,
        supplied: &[&Value],
        expression: ExpressionId,
        resources: &mut Resources,
    ) -> Result<(), Failure> {
        let site = Site::Expression(expression);
        let node = program
            .expression(expression)
            .ok_or_else(|| broken(site, Broken::Address))?;
        let (receiver_expression, declared_position, member) = match &node.operation {
            Operation::TupleElement { value, position } => (*value, *position, None),
            Operation::RecordField { value, member } => (
                *value,
                program
                    .fields
                    .position(expression)
                    .ok_or_else(|| broken(site, Broken::Projection))?,
                Some(member),
            ),
            _ => return Err(broken(site, Broken::Address)),
        };
        let operand = self
            .values
            .pop()
            .ok_or_else(|| broken(site, Broken::ValueStack))?;
        let value = resolve(
            program,
            supplied,
            &self.projections,
            &self.computed,
            operand,
            site,
        )?;
        let Value::Composite(owner) = value else {
            return Err(broken(site, Broken::Projection));
        };
        let receiver = program
            .expression(receiver_expression)
            .ok_or_else(|| broken(site, Broken::Address))?;
        let ValueType::Composite(expected) = &receiver.value_type else {
            return Err(broken(site, Broken::Projection));
        };
        let exact = owner.declaration() == expected;
        if !exact
            && !program
                .types()
                .composite_conforms(
                    owner.declaration(),
                    expected,
                    &resources.bounds,
                    &resources.storage,
                )
                .map_err(|stop| scalar_stop(site, stop))?
        {
            return Err(broken(site, Broken::Projection));
        }
        let declaration = program
            .types()
            .composite(owner.declaration(), &resources.bounds, &resources.storage)
            .map_err(|stop| scalar_stop(site, stop))?
            .ok_or_else(|| broken(site, Broken::Projection))?;
        let (position, actual) = match (declaration.shape(), member) {
            (CompositeShape::Tuple(positions), None) => (
                declared_position,
                positions
                    .get(declared_position)
                    .ok_or_else(|| broken(site, Broken::Projection))?,
            ),
            (CompositeShape::Record(fields), Some(member)) => {
                let position = if exact {
                    declared_position
                } else {
                    let mut found = None;
                    for (position, field) in fields.iter().enumerate() {
                        resources.visit(site)?;
                        if field.name() == member.member() {
                            found = Some(position);
                            break;
                        }
                    }
                    found.ok_or_else(|| broken(site, Broken::Projection))?
                };
                let field = fields
                    .get(position)
                    .ok_or_else(|| broken(site, Broken::Projection))?;
                (position, field.value_type())
            }
            _ => return Err(broken(site, Broken::Projection)),
        };
        if !matches!(owner.slots().get(position), Some(FieldValue::Present(_))) {
            return Err(broken(site, Broken::Projection));
        }
        let trusted = exact
            || native_type_fact(program.types(), actual, &node.value_type, resources)
                .map_err(|stop| scalar_stop(site, stop))?;
        let owner = ValueArc::clone(owner);
        self.slot(resources, site)?;
        let index = self.projections.len();
        self.projections
            .push(Projection::Composite { owner, position });
        let result = Operand::Projection(index);
        if !trusted {
            self.admit(program, supplied, result, &node.value_type, site, resources)?;
        }
        self.value(result, resources, site)
    }

    fn boolean_left(
        &mut self,
        program: &Program,
        supplied: &[&Value],
        expression: ExpressionId,
        scope: Scope,
        resources: &mut Resources,
    ) -> Result<(), Failure> {
        let site = Site::Expression(expression);
        let operand = self
            .values
            .pop()
            .ok_or_else(|| broken(site, Broken::ValueStack))?;
        let Value::Boolean(left) = resolve(
            program,
            supplied,
            &self.projections,
            &self.computed,
            operand,
            site,
        )?
        else {
            return Err(broken(site, Broken::Condition));
        };
        let left = *left;
        match program.expression(expression).map(|node| &node.operation) {
            Some(Operation::BooleanNot { .. }) => self.boolean_result(!left, site, resources),
            Some(Operation::BooleanAnd { .. }) if !left => {
                self.boolean_result(left, site, resources)
            }
            Some(Operation::BooleanOr { .. }) if left => self.boolean_result(left, site, resources),
            Some(Operation::BooleanAnd { right, .. } | Operation::BooleanOr { right, .. }) => {
                self.frame(Frame::BooleanRight { expression }, resources)?;
                self.frame(
                    Frame::Evaluate {
                        expression: *right,
                        scope,
                    },
                    resources,
                )
            }
            _ => Err(broken(site, Broken::Address)),
        }
    }

    fn boolean_right(
        &mut self,
        program: &Program,
        supplied: &[&Value],
        expression: ExpressionId,
        resources: &mut Resources,
    ) -> Result<(), Failure> {
        let site = Site::Expression(expression);
        let operand = self
            .values
            .pop()
            .ok_or_else(|| broken(site, Broken::ValueStack))?;
        let Value::Boolean(value) = resolve(
            program,
            supplied,
            &self.projections,
            &self.computed,
            operand,
            site,
        )?
        else {
            return Err(broken(site, Broken::Condition));
        };
        let value = *value;
        self.boolean_result(value, site, resources)
    }

    fn boolean_result(
        &mut self,
        value: bool,
        site: Site,
        resources: &mut Resources,
    ) -> Result<(), Failure> {
        resources.check_occurrences(1, site)?;
        self.computed_result(Outcome::Completed(Value::Boolean(value)), site, resources)
    }

    fn read_local(
        &mut self,
        program: &Program,
        supplied: &[&Value],
        expression: ExpressionId,
        binding: LocalId,
        scope: Scope,
        resources: &mut Resources,
    ) -> Result<(), Failure> {
        let site = Site::Expression(expression);
        if binding.function != scope.function {
            return Err(broken(site, Broken::Binding));
        }
        let (slot, _) = program
            .bindings
            .resolve(binding)
            .ok_or_else(|| broken(site, Broken::Binding))?;
        let active = self
            .bindings
            .get(slot)
            .copied()
            .flatten()
            .ok_or_else(|| broken(site, Broken::Binding))?;
        if active.invocation != scope.invocation {
            return Err(broken(site, Broken::Binding));
        }
        let equal = self
            .checks
            .expressions
            .get(expression.0)
            .and_then(|edges| edges.first())
            .copied()
            .ok_or_else(|| broken(site, Broken::Address))?;
        if !equal {
            let expected = &program
                .expression(expression)
                .ok_or_else(|| broken(site, Broken::Address))?
                .value_type;
            self.admit(program, supplied, active.operand, expected, site, resources)?;
        }
        self.value(active.operand, resources, site)
    }

    fn bind(
        &mut self,
        program: &Program,
        expression: ExpressionId,
        scope: Scope,
        resources: &Resources,
    ) -> Result<(), Failure> {
        let site = Site::Expression(expression);
        let Some(Operation::Let { binding, body, .. }) =
            program.expression(expression).map(|value| &value.operation)
        else {
            return Err(broken(site, Broken::Address));
        };
        if binding.function != scope.function {
            return Err(broken(site, Broken::Binding));
        }
        let operand = self
            .values
            .pop()
            .ok_or_else(|| broken(site, Broken::ValueStack))?;
        self.slot(resources, site)?;
        let (slot, _) = program
            .bindings
            .resolve(*binding)
            .ok_or_else(|| broken(site, Broken::Binding))?;
        let previous = self.activate(slot, operand, scope.invocation, site)?;
        self.frame(
            Frame::Check {
                expression,
                edge: 0,
            },
            resources,
        )?;
        self.frame(
            Frame::Restore {
                expression,
                slot,
                previous,
                invocation: scope.invocation,
            },
            resources,
        )?;
        self.frame(
            Frame::Evaluate {
                expression: *body,
                scope,
            },
            resources,
        )
    }

    fn activate(
        &mut self,
        slot: usize,
        operand: Operand,
        invocation: u64,
        site: Site,
    ) -> Result<Option<ActiveBinding>, Failure> {
        let entry = self
            .bindings
            .get_mut(slot)
            .ok_or_else(|| broken(site, Broken::Address))?;
        let previous = entry.replace(ActiveBinding {
            invocation,
            operand,
        });
        let touched = self
            .touched_flags
            .get_mut(slot)
            .ok_or_else(|| broken(site, Broken::Address))?;
        if !*touched {
            *touched = true;
            self.touched.push(slot);
        }
        self.active_bindings = self
            .active_bindings
            .checked_add(1)
            .ok_or_else(|| StepResourceStop::storage(1, Some(site.into())))?;
        Ok(previous)
    }

    fn restore(
        &mut self,
        expression: ExpressionId,
        slot: usize,
        previous: Option<ActiveBinding>,
        invocation: u64,
    ) -> Result<(), Failure> {
        let site = Site::Expression(expression);
        let entry = self
            .bindings
            .get_mut(slot)
            .ok_or_else(|| broken(site, Broken::Address))?;
        if entry
            .as_ref()
            .is_none_or(|active| active.invocation != invocation)
        {
            return Err(broken(site, Broken::Binding));
        }
        *entry = previous;
        self.active_bindings = self
            .active_bindings
            .checked_sub(1)
            .ok_or_else(|| broken(site, Broken::Binding))?;
        Ok(())
    }

    fn clear_bindings(&mut self) {
        for slot in self.touched.drain(..) {
            if let Some(entry) = self.bindings.get_mut(slot) {
                *entry = None;
            }
            if let Some(flag) = self.touched_flags.get_mut(slot) {
                *flag = false;
            }
        }
        self.active_bindings = 0;
    }

    fn choose(
        &mut self,
        program: &Program,
        supplied: &[&Value],
        expression: ExpressionId,
        scope: Scope,
        resources: &Resources,
    ) -> Result<(), Failure> {
        let site = Site::Expression(expression);
        let operand = self
            .values
            .pop()
            .ok_or_else(|| broken(site, Broken::ValueStack))?;
        let Value::Boolean(condition) = resolve(
            program,
            supplied,
            &self.projections,
            &self.computed,
            operand,
            site,
        )?
        else {
            return Err(broken(site, Broken::Condition));
        };
        let Some(Operation::If {
            when_true,
            when_false,
            ..
        }) = program.expression(expression).map(|node| &node.operation)
        else {
            return Err(broken(site, Broken::Address));
        };
        let (branch, edge) = if *condition {
            (*when_true, 0)
        } else {
            (*when_false, 1)
        };
        self.frame(Frame::Check { expression, edge }, resources)?;
        self.frame(
            Frame::Evaluate {
                expression: branch,
                scope,
            },
            resources,
        )
    }

    fn check(
        &mut self,
        program: &Program,
        supplied: &[&Value],
        expression: ExpressionId,
        edge: usize,
        resources: &mut Resources,
    ) -> Result<(), Failure> {
        let site = Site::Expression(expression);
        let equal = *self
            .checks
            .expressions
            .get(expression.0)
            .and_then(|edges| edges.get(edge))
            .ok_or_else(|| broken(site, Broken::Address))?;
        if !equal {
            let operand = *self
                .values
                .last()
                .ok_or_else(|| broken(site, Broken::ValueStack))?;
            let expected = &program
                .expression(expression)
                .ok_or_else(|| broken(site, Broken::Address))?
                .value_type;
            self.admit(program, supplied, operand, expected, site, resources)?;
        }
        Ok(())
    }

    fn admit(
        &self,
        program: &Program,
        supplied: &[&Value],
        operand: Operand,
        expected: &ValueType,
        site: Site,
        resources: &mut Resources,
    ) -> Result<(), Failure> {
        let value = resolve(
            program,
            supplied,
            &self.projections,
            &self.computed,
            operand,
            site,
        )?;
        admit_value(program.types(), value, expected, site, resources)
    }

    fn apply(
        &mut self,
        program: &Program,
        supplied: &[&Value],
        expression: ExpressionId,
        mark: usize,
        resources: &mut Resources,
    ) -> Result<(), Failure> {
        let site = Site::Expression(expression);
        let Some(Operation::Call {
            function,
            arguments,
        }) = program.expression(expression).map(|node| &node.operation)
        else {
            return Err(broken(site, Broken::Address));
        };
        let callee = program
            .function(*function)
            .ok_or_else(|| broken(site, Broken::Address))?;
        if self.values.len().checked_sub(mark) != Some(arguments.len())
            || callee.parameters.len() != arguments.len()
        {
            return Err(broken(site, Broken::Arity));
        }
        let start = self.arguments.len();
        for (index, expected) in callee.parameters.iter().enumerate() {
            let at = mark
                .checked_add(index)
                .ok_or_else(|| broken(site, Broken::Address))?;
            let operand = *self
                .values
                .get(at)
                .ok_or_else(|| broken(site, Broken::ValueStack))?;
            let equal = *self
                .checks
                .expressions
                .get(expression.0)
                .and_then(|edges| edges.get(index))
                .ok_or_else(|| broken(site, Broken::Address))?;
            if !equal {
                self.admit(program, supplied, operand, expected, site, resources)?;
            }
            self.slot(resources, site)?;
            self.arguments.push(operand);
        }
        self.values.truncate(mark);
        self.frame(
            Frame::Check {
                expression,
                edge: arguments.len(),
            },
            resources,
        )?;
        self.frame(
            Frame::Return {
                function: *function,
                arguments: start,
                values: mark,
            },
            resources,
        )?;
        self.frame(
            Frame::Evaluate {
                expression: callee.body,
                scope: Scope {
                    function: *function,
                    start,
                    len: arguments.len(),
                    invocation: resources.work,
                },
            },
            resources,
        )
    }
}

// Only shared native facts discharge a nominal edge; other cases use bounded admission.
#[implements("interface-003-AC-3")]
fn native_type_fact(
    types: &TypeEnvironment,
    actual: &ValueType,
    expected: &ValueType,
    resources: &Resources,
) -> Result<bool, Stop> {
    if types.same_type(actual, expected, &resources.bounds)? {
        return Ok(true);
    }
    match (actual, expected) {
        (ValueType::Composite(actual), ValueType::Composite(expected)) => {
            types.composite_conforms(actual, expected, &resources.bounds, &resources.storage)
        }
        (ValueType::Reference(actual), ValueType::Reference(expected)) => {
            types.conforms(actual, expected, &resources.bounds, &resources.storage)
        }
        _ => Ok(false),
    }
}

// Canonical scalar constants require no allocation or semantic identity.
static BOOLEAN_TRUE: Value = Value::Boolean(true);
static BOOLEAN_FALSE: Value = Value::Boolean(false);

fn resolve<'a>(
    program: &'a Program,
    supplied: &[&'a Value],
    projections: &'a [Projection],
    computed: &'a [Value],
    operand: Operand,
    site: Site,
) -> Result<&'a Value, Failure> {
    match operand {
        Operand::Literal(id) => match program.expression(id).map(|node| &node.operation) {
            Some(Operation::Literal(value)) => Ok(value),
            _ => Err(broken(site, Broken::Address)),
        },
        Operand::Computed(index) => computed
            .get(index)
            .ok_or_else(|| broken(site, Broken::Address)),
        Operand::Projection(index) => {
            let place = projections
                .get(index)
                .ok_or_else(|| broken(site, Broken::Address))?;
            place
                .value()
                .ok_or_else(|| broken(site, Broken::Projection))
        }
        Operand::BooleanConstant(value) => Ok(if value { &BOOLEAN_TRUE } else { &BOOLEAN_FALSE }),
        Operand::Supplied(index) => supplied
            .get(index)
            .copied()
            .ok_or_else(|| broken(site, Broken::Address)),
    }
}

#[implements("interface-003-AC-3")]
fn admit_value(
    types: &filament_semantic_value::declaration::TypeEnvironment,
    value: &Value,
    expected: &ValueType,
    site: Site,
    resources: &mut Resources,
) -> Result<(), Failure> {
    let mut arena =
        MembershipPathArena::new().map_err(|capacity| Failure::PathCapacity { site, capacity })?;
    let at = MembershipLocus {
        path: arena.root(0),
        part: MembershipPart::Value,
    };
    let remaining = resources
        .limits
        .work
        .checked_sub(resources.work)
        .ok_or_else(|| broken(site, Broken::ValueStack))?;
    let mut work = SuppliedMembershipBudget::new(remaining);
    let result = types.admit_supplied::<InvalidMembershipCause>(
        expected,
        value,
        &mut arena,
        at,
        &mut work,
        &resources.bounds,
        &resources.storage,
    );
    resources.work = resources
        .work
        .checked_add(work.spent())
        .ok_or_else(|| broken(site, Broken::ValueStack))?;
    let Err(failure) = result else {
        drop(arena);
        value
            .checked_retained_bytes(&resources.bounds, &resources.storage)
            .map_err(|stop| scalar_stop(site, stop))?;
        return Ok(());
    };
    let stop = match failure {
        SuppliedAdmissionError::Limit { requested, .. } => Some(StepResourceStop {
            resource: StepResource::Work,
            limit: Some(u128::from(resources.limits.work)),
            spent: u128::from(resources.work),
            requested: Integer::from(requested),
            site: Some(site.into()),
            program: None,
        }),
        _ => None,
    };
    let native = Box::new(MembershipFailure {
        site,
        failure,
        arena,
    });
    match stop {
        Some(stop) => Err(Failure::MembershipStop { stop, native }),
        None => Err(Failure::Membership(native)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use filament_exact::{Cancel, CancelCause, ValueLimits};
    use filament_semantic_value::declaration::{
        CompositeDeclaration, ObjectTypeDeclaration, TypeEnvironment, TypeEnvironmentLimits,
    };
    use ix_trace_rs::trace;

    fn budget() -> StepBudget {
        StepBudget {
            work: 100,
            scalar: ValueLimits {
                integer_bits: 100,
                decimal_digits: 100,
                scale_expansion: 100,
                text_input_bytes: 100,
                text_scalars: 100,
                normalized_scalars: 100,
                unit_edges: 100,
                value_occurrences: 100,
            },
            stack_frames: 10,
            scratch_elements: 100,
            scratch_bytes: 100_000,
            retained_bytes: 100_000,
        }
    }

    fn resources() -> Resources {
        let budget = budget();
        Resources::new(
            budget,
            &Bounds::new(budget.scalar, Cancel::new()),
            StorageBudget::new(
                StorageClass::Pending,
                filament_exact::length_amount(budget.scratch_bytes),
            ),
        )
    }

    fn check(resources: &mut Resources) -> Result<(), Failure> {
        let fixture_bounds = Bounds::new(budget().scalar, Cancel::new());
        let fixture_storage = StorageBudget::new(StorageClass::Workspace, 100_000);
        let types = TypeEnvironment::bounded(
            core::iter::empty::<CompositeDeclaration>(),
            core::iter::empty::<ObjectTypeDeclaration>(),
            TypeEnvironmentLimits::default(),
            &fixture_bounds,
            &fixture_storage,
        )
        .unwrap();
        let value = filament_exact::OptionValue::construct_admitted(
            ValueType::Boolean,
            Some(Value::Boolean(true)),
            &fixture_bounds,
            &fixture_storage,
        )
        .completed()
        .unwrap();
        let expected =
            ValueType::option(ValueType::Boolean, &fixture_bounds, &fixture_storage).unwrap();
        admit_value(
            &types,
            &value,
            &expected,
            Site::Function(FunctionId(0)),
            resources,
        )
    }

    #[trace("interface-003-AC-3")]
    #[test]
    fn native_membership_work_stop_keeps_its_event_and_arena() {
        let mut resources = resources();
        resources.work = 100;
        match check(&mut resources) {
            Err(Failure::MembershipStop { stop, native }) => {
                assert_eq!(stop.resource, StepResource::Work);
                assert_eq!(stop.site, Some(Site::Function(FunctionId(0)).into()));
                assert_eq!((stop.spent, stop.requested), (100, Integer::one()));
                let SuppliedAdmissionError::Limit {
                    ceiling,
                    spent,
                    requested,
                    locus,
                    ..
                } = native.failure
                else {
                    panic!("native work refusal");
                };
                assert_eq!((ceiling, spent, requested), (0, 0, 1));
                assert!(native.arena.resolve(locus).is_some());
            }
            _ => panic!("membership must stop before its first work event"),
        }
    }

    #[trace("interface-003-AC-3")]
    #[test]
    fn returned_membership_diagnostic_retains_its_arena_lease() {
        // The first failed prefix after Option payload scheduling retains a
        // native path node. Its exact event count belongs to FSV.
        for work in 0..8 {
            let mut resources = resources();
            resources.limits.work = work;
            if let Err(Failure::MembershipStop { native, .. }) = check(&mut resources) {
                let bytes = native.arena.retained_bytes();
                if bytes > 0 {
                    assert_eq!(resources.storage.live(), bytes);
                    drop(native);
                    assert_eq!(resources.storage.live(), 0);
                    assert!(resources.storage.reserve(bytes).is_ok());
                    return;
                }
            }
        }
        panic!("expected a stopped Option admission with a retained path node");
    }

    #[trace("interface-003-AC-3")]
    #[test]
    fn live_builder_elements_are_reclaimed_on_drop() {
        let mut resources = resources();
        resources.limits.scratch_elements = 2;
        let site = Site::Expression(ExpressionId(0));
        let (_values, lease) = resources.reserve::<Value>(1, 1, site).ok().unwrap();
        match resources.reserve::<Value>(1, 1, site) {
            Err(Failure::Stop(stop)) => {
                assert_eq!(stop.resource, StepResource::ScratchElements);
                assert_eq!(
                    (stop.limit, stop.spent, stop.requested),
                    (Some(2), 2, Integer::one())
                );
            }
            _ => panic!("builder reservation must include the still-live operand slot"),
        }
        drop(_values);
        drop(lease);
        assert_eq!(resources.storage.live(), 0);
        assert!(resources.reserve::<Value>(1, 1, site).is_ok());
    }

    #[trace("interface-003-AC-3")]
    #[test]
    fn byte_reservation_stop_preserves_live_units_and_rolls_back() {
        let budget = budget();
        let amount = core::mem::size_of::<usize>();
        let bytes = filament_exact::length_amount(amount);
        let resources = Resources::new(
            budget,
            &Bounds::new(budget.scalar, Cancel::new()),
            StorageBudget::new(StorageClass::Pending, bytes),
        );
        let site = Site::Expression(ExpressionId(7));
        let (values, lease) = resources.reserve::<usize>(0, 1, site).ok().unwrap();
        assert!(
            matches!(resources.reserve::<usize>(0, 1, site), Err(Failure::Scalar { site: Site::Expression(ExpressionId(7)), stop }) if matches!(*stop, Stop::Physical(PhysicalStop::WorkspaceLimit { bound, requested: Needed::Exact(requested), .. }) if bound == bytes && requested == bytes.saturating_mul(2)))
        );
        assert_eq!(resources.storage.live(), bytes);
        drop(values);
        drop(lease);
        assert_eq!(resources.storage.live(), 0);
        assert!(resources.reserve::<usize>(0, 1, site).is_ok());
    }

    #[trace("interface-003-AC-3")]
    #[test]
    fn cancellation_after_dispatch_reaches_nested_membership() {
        let mut resources = resources();
        assert!(resources.visit(Site::Function(FunctionId(0))).is_ok());
        resources.bounds.cancel().cancel(CancelCause::Deadline);
        match check(&mut resources) {
            Err(Failure::Membership(native)) => {
                let SuppliedAdmissionError::Stopped {
                    stop:
                        Stop::Cancelled {
                            cause: CancelCause::Deadline,
                        },
                    locus,
                } = native.failure
                else {
                    panic!("native deadline stop");
                };
                assert!(native.arena.resolve(locus).is_some());
            }
            _ => panic!("nested membership must observe the actual invocation handle"),
        }
        let mut retry = self::resources();
        assert!(check(&mut retry).is_ok());
    }

    #[trace("interface-003-AC-3")]
    #[test]
    fn native_type_fact_propagates_shared_handle_after_dispatch() {
        let fixture_bounds = Bounds::new(budget().scalar, Cancel::new());
        let fixture_storage = StorageBudget::new(StorageClass::Workspace, 100_000);
        let types = TypeEnvironment::bounded(
            core::iter::empty::<CompositeDeclaration>(),
            core::iter::empty::<ObjectTypeDeclaration>(),
            TypeEnvironmentLimits::default(),
            &fixture_bounds,
            &fixture_storage,
        )
        .unwrap();
        let nested =
            || ValueType::option(ValueType::Boolean, &fixture_bounds, &fixture_storage).unwrap();
        let left = nested();
        let right = nested();
        let mut resources = resources();
        let site = Site::Expression(ExpressionId(9));
        assert_eq!(
            native_type_fact(&types, &left, &right, &resources),
            Ok(true)
        );
        assert_eq!(
            native_type_fact(&types, &left, &ValueType::Boolean, &resources),
            Ok(false)
        );
        assert!(resources.visit(site).is_ok());
        resources.bounds.cancel().cancel(CancelCause::Deadline);
        let failure = native_type_fact(&types, &left, &right, &resources)
            .map_err(|stop| scalar_stop(site, stop));
        assert!(
            matches!(failure, Err(Failure::Scalar { site: Site::Expression(ExpressionId(9)), stop }) if *stop == (Stop::Cancelled { cause: CancelCause::Deadline }))
        );
        assert_eq!(resources.storage.live(), 0);
    }

    #[trace("interface-003-AC-3", "interface-008-AC-2")]
    #[test]
    fn value_limit_reports_needed_without_discrete_count() {
        let resources = resources();
        let site = Site::Function(FunctionId(0));
        assert!(resources.check_occurrences(100, site).is_ok());
        assert!(
            matches!(resources.check_occurrences(101, site), Err(Failure::Scalar { stop, .. }) if matches!(*stop, Stop::ValueLimit { limit: LimitKind::ValueOccurrences, bound: 100, needed: Needed::Exact(101) }))
        );
    }

    #[trace("interface-008-AC-2", "interface-008-AC-3")]
    #[test]
    fn selected_arithmetic_preserves_site_and_native_stops() {
        let site = Site::Expression(ExpressionId(23));
        let three = Integer::from(3_u64);
        let two = Integer::from(2_u64);
        let mut limits = budget();
        limits.scalar.integer_bits = 2;
        let bounds = Bounds::new(limits.scalar, Cancel::new());
        let value_limited = Resources::new(
            limits,
            &bounds,
            StorageBudget::new(StorageClass::Pending, 100_000),
        );
        assert!(
            matches!(value_limited.integer_arithmetic(site, IntegerArithmetic::Add(&three, &two), None),
            Err(Failure::Scalar { site: Site::Expression(ExpressionId(23)), stop })
            if matches!(*stop, Stop::ValueLimit { limit: LimitKind::IntegerBits, bound: 2, needed: Needed::Exact(3) }))
        );

        let mut limits = budget();
        limits.scalar.integer_bits = 512;
        let bounds = Bounds::new(limits.scalar, Cancel::new());
        let limited_storage = StorageBudget::new(StorageClass::Pending, 0);
        let physical = Resources::new(limits, &bounds, limited_storage.clone());
        let large = Integer::from(i128::MAX);
        assert!(
            matches!(physical.integer_arithmetic(site, IntegerArithmetic::Multiply(&large, &large), None),
            Err(Failure::Scalar { site: Site::Expression(ExpressionId(23)), stop })
            if matches!(*stop, Stop::Physical(PhysicalStop::WorkspaceLimit { class: StorageClass::Pending, bound: 0, .. })))
        );
        assert_eq!(limited_storage.live(), 0);

        let mut selected = Resources::new(
            limits,
            &bounds,
            StorageBudget::new(StorageClass::Pending, 100_000),
        );
        assert!(selected.visit(site).is_ok());
        bounds.cancel().cancel(CancelCause::Deadline);
        assert!(
            matches!(selected.integer_arithmetic(site, IntegerArithmetic::Add(&three, &two), None),
            Err(Failure::Scalar { site: Site::Expression(ExpressionId(23)), stop })
            if *stop == (Stop::Cancelled { cause: CancelCause::Deadline }))
        );
        assert_eq!(selected.storage.live(), 0);

        let retry = self::resources();
        let interval = IntegerInterval::construct(
            Integer::zero(),
            Integer::from(4_u64),
            &retry.bounds,
            &retry.storage,
        )
        .unwrap();
        assert!(
            matches!(retry.integer_arithmetic(site, IntegerArithmetic::Add(&three, &two), Some(&interval)),
            Err(Failure::Scalar { site: Site::Expression(ExpressionId(23)), stop })
            if matches!(*stop, Stop::Semantic(filament_exact::SemanticStop::Refused(filament_exact::Refusal::IntegerOutOfDomain { .. }))))
        );
        assert!(
            matches!(retry.integer_arithmetic(site, IntegerArithmetic::Add(&three, &two), None),
            Ok(Value::Integer(value)) if value == Integer::from(5_u64))
        );
    }

    #[trace("interface-010-AC-3")]
    #[test]
    fn sequence_dispatch_cancellation_keeps_selected_expression_site() {
        let mut resources = resources();
        let frame = Frame::SequenceElement {
            expression: ExpressionId(17),
            position: 3,
            scope: Scope {
                function: FunctionId(0),
                start: 0,
                len: 0,
                invocation: 0,
            },
        };
        assert!(resources.visit(frame.site()).is_ok());
        resources.bounds.cancel().cancel(CancelCause::Requested);
        assert!(matches!(resources.visit(frame.site()),
            Err(Failure::Scalar { site: Site::Expression(ExpressionId(17)), stop })
            if *stop == (Stop::Cancelled { cause: CancelCause::Requested })));
    }

    #[trace("interface-010-AC-3", "interface-003-AC-2")]
    #[test]
    fn selected_discrete_stops_keep_expression_site_and_native_request() {
        let mut resources = resources();
        resources.limits.work = 0;
        resources.limits.stack_frames = 0;
        resources.limits.scratch_elements = 0;
        let expression = ExpressionId(17);
        let site = Site::Expression(expression);
        let storage = resources.storage.clone();
        let mut machine = Machine {
            fixed_storage: storage.reserve(0).unwrap(),
            storage,
            checks: Checks {
                expressions: Vec::new(),
                returns: Vec::new(),
            },
            frames: Vec::new(),
            values: Vec::new(),
            arguments: Vec::new(),
            bindings: Vec::new(),
            touched_flags: Vec::new(),
            touched: Vec::new(),
            active_bindings: 0,
            active_folds: 0,
            projections: Vec::new(),
            computed: Vec::new(),
        };
        for (result, expected) in [
            (resources.visit(site), StepResource::Work),
            (
                machine.frame(
                    Frame::SequenceElement {
                        expression,
                        position: 0,
                        scope: Scope {
                            function: FunctionId(0),
                            start: 0,
                            len: 0,
                            invocation: 0,
                        },
                    },
                    &resources,
                ),
                StepResource::Stack,
            ),
            (
                machine.slot(&resources, site),
                StepResource::ScratchElements,
            ),
            (
                resources.reserve::<Value>(0, 1, site).map(|_| ()),
                StepResource::ScratchElements,
            ),
        ] {
            match result {
                Err(Failure::Stop(stop)) => {
                    assert_eq!(stop.site, Some(site.into()));
                    assert_eq!(stop.resource, expected);
                    assert_eq!(stop.limit, Some(0));
                    assert_eq!(stop.spent, 0);
                    assert_eq!(stop.requested, Integer::one());
                }
                _ => panic!("expected a discrete resource refusal"),
            }
        }
        assert!(machine.frames.is_empty());
        assert_eq!(resources.storage.live(), 0);
        resources.bounds.cancel().cancel(CancelCause::Requested);
        assert!(
            matches!(resources.visit(site), Err(Failure::Scalar { site: Site::Expression(ExpressionId(17)), stop })
            if *stop == (Stop::Cancelled { cause: CancelCause::Requested }))
        );
    }

    #[trace("interface-003-AC-3", "interface-008-AC-3")]
    #[test]
    fn completed_payload_storage_does_not_debit_next_invocation_scratch() {
        let previous = InvocationWorkspace::new(100, 20).unwrap();
        let published = previous.storage.reserve(80).unwrap();
        assert_eq!(previous.storage.live(), 100);
        let next = InvocationWorkspace::new(100, 20).unwrap();
        assert_eq!(next.storage.live(), 20);
        drop(previous);
        assert_eq!(published.bytes(), 80);
        drop(published);
    }
}
