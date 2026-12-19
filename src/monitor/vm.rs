// SPDX-License-Identifier: AGPL-3.0-or-later
//! Iterative execution of ordinary retained expressions, with no source evaluator.

mod collections;
mod folding;
mod mapping;
mod unions;

use alloc::{boxed::Box, rc::Rc, vec::Vec};
use core::cell::{Cell, RefCell};
use ix_trace_rs::implements;

use filament_exact::{
    Bounds, CollectionValue, CompositeValue, FieldValue, Integer, IntegerArithmetic, LimitKind,
    Needed, OrderedOperands, Outcome, PhysicalStop, Stop, StorageBudget, StorageClass,
    StorageLease, UnionValue, Value, ValueArc, ValueType,
};
use filament_semantic_value::{
    declaration::CompositeShape,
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
    PathCapacity(PathArenaCapacity),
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

struct Checks {
    expressions: Vec<Vec<bool>>,
    returns: Vec<bool>,
}

impl Checks {
    fn new(
        program: &Program,
        bounds: &Bounds,
        storage: &StorageBudget,
        lease: &mut StorageLease,
    ) -> Result<Self, Failure> {
        let mut expressions = reserved_vec(program.parts.expressions.len(), lease)?;
        for (index, expression) in program.parts.expressions.iter().enumerate() {
            bounds.poll()?;
            let site = Site::Expression(ExpressionId(index));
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
                        )?
                        .ok_or_else(|| broken(site, Broken::Address))?;
                        edges.push(program.types().same_type(&child.value_type, expected));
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
                    edges.push(
                        program
                            .types()
                            .same_type(value_type, &expression.value_type),
                    );
                }
                Operation::SequenceMap { body, .. } => {
                    let value = program
                        .expression(*body)
                        .ok_or_else(|| broken(site, Broken::Address))?;
                    let ValueType::Collection(result) = &expression.value_type else {
                        return Err(broken(site, Broken::Address));
                    };
                    edges = reserved_vec(1, lease)?;
                    edges.push(
                        program
                            .types()
                            .same_type(&value.value_type, result.element()),
                    );
                }
                Operation::SequenceFold { initial, body, .. } => {
                    edges = reserved_vec(2, lease)?;
                    for child in [initial, body] {
                        let value = program
                            .expression(*child)
                            .ok_or_else(|| broken(site, Broken::Address))?;
                        edges.push(
                            program
                                .types()
                                .same_type(&value.value_type, &expression.value_type),
                        );
                    }
                }
                Operation::Let { body, .. } => {
                    let value = program
                        .expression(*body)
                        .ok_or_else(|| broken(site, Broken::Address))?;
                    edges = reserved_vec(1, lease)?;
                    edges.push(
                        program
                            .types()
                            .same_type(&value.value_type, &expression.value_type),
                    );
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
                        edges.push(
                            program
                                .types()
                                .same_type(&child.value_type, &expression.value_type),
                        );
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
                        .ok_or_else(|| StepResourceStop::storage(usize::MAX))?;
                    edges = reserved_vec(count, lease)?;
                    for (argument, expected) in arguments.iter().zip(&function.parameters) {
                        let argument = program
                            .expression(*argument)
                            .ok_or_else(|| broken(site, Broken::Address))?;
                        edges.push(program.types().same_type(&argument.value_type, expected));
                    }
                    edges.push(
                        program
                            .types()
                            .same_type(&function.result, &expression.value_type),
                    );
                }
            }
            expressions.push(edges);
        }
        let mut returns = reserved_vec(program.parts.functions.len(), lease)?;
        for (index, function) in program.parts.functions.iter().enumerate() {
            bounds.poll()?;
            let body = program
                .expression(function.body)
                .ok_or_else(|| broken(Site::Function(FunctionId(index)), Broken::Address))?;
            returns.push(
                program
                    .types()
                    .same_type(&body.value_type, &function.result),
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
    // Owned leaf copies remain live until the enclosing invocation ends.
    payloads: RefCell<Option<StorageLease>>,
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
            payloads: RefCell::new(None),
        }
    }
    fn visit(&mut self) -> Result<(), Failure> {
        self.bounds.poll()?;
        let next = self.work.checked_add(1);
        if next.is_none_or(|next| next > self.limits.work) {
            return Err(StepResourceStop {
                resource: StepResource::Work,
                limit: Some(u128::from(self.limits.work)),
                spent: u128::from(self.work),
                requested: Integer::one(),
            }
            .into());
        }
        self.work = next.ok_or_else(|| StepResourceStop::storage(1))?;
        Ok(())
    }
    #[implements("interface-003-AC-2", "interface-008-AC-3")]
    fn reserve<T>(&self, live: usize, count: usize) -> Result<(Vec<T>, ScratchLease), Failure> {
        self.bounds.poll()?;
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
            }
            .into());
        }
        let mut bytes = self.storage.reserve(0)?;
        let values = reserved_vec(count, &mut bytes)?;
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
        self.bounds.poll().map_err(|stop| scalar_stop(site, stop))
    }

    fn copy_value(&self, value: &Value, site: Site) -> Result<Value, Failure> {
        let copied = value
            .checked_copy(&self.bounds, &self.storage)
            .map_err(|stop| scalar_stop(site, stop))?;
        let (value, lease) = copied
            .try_unwrap()
            .map_err(|_| broken(site, Broken::ValueStack))?;
        if let Some(lease) = lease {
            let mut payloads = self.payloads.borrow_mut();
            if let Some(current) = payloads.as_mut() {
                current
                    .merge(lease)
                    .map_err(|_| broken(site, Broken::ValueStack))?;
            } else {
                *payloads = Some(lease);
            }
        }
        Ok(value)
    }
}

/// Invocation addresses, cached native type facts and canonical computed values.
pub(super) struct Machine {
    storage: StorageBudget,
    _fixed_storage: StorageLease,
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

pub(super) struct InvocationResult {
    pub(super) value: Value,
    // The caller retains the owned leaf's storage until publication is admitted.
    pub(super) _payloads: Option<StorageLease>,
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
            _fixed_storage: lease,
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

    pub(super) fn storage(&self) -> &StorageBudget {
        &self.storage
    }

    fn frame(&mut self, frame: Frame, resources: &Resources) -> Result<(), Failure> {
        if self.frames.len() >= resources.limits.stack_frames {
            return Err(StepResourceStop {
                resource: StepResource::Stack,
                limit: Some(resources.limits.stack_frames as u128),
                spent: self.frames.len() as u128,
                requested: Integer::one(),
            }
            .into());
        }
        self.frames.push(frame);
        Ok(())
    }

    fn slot(&self, resources: &Resources) -> Result<(), Failure> {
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
            }
            .into());
        }
        Ok(())
    }

    fn value(&mut self, operand: Operand, resources: &Resources) -> Result<(), Failure> {
        self.slot(resources)?;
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
    ) -> Result<InvocationResult, Failure> {
        self.invoke_with_input(program, function, supplied, None, limits, bounds)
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
    ) -> Result<InvocationResult, Failure> {
        self.frames.clear();
        self.values.clear();
        self.arguments.clear();
        let mut resources = Resources::new(limits, bounds, self.storage.clone());
        resources.bounds.poll()?;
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
        result.map(|value| InvocationResult {
            value,
            _payloads: resources.payloads.into_inner(),
        })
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
            self.slot(resources)?;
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
            resources.visit()?;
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
                    self.value(operand, resources)?;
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
                self.value(Operand::Literal(expression), resources)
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
                self.value(operand, resources)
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
            .ok_or_else(|| StepResourceStop::storage(count))?;
        let (mut slots, lease) = resources.reserve::<FieldValue>(live, count)?;
        for operand in self
            .values
            .get(base..)
            .ok_or_else(|| broken(site, Broken::ValueStack))?
        {
            resources.visit()?;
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
                self.value(Operand::BooleanConstant(value), resources)
            }
            Outcome::Completed(value) => {
                self.slot(resources)?;
                let index = self.computed.len();
                self.computed.push(value);
                self.value(Operand::Computed(index), resources)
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
            match filament_exact::evaluate_integer_arithmetic(
                operation,
                bound,
                &resources.bounds,
                &resources.storage,
            ) {
                Outcome::Completed(value) => Outcome::Completed(Value::Integer(value)),
                Outcome::Stopped(stop) => Outcome::Stopped(stop),
            }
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
        let (value, declared_position, member) = match &node.operation {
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
            .expression(value)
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
                        resources.visit()?;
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
            || native_type_fact(program, actual, &node.value_type, resources)
                .map_err(|stop| scalar_stop(site, stop))?;
        let owner = ValueArc::clone(owner);
        self.slot(resources)?;
        let index = self.projections.len();
        self.projections
            .push(Projection::Composite { owner, position });
        let result = Operand::Projection(index);
        if !trusted {
            self.admit(program, supplied, result, &node.value_type, site, resources)?;
        }
        self.value(result, resources)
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
        self.value(active.operand, resources)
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
        self.slot(resources)?;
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
            .ok_or_else(|| StepResourceStop::storage(1))?;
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
            self.slot(resources)?;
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
fn native_type_fact(
    program: &Program,
    actual: &ValueType,
    expected: &ValueType,
    resources: &Resources,
) -> Result<bool, Stop> {
    resources.bounds.poll()?;
    if program.types().same_type(actual, expected) {
        return Ok(true);
    }
    match (actual, expected) {
        (ValueType::Composite(actual), ValueType::Composite(expected)) => program
            .types()
            .composite_conforms(actual, expected, &resources.bounds, &resources.storage),
        (ValueType::Reference(actual), ValueType::Reference(expected)) => {
            program
                .types()
                .conforms(actual, expected, &resources.bounds, &resources.storage)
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
    let mut arena = MembershipPathArena::new().map_err(Failure::PathCapacity)?;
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
    use crate::monitor::{
        build, BuildPlan, Entries, Event, Expression, Function, InputContext, Layout,
        MonitorFailureCode, ProgramParts, Reading, TypeBinding,
    };
    use alloc::{rc::Rc, vec};
    use filament_exact::{Cancel, CancelCause, ValueLimits};
    use filament_semantic_value::declaration::{
        CompositeDeclaration, FieldDeclaration, ObjectTypeDeclaration, TypeEnvironment,
        TypeEnvironmentLimits,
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
    fn live_builder_elements_are_reclaimed_on_drop() {
        let mut resources = resources();
        resources.limits.scratch_elements = 2;
        let (_values, lease) = resources.reserve::<Value>(1, 1).ok().unwrap();
        match resources.reserve::<Value>(1, 1) {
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
        assert!(resources.reserve::<Value>(1, 1).is_ok());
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
        let (values, lease) = resources.reserve::<usize>(0, 1).ok().unwrap();
        assert!(
            matches!(resources.reserve::<usize>(0, 1), Err(Failure::Kernel(Stop::Physical(PhysicalStop::WorkspaceLimit { bound, requested: Needed::Exact(requested), .. }))) if bound == bytes && requested == bytes.saturating_mul(2))
        );
        assert_eq!(resources.storage.live(), bytes);
        drop(values);
        drop(lease);
        assert_eq!(resources.storage.live(), 0);
        assert!(resources.reserve::<usize>(0, 1).is_ok());
    }

    #[trace("interface-003-AC-3")]
    #[test]
    fn cancellation_after_dispatch_reaches_nested_membership() {
        let mut resources = resources();
        assert!(resources.visit().is_ok());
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

    // A small already-admitted executable fixture at the owned program boundary.
    // Its event body evaluates 3 + 2 before returning a new canonical State.
    fn event_fixture(semantic_refusal: bool) -> (Rc<Program>, Value) {
        use filament_exact::{
            CollectionKind, CollectionType, IntegerInterval, NodeKey, Presence, Rational,
        };
        let bounds = Bounds::new(budget().scalar, Cancel::new());
        let storage = StorageBudget::new(StorageClass::Workspace, 1_000_000);
        let key = |ordinal| {
            NodeKey::construct(
                "monitor-test".into(),
                vec![filament_exact::PathSegment::Text("fixture".into())],
                ordinal,
                &bounds,
                &storage,
            )
            .unwrap()
        };
        let collection = || CollectionType::new(CollectionKind::Sequence, ValueType::Boolean, None);
        let collection_type = || ValueType::collection(collection(), &bounds, &storage).unwrap();
        let composite = |ordinal, slots: Vec<FieldValue>| {
            filament_exact::from_admitted_slots(
                key(ordinal),
                slots.into_boxed_slice(),
                &bounds,
                &storage,
            )
            .completed()
            .unwrap()
        };
        let empty = || {
            filament_exact::form(&collection(), Vec::new(), &bounds, &storage)
                .completed()
                .unwrap()
        };
        let state = |now| {
            composite(
                1,
                vec![
                    FieldValue::Present(Value::Integer(Integer::from(now))),
                    FieldValue::Present(Value::Integer(Integer::zero())),
                    FieldValue::Present(empty()),
                    FieldValue::Present(Value::Integer(Integer::zero())),
                ],
            )
        };
        let result = composite(
            5,
            vec![
                FieldValue::Present(state(2_u64)),
                FieldValue::Present(empty()),
            ],
        );
        let inputs = composite(2, vec![]);
        let binding = |ordinal, value_type| TypeBinding {
            key: key(ordinal),
            value_type,
        };
        let state_type = || ValueType::Composite(key(1));
        let result_type = || ValueType::Composite(key(5));
        let layout = Layout {
            root: key(6),
            clause: key(7),
            package_lock: Box::new([1]),
            subject: "subject".into(),
            occurrence: Box::new([1]),
            profile: "profile".into(),
            clock_binding: Box::new([1]),
            admitted_order: Box::new([1]),
            progress_context: Box::new([1]),
            state: binding(1, state_type()),
            inputs: binding(2, ValueType::Composite(key(2))),
            scope: binding(3, ValueType::Composite(key(3))),
            results: binding(4, collection_type()),
            step_result: binding(5, result_type()),
            entries: Entries {
                init: FunctionId(0),
                on_event: FunctionId(1),
                on_watermark: FunctionId(1),
                on_gap: FunctionId(1),
            },
            counter: "counter".into(),
            tick_unit: key(8),
            time_dimension: key(9),
            counter_width_bits: 8,
            max_reading_gap: 10,
            max_event_rate: Rational::from_parts(
                &Integer::one(),
                &Integer::one(),
                &bounds,
                &storage,
            )
            .unwrap(),
            uncertainty: Rational::from_parts(&Integer::zero(), &Integer::one(), &bounds, &storage)
                .unwrap(),
            buffers: Vec::new(),
            activation_capacity: Integer::zero(),
        };
        let field = |name, value_type| FieldDeclaration::new(name, value_type, Presence::Required);
        let types = TypeEnvironment::bounded(
            [
                CompositeDeclaration::new(
                    key(1),
                    "State",
                    CompositeShape::Record(vec![
                        field("now", ValueType::Integer),
                        field("history_start", ValueType::Integer),
                        field("activations", collection_type()),
                        field("event_position", ValueType::Integer),
                    ]),
                ),
                CompositeDeclaration::new(key(2), "Inputs", CompositeShape::Record(vec![])),
                CompositeDeclaration::new(key(3), "Scope", CompositeShape::Record(vec![])),
                CompositeDeclaration::new(
                    key(5),
                    "Step",
                    CompositeShape::Tuple(vec![state_type(), collection_type()]),
                ),
            ],
            core::iter::empty::<ObjectTypeDeclaration>(),
            TypeEnvironmentLimits::default(),
            &bounds,
            &storage,
        )
        .unwrap();
        let function = |ordinal, parameters, result, body| Function {
            key: key(ordinal),
            parameters,
            result,
            body: ExpressionId(body),
        };
        let expression = |ordinal, value_type, operation| Expression {
            key: key(ordinal),
            body_path: Vec::new(),
            value_type,
            operation,
        };
        let scalar_type = if semantic_refusal {
            ValueType::Int(
                IntegerInterval::construct(
                    Integer::zero(),
                    Integer::from(4_u64),
                    &bounds,
                    &storage,
                )
                .unwrap(),
            )
        } else {
            ValueType::Integer
        };
        let parts = ProgramParts {
            layout,
            types,
            functions: vec![
                function(10, vec![], state_type(), 0),
                function(
                    11,
                    vec![
                        state_type(),
                        ValueType::Integer,
                        ValueType::Composite(key(2)),
                    ],
                    result_type(),
                    5,
                ),
            ],
            expressions: vec![
                expression(12, state_type(), Operation::Literal(state(1_u64))),
                expression(13, result_type(), Operation::Literal(result)),
                expression(
                    14,
                    ValueType::Integer,
                    Operation::Literal(Value::Integer(Integer::from(3_u64))),
                ),
                expression(
                    15,
                    ValueType::Integer,
                    Operation::Literal(Value::Integer(Integer::from(2_u64))),
                ),
                expression(
                    16,
                    scalar_type,
                    Operation::IntegerAdd {
                        left: ExpressionId(2),
                        right: ExpressionId(3),
                    },
                ),
                expression(
                    17,
                    result_type(),
                    Operation::Let {
                        binding: LocalId {
                            function: FunctionId(1),
                            position: 0,
                        },
                        value: ExpressionId(4),
                        body: ExpressionId(1),
                    },
                ),
            ],
        };
        let bindings = super::super::bindings::Bindings::prepare(&parts).unwrap();
        let fields = super::super::fields::Fields::prepare(&parts, &bounds, &storage).unwrap();
        let construction =
            super::super::construction::Construction::prepare(&parts, &bounds, &storage).unwrap();
        (
            Rc::new(Program {
                parts,
                bindings,
                fields,
                construction,
            }),
            inputs,
        )
    }

    fn event<'a>(program: &'a Program, inputs: &'a Value) -> Event<'a> {
        let layout = program.layout();
        Event {
            reading: Reading {
                value: 7,
                context: InputContext {
                    package_lock: &layout.package_lock,
                    clause: &layout.clause,
                    subject: &layout.subject,
                    occurrence: &layout.occurrence,
                    clock_binding: &layout.clock_binding,
                    counter: &layout.counter,
                    tick_unit: &layout.tick_unit,
                    counter_width_bits: layout.counter_width_bits,
                    profile: &layout.profile,
                    admitted_order: &layout.admitted_order,
                },
            },
            inputs,
        }
    }

    fn state_now(monitor: &crate::monitor::Monitor) -> &Integer {
        let Value::Composite(state) = monitor.state() else {
            panic!("state record");
        };
        let Some(FieldValue::Present(Value::Integer(now))) = state.slots().first() else {
            panic!("state.now");
        };
        now
    }

    #[trace("interface-003-AC-3", "interface-008-AC-2")]
    #[test]
    fn event_limit_and_cancel_rollback_then_retry() {
        let (program, inputs) = event_fixture(false);
        let mut limit = budget();
        limit.scalar.integer_bits = 2;
        let mut monitor = build(
            BuildPlan {
                program: Rc::clone(&program),
                budget: limit,
            },
            &Cancel::new(),
        )
        .unwrap();
        let state_bytes = monitor.retained.live();
        let failure = monitor
            .event(event(&program, &inputs), &Cancel::new())
            .err()
            .unwrap();
        assert_eq!(failure.code, MonitorFailureCode::Resource);
        let stopped = failure.scalar.unwrap();
        assert!(matches!(
            stopped.stop,
            Stop::ValueLimit {
                limit: LimitKind::IntegerBits,
                bound: 2,
                needed: Needed::Exact(3)
            }
        ));
        assert_eq!(
            stopped.source_node(),
            program.expression(ExpressionId(4)).map(|node| &node.key)
        );
        assert_eq!(state_now(&monitor), &Integer::one());
        assert_eq!(monitor.baseline(), None);
        assert_eq!(monitor.retained.live(), state_bytes);

        monitor.set_step_budget(budget(), &Cancel::new()).unwrap();
        let cancel = Cancel::new();
        cancel.cancel(CancelCause::Requested);
        let failure = monitor
            .event(event(&program, &inputs), &cancel)
            .err()
            .unwrap();
        assert_eq!(failure.code, MonitorFailureCode::Cancelled);
        assert_eq!(monitor.baseline(), None);
        assert_eq!(state_now(&monitor), &Integer::one());
        let step = monitor
            .event(event(&program, &inputs), &Cancel::new())
            .ok()
            .unwrap();
        assert_eq!(state_now(&monitor), &Integer::from(2_u64));
        assert_eq!(monitor.baseline(), Some(7));
        assert!(
            matches!(step.results(), Value::Collection(results) if results.elements().is_empty())
        );
    }

    #[trace("interface-003-AC-3", "interface-003-AC-4")]
    #[test]
    fn replacing_state_requires_live_retention_and_reclaims_prior_owner() {
        let (program, inputs) = event_fixture(false);
        let mut monitor = build(
            BuildPlan {
                program: Rc::clone(&program),
                budget: budget(),
            },
            &Cancel::new(),
        )
        .unwrap();
        let mut limited = budget();
        limited.retained_bytes = usize::try_from(monitor.retained.live()).unwrap();
        monitor.set_step_budget(limited, &Cancel::new()).unwrap();
        let failure = monitor
            .event(event(&program, &inputs), &Cancel::new())
            .err()
            .unwrap();
        assert_eq!(failure.code, MonitorFailureCode::Resource);
        assert!(matches!(
            failure.stop.as_deref(),
            Some(Stop::Physical(PhysicalStop::WorkspaceLimit {
                class: StorageClass::Retained,
                ..
            }))
        ));
        assert_eq!(
            monitor.retained.live(),
            filament_exact::length_amount(limited.retained_bytes)
        );
        assert_eq!(monitor.baseline(), None);
        assert_eq!(state_now(&monitor), &Integer::one());
        monitor.set_step_budget(budget(), &Cancel::new()).unwrap();
        let step = monitor
            .event(event(&program, &inputs), &Cancel::new())
            .ok()
            .unwrap();
        let occupied = monitor.retained.live();
        drop(step);
        assert!(monitor.retained.live() < occupied);
        assert_eq!(monitor.retained.live(), monitor.state_lease.bytes());
    }

    #[trace("interface-003-AC-3", "interface-008-AC-2")]
    #[test]
    fn semantic_scalar_refusal_is_terminal_and_keeps_original_site() {
        let (program, inputs) = event_fixture(true);
        let mut monitor = build(
            BuildPlan {
                program: Rc::clone(&program),
                budget: budget(),
            },
            &Cancel::new(),
        )
        .unwrap();
        let failure = monitor
            .event(event(&program, &inputs), &Cancel::new())
            .err()
            .unwrap();
        assert_eq!(failure.code, MonitorFailureCode::Invariant);
        let failure = failure.scalar.unwrap();
        assert!(matches!(
            &failure.stop,
            Stop::Semantic(filament_exact::SemanticStop::Refused(
                filament_exact::Refusal::IntegerOutOfDomain { .. }
            ))
        ));
        assert_eq!(
            failure.source_node(),
            program.expression(ExpressionId(4)).map(|node| &node.key)
        );
        assert_eq!(monitor.baseline(), None);
        assert_eq!(state_now(&monitor), &Integer::one());
        assert_eq!(
            monitor
                .event(event(&program, &inputs), &Cancel::new())
                .err()
                .unwrap()
                .code,
            MonitorFailureCode::Terminated
        );
    }
}
