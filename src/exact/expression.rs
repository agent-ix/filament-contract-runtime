// SPDX-License-Identifier: AGPL-3.0-or-later
//! Function application under exact semantics (filament-specification/FR-146,
//! FR-273).
//!
//! AD-002 controls this runtime function boundary. Generated code supplies
//! resumable body states; this crate does not derive purity, termination or
//! definedness. Admission checks the declarations and upstream-discharge
//! marker before any package becomes callable. Calls share one immutable bounds
//! policy and one live storage owner. The scheduler admits suspended states
//! before constructing them and polls cancellation between transitions.

use alloc::boxed::Box;
use alloc::string::{String, ToString};
use alloc::vec::Vec;
use core::cell::Cell;
use core::mem::size_of;
use core::sync::atomic::{AtomicUsize, Ordering};

use filament_exact::{
    Bounds, CheckedInvariantCause, DecimalLoss, FieldValue, IeeeExactLoss, IeeeFlags,
    IllTypedCause, Needed, Outcome, PhysicalStop, Refusal, SemanticStop, Stop, StorageBudget,
    StorageLease, Value, ValueType,
};
use filament_semantic_value::declaration::{TypeCheckError, TypeEnvironment};
use filament_semantic_value::object_closure::ObjectClosure;
use ix_trace_rs::implements;

use crate::scalar::{IeeeItemRequirement, IntegerDivisionConsumer};

/// The authority's two checking modes, moved rather than added: the
/// authority threads a `CheckMode` through its own per-expression checking
/// entry point, so any one expression (including a standalone one) can be
/// checked under either mode independently. This port instead takes
/// `CheckMode` once, at [`PackageDeclarations::check`]'s package boundary —
/// every function in a package shares one mode — and
/// [`CheckedPackage::check_expression`] (which checks a standalone
/// [`CheckedExpression`] against an already-checked package) takes no
/// `CheckMode` parameter of its own at all, inheriting `Linked` implicitly
/// from the package it is checked against. Only [`CheckMode::Linked`] ever
/// admits a callable package (FR-273-AC-6; AD-002).
#[non_exhaustive]
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub enum CheckMode {
    /// Every definedness obligation is discharged; the package is callable.
    Linked,
    /// Typing-only. Out of scope here: [`PackageDeclarations::check`] refuses
    /// it structurally, so no package checked under `Kernel` is ever
    /// callable.
    Kernel,
}

/// The source of the checked package identity: a monotonic counter stamped once per
/// [`PackageDeclarations::check`] call. `thumbv7em-none-eabi` has
/// compare-and-swap, so `AtomicUsize` is available at this crate's MSRV
/// (1.98.1) on the governed target; `Ordering::Relaxed` is enough because the
/// property this counter needs is "does not race across concurrent `check`
/// calls," not any cross-thread happens-before relationship with other
/// state. `fetch_add` wraps silently on overflow rather than panicking, and
/// `usize` is 32 bits on that governed target, so this is not an unbounded
/// identity: the 2^32-nd `check` call on a process's lifetime wraps back to
/// `0` and would be indistinguishable from whichever still-live package was
/// stamped `0` first. That ceiling is far beyond any real program's package
/// count, and no test in this crate proves the wrapped case refuses, so the
/// invariant this crate actually holds is "does not repeat within a
/// realistic package count," not "never repeats."
static NEXT_PACKAGE_ID: AtomicUsize = AtomicUsize::new(0);

/// A checking node budget.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub struct CheckingLimits {
    nodes: u64,
}

impl CheckingLimits {
    /// Construct a checking node budget.
    pub fn new(nodes: u64) -> Self {
        Self { nodes }
    }

    /// The node-count ceiling, carried for the checker contract. A generated
    /// body has no AST this runtime can count, so it is not enforced here.
    pub fn nodes(self) -> u64 {
        self.nodes
    }
}

impl Default for CheckingLimits {
    fn default() -> Self {
        Self { nodes: u64::MAX }
    }
}

/// A generated factory for one owned, resumable invocation state.
///
/// The producer declares the maximum additional owned storage for live locals
/// and pending child arguments/results that is not included in the concrete
/// state or the received argument vector. This reservation remains held
/// throughout the invocation, including when the state is suspended.
pub struct Body {
    state_bytes: usize,
    additional_bytes: u64,
    factory: Box<dyn Fn(Vec<Value>) -> Result<Box<dyn BodyState>, Stop>>,
}

impl Body {
    /// Declare a resumable body with a bounded auxiliary storage footprint.
    /// The concrete state allocation is included automatically. The factory
    /// and transitions must fit their declared extra storage.
    #[implements("FR-273-AC-9")]
    pub fn new<S, F>(additional_bytes: u64, factory: F) -> Self
    where
        S: BodyState + 'static,
        F: Fn(Vec<Value>) -> S + 'static,
    {
        Self {
            state_bytes: size_of::<S>(),
            additional_bytes,
            factory: Box::new(move |arguments| {
                trybox::or_drop(factory(arguments))
                    .map(|state| state as Box<dyn BodyState>)
                    .map_err(|_| allocation_stop(size_of::<S>()))
            }),
        }
    }

    #[implements("FR-273-AC-2", "FR-273-AC-9")]
    fn start<'a>(
        &self,
        arguments: Vec<Value>,
        result: &'a ValueType,
        storage: &StorageBudget,
    ) -> Result<ActiveState<'a>, Stop> {
        let argument_bytes = allocation_bytes::<Value>(arguments.capacity())?;
        let amount = self
            .additional_bytes
            .checked_add(filament_exact::length_amount(self.state_bytes))
            .and_then(|size| size.checked_add(filament_exact::length_amount(argument_bytes)))
            .ok_or_else(capacity_stop)?;
        let lease = storage.reserve(amount)?;
        let state = (self.factory)(arguments)?;
        Ok(ActiveState {
            state,
            result,
            _lease: lease,
        })
    }
}

struct ActiveState<'a> {
    state: Box<dyn BodyState>,
    result: &'a ValueType,
    _lease: StorageLease,
}

fn capacity_stop() -> Stop {
    Stop::Physical(PhysicalStop::Capacity {
        requested: Needed::Unrepresentable,
    })
}

fn allocation_stop(requested_bytes: usize) -> Stop {
    Stop::Physical(PhysicalStop::Allocation { requested_bytes })
}

fn allocation_bytes<T>(count: usize) -> Result<usize, Stop> {
    count.checked_mul(size_of::<T>()).ok_or_else(capacity_stop)
}

/// Admit the actual live vector capacity before growing it.
#[implements("FR-006-AC-3", "FR-273-AC-9")]
fn push_admitted<T>(values: &mut Vec<T>, lease: &mut StorageLease, value: T) -> Result<(), Stop> {
    reserve_next(values, lease)?;
    values.push(value);
    Ok(())
}

fn reserve_next<T>(values: &mut Vec<T>, lease: &mut StorageLease) -> Result<(), Stop> {
    if values.len() == values.capacity() {
        let count = values.len().checked_add(1).ok_or_else(capacity_stop)?;
        let bytes = allocation_bytes::<T>(count)?;
        lease.resize(filament_exact::length_amount(bytes))?;
        values
            .try_reserve_exact(1)
            .map_err(|_| allocation_stop(bytes))?;
    }
    Ok(())
}

/// One transition from a generated function body.
pub enum BodyStep {
    /// Suspend the current body and call a checked function.
    Call {
        /// Declared checked function name.
        function: String,
        /// Completed arguments in parameter order.
        arguments: Vec<Value>,
    },
    /// Finish this body with an outcome.
    Return(Outcome<Value>),
}

/// One owned function invocation, resumed after a child call completes.
pub trait BodyState {
    /// Run one transition; `completed` contains the returned child value.
    fn step(&mut self, frame: &Frame<'_, '_>, completed: Option<Value>) -> BodyStep;
}

impl<F> BodyState for F
where
    F: for<'a, 'm> FnMut(&Frame<'a, 'm>, Option<Value>) -> BodyStep,
{
    fn step(&mut self, frame: &Frame<'_, '_>, completed: Option<Value>) -> BodyStep {
        self(frame, completed)
    }
}

/// One function of a [`PackageDeclarations`], declared before checking.
pub struct FunctionDeclaration {
    /// The function's name, unique within its package.
    pub name: String,
    /// Parameter names and declared types, in call order.
    pub parameters: Vec<(String, ValueType)>,
    /// The declared result type.
    pub result: ValueType,
    /// The IEEE item requirements this function's body discharges (FR-009).
    pub ieee_requirements: Vec<IeeeItemRequirement>,
    /// The integer-division consumers this function's body discharges
    /// (FR-009).
    pub integer_division_consumers: Vec<IntegerDivisionConsumer>,
    /// Whether this function's `decreases` termination measure was
    /// discharged upstream. `check` refuses a function for which this is
    /// `false`: AD-002 keeps this crate from re-deriving that proof itself.
    pub measure_discharged: bool,
    /// The factory for this function's resumable body state.
    pub body: Body,
}

/// An unchecked package: its [`TypeEnvironment`] and its declared functions.
#[derive(Default)]
pub struct PackageDeclarations {
    /// The package's type environment.
    pub types: TypeEnvironment,
    /// The package's declared functions.
    pub functions: Vec<FunctionDeclaration>,
}

/// Where a [`CheckRefusal`] or a non-completed [`Evaluation`] originates.
/// Ported from the authority verbatim: variant names, fields and order.
#[non_exhaustive]
#[derive(Clone, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub enum Origin {
    /// The `index`-th declared function's own body.
    Body {
        /// The function's name.
        function: String,
        /// The function's index in its package.
        index: usize,
    },
    /// The `index`-th declared function's termination measure.
    Measure {
        /// The function's name.
        function: String,
        /// The function's index in its package.
        index: usize,
    },
    /// A standalone [`CheckedExpression`], not any package function.
    Expression,
}

/// An origin and the child path reached from it. Ported from the authority
/// verbatim: field names and order.
#[derive(Clone, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub struct Location {
    /// The origin.
    pub origin: Origin,
    /// The child-index path from the origin.
    pub path: Vec<usize>,
}

fn location_at(origin: Origin) -> Location {
    Location {
        origin,
        path: Vec::new(),
    }
}

/// Why [`PackageDeclarations::check`] or [`CheckedPackage::check_expression`]
/// refuses, before body execution.
///
/// This crate does not derive purity, termination or definedness itself
/// (AD-002): that proof stays entirely in the authority's own
/// `Typer`/definedness/termination machinery, deliberately not ported here.
/// `check` here verifies only what a generated package can carry as its own
/// admitted fact: declared types are members of the package's
/// [`TypeEnvironment`], no two functions share a name, every function's
/// termination measure was discharged upstream, and the package is checked
/// under [`CheckMode::Linked`].
///
/// Unlike [`InputRefusal`] (ported verbatim: variant names, fields and
/// order), `CheckCause` is **narrowed, not ported**: the authority's own
/// check-refusal cause carries twelve variants plus `code()`/`cause()`
/// accessors, covering every definedness, purity and termination obligation
/// its `Typer`/checker proves. AD-002 keeps that whole proof out of this
/// crate, so only what a generated package can itself carry as an admitted
/// fact survives here, alongside native type-walk storage failures. Two variants
/// were invented rather than carried over: `UndischargedMeasure` trusts an
/// upstream-discharged flag instead of proving termination itself, and
/// `UnsupportedCheckMode` gates the [`CheckMode`] this port *moved*, not
/// added: the authority threads a `CheckMode` through its own per-expression
/// checking entry point, but this port's [`CheckedPackage::check_expression`]
/// takes no such parameter at all — it inherits `Linked` implicitly from the
/// already-checked [`CheckedPackage`] a standalone expression is checked
/// against. [`PackageDeclarations::check`] is where this port instead takes
/// an explicit `CheckMode`, once, at the package boundary (see
/// [`CheckMode`]'s own documentation for the full seam). Treat this type as
/// this port's own closed vocabulary, not as evidence of a verbatim port.
#[non_exhaustive]
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum CheckCause {
    /// A declared parameter or result type is not admitted by the package's
    /// [`TypeEnvironment`].
    IllTyped(IllTypedCause),
    /// Typed operating stop from the shared declared-type walk.
    /// Semantic `Refused` errors are projected to [`Self::IllTyped`].
    TypeCheck(TypeCheckError),
    /// Two functions share one name: `call` could not tell which is meant.
    AmbiguousName {
        /// The ambiguous name.
        name: String,
        /// Every declaring locus.
        loci: Vec<Location>,
    },
    /// The function's termination measure was not discharged upstream: no
    /// termination proof backs its body, so it can never become callable.
    UndischargedMeasure,
    /// [`CheckMode::Kernel`]: out of scope (AD-002; FR-273-AC-6). Only a
    /// package checked under [`CheckMode::Linked`] is ever callable.
    UnsupportedCheckMode,
}

impl From<TypeCheckError> for CheckCause {
    #[implements("FR-273-AC-14")]
    fn from(error: TypeCheckError) -> Self {
        match error {
            TypeCheckError::Refused(refusal) => Self::IllTyped(refusal.cause),
            native @ TypeCheckError::Stopped(_) => Self::TypeCheck(native),
        }
    }
}

/// A single refusal `check` produced, located at its origin.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct CheckRefusal {
    /// Where the refusal originates.
    pub location: Location,
    /// The typed cause.
    pub cause: CheckCause,
}

impl PackageDeclarations {
    /// Admit this package under `mode`, or refuse every violation found.
    /// Admission happens once, before any package is
    /// callable (FR-273-AC-1). A resource or cancellation stop during type checking stops
    /// checking immediately, after any earlier semantic refusals, without
    /// allocating its diagnostic. Preparing ordinary diagnostics before that
    /// walk retains the existing allocation contract.
    #[implements("FR-273-AC-1", "FR-273-AC-14")]
    pub fn check(
        self,
        mode: CheckMode,
        _limits: CheckingLimits,
        bounds: &Bounds,
        storage: &StorageBudget,
    ) -> Result<CheckedPackage, Vec<CheckRefusal>> {
        if matches!(mode, CheckMode::Kernel) {
            return Err(alloc::vec![CheckRefusal {
                location: location_at(Origin::Expression),
                cause: CheckCause::UnsupportedCheckMode,
            }]);
        }

        let mut refusals = Vec::new();
        for (index, function) in self.functions.iter().enumerate() {
            let loci: Vec<Location> = self
                .functions
                .iter()
                .enumerate()
                .filter(|(_, other)| other.name == function.name)
                .map(|(other_index, other)| {
                    location_at(Origin::Body {
                        function: other.name.clone(),
                        index: other_index,
                    })
                })
                .collect();
            if loci.len() > 1 {
                refusals.push(CheckRefusal {
                    location: location_at(Origin::Body {
                        function: function.name.clone(),
                        index,
                    }),
                    cause: CheckCause::AmbiguousName {
                        name: function.name.clone(),
                        loci,
                    },
                });
            }
        }
        if !refusals.is_empty() {
            return Err(refusals);
        }

        for (index, function) in self.functions.iter().enumerate() {
            let location = || {
                location_at(Origin::Body {
                    function: function.name.clone(),
                    index,
                })
            };
            for value_type in function
                .parameters
                .iter()
                .map(|(_, value_type)| value_type)
                .chain([&function.result])
            {
                // Prepare the diagnostic before the fallible owner walk. Reporting
                // its denied reservation then needs neither a vector growth nor
                // a copy of the function name.
                refusals.reserve(1);
                let location = location();
                if let Err(error) = self.types.try_check_type(value_type, bounds, storage) {
                    let native = !matches!(error, TypeCheckError::Refused(_));
                    refusals.push(CheckRefusal {
                        location,
                        cause: error.into(),
                    });
                    if native {
                        return Err(refusals);
                    }
                }
            }
            if !function.measure_discharged {
                refusals.push(CheckRefusal {
                    location: location(),
                    cause: CheckCause::UndischargedMeasure,
                });
            }
        }
        if !refusals.is_empty() {
            return Err(refusals);
        }

        Ok(CheckedPackage(Box::new(CheckedPackageFields {
            types: self.types,
            functions: self.functions,
            active: Cell::new(false),
            id: NEXT_PACKAGE_ID.fetch_add(1, Ordering::Relaxed),
        })))
    }
}

/// A package admitted by [`PackageDeclarations::check`]: every declared
/// function is callable by name.
pub struct CheckedPackage(Box<CheckedPackageFields>);

/// [`CheckedPackage`]'s fields, behind one `Box`: `check` returns
/// `Result<CheckedPackage, Vec<CheckRefusal>>`, and a boxed `Ok` puts that
/// `Result`'s niche in a non-null pointer CBMC can fold, rather than in
/// padding it fills with nondeterministic bytes.
struct CheckedPackageFields {
    types: TypeEnvironment,
    functions: Vec<FunctionDeclaration>,
    active: Cell<bool>,
    /// This package's identity, stamped once from [`NEXT_PACKAGE_ID`] at
    /// [`PackageDeclarations::check`] time and carried by value from then on.
    /// Not derived from the package's address: `check` returns `CheckedPackage`
    /// by value, so any move (into an `Rc`, a `Box`, or simply up the stack)
    /// after `check` would change an address-derived identity out from under
    /// every [`CheckedExpression`] already checked against it — refusing the
    /// package's own, unmoved expression as `ForeignExpression`, silently
    /// indistinguishable from a genuine invariant violation. A monotonic
    /// counter is immune to moves and, unlike an address, is never reused
    /// once a package is dropped and its allocation recycled.
    id: usize,
}

/// A standalone expression checked against an already-checked package's
/// [`TypeEnvironment`], with its own parameters and resumable body.
pub struct CheckedExpression {
    parameters: Vec<(String, ValueType)>,
    result: ValueType,
    root: Body,
    /// The identity of the [`CheckedPackage`] this expression was checked
    /// against (a monotonic id stamped at
    /// [`PackageDeclarations::check`] time — see [`CheckedPackage`]'s own
    /// documentation) at [`CheckedPackage::check_expression`] time: it
    /// discriminates "checked against this package" from "checked against a
    /// different one" for as long as this owned, detachable value outlives
    /// the package's own lifetime, and survives the package being moved.
    /// [`plan_evaluation`] compares it against the package `evaluate` is
    /// actually called on and refuses a mismatch at the plan boundary.
    package: usize,
}

/// Why a runtime input is refused, before body execution. Ported verbatim from
/// the authority (variant names, fields and order), minus its `thiserror`
/// derive: this crate is `no_std` and has no `std::error::Error`.
#[non_exhaustive]
#[derive(Clone, Debug, Eq, Hash, PartialEq)]
pub enum InputRefusal {
    /// No function of this name is declared.
    UnknownFunction(String),
    /// The supplied argument count does not match the declared parameter
    /// count.
    Arity {
        /// The declared parameter count.
        declared: usize,
        /// The supplied argument count.
        supplied: usize,
    },
    /// The argument at `parameter` is not admitted by its declared type.
    WrongValueKind {
        /// The zero-based parameter position.
        parameter: usize,
    },
    /// The argument at `parameter` contains a reference absent from the
    /// supplied [`ObjectClosure`].
    DanglingReference {
        /// The zero-based parameter position.
        parameter: usize,
    },
}

impl InputRefusal {
    /// The authority returns a `crate::diagnostic::Code` this crate does not
    /// have; this is that port, as the stable string the authority's `Code`
    /// itself renders.
    pub fn code(&self) -> &'static str {
        match self {
            Self::UnknownFunction(_) => "missing_declaration",
            Self::Arity { .. } | Self::WrongValueKind { .. } => "invalid_runtime_input",
            Self::DanglingReference { .. } => "dangling_reference",
        }
    }

    /// The stable machine-readable cause tag.
    pub fn cause(&self) -> &'static str {
        match self {
            Self::UnknownFunction(_) => "missing-name",
            Self::Arity { .. } | Self::WrongValueKind { .. } => "wrong-value-kind",
            Self::DanglingReference { .. } => "absent-target-in-complete-population",
        }
    }
}

/// What a completed application discarded. Ported verbatim from the
/// authority: variant names and order.
#[non_exhaustive]
#[derive(Debug, Eq, PartialEq)]
pub enum ValueLoss {
    /// A rounded decimal operation or conversion (FR-140).
    Decimal(DecimalLoss),
    /// An IEEE-to-exact conversion (FR-148).
    IeeeExact(IeeeExactLoss),
    /// The non-empty flag set an IEEE operation raised (FR-148).
    IeeeFlags(IeeeFlags),
}

/// A loss record and the expression that produced it. Ported verbatim from
/// the authority: field names and order.
#[derive(Debug, Eq, PartialEq)]
pub struct LocatedLoss {
    /// The producing location.
    pub location: Location,
    /// What was discarded.
    pub loss: ValueLoss,
}

/// A completed or stopped application.
///
/// This crate has no AST to walk, so no producer here ever populates
/// `location` or `losses`: a host body reports neither through [`Frame`]'s
/// public surface. Both fields keep the authority's shape so a future
/// codegen-emitted location path (tracked separately from this issue) is an
/// additive change, not a breaking one; today `location` is always `None`
/// and `losses` is always empty.
#[derive(Debug)]
pub struct Evaluation {
    /// The outcome.
    pub outcome: Outcome<Value>,
    /// Where a non-completed outcome originated; `None` when completed, and
    /// today always `None` (see the struct's own documentation).
    pub location: Option<Location>,
    /// The loss records of the operations a completed evaluation performed,
    /// in evaluation order; today always empty (see the struct's own
    /// documentation).
    pub losses: Vec<LocatedLoss>,
}

#[implements("FR-273-AC-2", "FR-273-AC-3")]
fn validate_arguments(
    parameters: &[(String, ValueType)],
    arguments: &[Value],
    objects: &ObjectClosure,
    bounds: &Bounds,
    storage: &StorageBudget,
) -> Result<(), EvaluationRefusal> {
    if parameters.len() != arguments.len() {
        return Err(InputRefusal::Arity {
            declared: parameters.len(),
            supplied: arguments.len(),
        }
        .into());
    }
    bounds.poll()?;
    let mut pending = Vec::new();
    let mut lease = storage.reserve(0)?;
    for (parameter, ((_, value_type), argument)) in parameters.iter().zip(arguments).enumerate() {
        if !value_type.admits(argument, bounds, storage)? {
            return Err(InputRefusal::WrongValueKind { parameter }.into());
        }
        push_admitted(&mut pending, &mut lease, argument)?;
        while let Some(value) = pending.pop() {
            bounds.poll()?;
            match value {
                Value::Reference(reference) => {
                    if !objects.contains(reference) {
                        return Err(InputRefusal::DanglingReference { parameter }.into());
                    }
                }
                Value::Option(option) => {
                    if let Some(child) = option.payload() {
                        push_admitted(&mut pending, &mut lease, child)?;
                    }
                }
                Value::Composite(composite) => {
                    for slot in composite.slots() {
                        bounds.poll()?;
                        if let FieldValue::Present(child) = slot {
                            push_admitted(&mut pending, &mut lease, child)?;
                        }
                    }
                }
                Value::Union(union) => {
                    for child in union.payload() {
                        bounds.poll()?;
                        push_admitted(&mut pending, &mut lease, child)?;
                    }
                }
                Value::Collection(collection) => {
                    for child in collection.elements() {
                        bounds.poll()?;
                        push_admitted(&mut pending, &mut lease, child)?;
                    }
                }
                Value::Map(map) => {
                    for (key, child) in map.entries() {
                        bounds.poll()?;
                        push_admitted(&mut pending, &mut lease, key)?;
                        push_admitted(&mut pending, &mut lease, child)?;
                    }
                }
                Value::Boolean(_)
                | Value::Integer(_)
                | Value::Rational(_)
                | Value::Decimal(_)
                | Value::Float(_)
                | Value::Quantity(_)
                | Value::Text(_)
                | Value::Bytes(_)
                | Value::JsonObject(_)
                | Value::String(_)
                | Value::Uuid(_)
                | Value::Timestamp(_)
                | Value::Enum(_)
                | Value::ClockReference(_)
                | Value::UnavailableSequenceOccurrence
                | Value::Population(_) => {}
            }
        }
    }
    Ok(())
}

/// Validate a named call without dispatching its body. The declared input
/// checks use the same bounds and storage as execution.
#[implements("FR-273-AC-2", "FR-273-AC-3")]
pub fn plan_call(
    package: &CheckedPackage,
    function: &str,
    arguments: &[Value],
    objects: &ObjectClosure,
    bounds: &Bounds,
    storage: &StorageBudget,
) -> Result<(), EvaluationRefusal> {
    let declaration = package
        .function(function)
        .ok_or_else(|| InputRefusal::UnknownFunction(function.to_string()))?;
    validate_arguments(&declaration.parameters, arguments, objects, bounds, storage)
}

/// Why a checked call or expression could not begin execution.
#[non_exhaustive]
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum EvaluationRefusal {
    /// A declared input was not admitted.
    Input(InputRefusal),
    /// The expression belongs to another package.
    ForeignExpression,
    /// Bounds, cancellation or storage stopped input validation.
    Stopped(Stop),
}

impl From<InputRefusal> for EvaluationRefusal {
    fn from(refusal: InputRefusal) -> Self {
        Self::Input(refusal)
    }
}

impl From<Stop> for EvaluationRefusal {
    fn from(stop: Stop) -> Self {
        Self::Stopped(stop)
    }
}

/// Validate a standalone checked expression without dispatching its body.
#[implements("FR-273-AC-2", "FR-273-AC-3")]
pub fn plan_evaluation(
    package: &CheckedPackage,
    expression: &CheckedExpression,
    arguments: &[Value],
    objects: &ObjectClosure,
    bounds: &Bounds,
    storage: &StorageBudget,
) -> Result<(), EvaluationRefusal> {
    if expression.package != package.identity() {
        return Err(EvaluationRefusal::ForeignExpression);
    }
    validate_arguments(&expression.parameters, arguments, objects, bounds, storage)
}

#[implements("FR-278-AC-1")]
fn checked_stop(cause: CheckedInvariantCause) -> Stop {
    Stop::Semantic(SemanticStop::Refused(Refusal::CheckedInvariant { cause }))
}

fn evaluation(outcome: Outcome<Value>) -> Evaluation {
    Evaluation {
        outcome,
        location: None,
        losses: Vec::new(),
    }
}

fn validation_outcome(error: EvaluationRefusal) -> Result<Evaluation, InputRefusal> {
    match error {
        EvaluationRefusal::Input(refusal) => Err(refusal),
        EvaluationRefusal::ForeignExpression => Ok(evaluation(Outcome::Stopped(checked_stop(
            CheckedInvariantCause::ForeignCheckedExpression,
        )))),
        EvaluationRefusal::Stopped(stop) => Ok(evaluation(Outcome::Stopped(stop))),
    }
}

struct ExecutionGuard<'a>(&'a Cell<bool>);

impl Drop for ExecutionGuard<'_> {
    fn drop(&mut self) {
        self.0.set(false);
    }
}

impl CheckedPackage {
    fn begin(&self) -> Option<ExecutionGuard<'_>> {
        if self.0.active.replace(true) {
            None
        } else {
            Some(ExecutionGuard(&self.0.active))
        }
    }

    fn function(&self, name: &str) -> Option<&FunctionDeclaration> {
        self.0
            .functions
            .iter()
            .find(|function| function.name == name)
    }

    /// This package's own identity: a monotonic id stamped once at
    /// [`PackageDeclarations::check`] time, used to bind a
    /// [`CheckedExpression`] to the package that checked it. See
    /// [`CheckedExpression`]'s own documentation
    /// for why this is not derived from the package's address.
    fn identity(&self) -> usize {
        self.0.id
    }

    /// Check a standalone expression's parameters and result type against
    /// this package's [`TypeEnvironment`].
    #[implements("FR-273-AC-14")]
    pub fn check_expression(
        &self,
        parameters: Vec<(String, ValueType)>,
        result: ValueType,
        root: Body,
        bounds: &Bounds,
        storage: &StorageBudget,
    ) -> Result<CheckedExpression, CheckRefusal> {
        let refuse = |cause| CheckRefusal {
            location: location_at(Origin::Expression),
            cause,
        };
        for (_, value_type) in &parameters {
            if let Err(error) = self.0.types.try_check_type(value_type, bounds, storage) {
                return Err(refuse(error.into()));
            }
        }
        if let Err(error) = self.0.types.try_check_type(&result, bounds, storage) {
            return Err(refuse(error.into()));
        }
        Ok(CheckedExpression {
            parameters,
            result,
            root,
            package: self.identity(),
        })
    }

    /// Validate a named call and drive its body under the caller's bounds and
    /// live storage owner.
    #[implements("FR-273-AC-2", "FR-273-AC-8", "FR-273-AC-9")]
    pub fn call(
        &self,
        function: &str,
        arguments: Vec<Value>,
        objects: &ObjectClosure,
        bounds: &Bounds,
        storage: &StorageBudget,
    ) -> Result<Evaluation, InputRefusal> {
        if let Err(error) = plan_call(self, function, &arguments, objects, bounds, storage) {
            return validation_outcome(error);
        }
        let outcome = match self.begin() {
            Some(_execution) => match self.function(function) {
                Some(declaration) => self.run(
                    &declaration.body,
                    &declaration.result,
                    arguments,
                    objects,
                    bounds,
                    storage,
                ),
                None => {
                    Outcome::Stopped(checked_stop(CheckedInvariantCause::UnknownCheckedFunction))
                }
            },
            None => Outcome::Stopped(checked_stop(CheckedInvariantCause::PackageReentry)),
        };
        Ok(evaluation(outcome))
    }

    /// Evaluate a standalone checked expression under the same contract as a call.
    pub fn evaluate(
        &self,
        expression: &CheckedExpression,
        arguments: Vec<Value>,
        objects: &ObjectClosure,
        bounds: &Bounds,
        storage: &StorageBudget,
    ) -> Result<Evaluation, InputRefusal> {
        if let Err(error) = plan_evaluation(self, expression, &arguments, objects, bounds, storage)
        {
            return validation_outcome(error);
        }
        let outcome = match self.begin() {
            Some(_execution) => self.run(
                &expression.root,
                &expression.result,
                arguments,
                objects,
                bounds,
                storage,
            ),
            None => Outcome::Stopped(checked_stop(CheckedInvariantCause::PackageReentry)),
        };
        Ok(evaluation(outcome))
    }

    fn run(
        &self,
        root: &Body,
        result_type: &ValueType,
        arguments: Vec<Value>,
        objects: &ObjectClosure,
        bounds: &Bounds,
        storage: &StorageBudget,
    ) -> Outcome<Value> {
        match self.run_bounded(root, result_type, arguments, objects, bounds, storage) {
            Ok(value) => Outcome::Completed(value),
            Err(stop) => Outcome::Stopped(stop),
        }
    }

    /// Drive one transition at a time. The live stack's backing allocation and
    /// each active body state hold independent leases on the invocation owner.
    #[implements(
        "FR-273-AC-7",
        "FR-273-AC-9",
        "FR-273-AC-10",
        "FR-273-AC-11",
        "FR-010-AC-1",
        "FR-010-AC-6"
    )]
    fn run_bounded(
        &self,
        root: &Body,
        result_type: &ValueType,
        arguments: Vec<Value>,
        objects: &ObjectClosure,
        bounds: &Bounds,
        storage: &StorageBudget,
    ) -> Result<Value, Stop> {
        bounds.poll()?;
        let mut states = Vec::new();
        let mut stack_lease = storage.reserve(0)?;
        reserve_next(&mut states, &mut stack_lease)?;
        states.push(root.start(arguments, result_type, storage)?);
        let mut child_result = None;
        let context = Frame {
            objects,
            bounds,
            storage,
        };
        loop {
            bounds.poll()?;
            let current = states
                .last_mut()
                .ok_or_else(|| checked_stop(CheckedInvariantCause::GeneratedUnexpectedOutcome))?;
            match current.state.step(&context, child_result.take()) {
                BodyStep::Call {
                    function,
                    arguments,
                } => {
                    bounds.poll()?;
                    let callee = self.function(&function).ok_or_else(|| {
                        checked_stop(CheckedInvariantCause::UnknownCheckedFunction)
                    })?;
                    match validate_arguments(
                        &callee.parameters,
                        &arguments,
                        objects,
                        bounds,
                        storage,
                    ) {
                        Ok(()) => {}
                        Err(EvaluationRefusal::Stopped(stop)) => return Err(stop),
                        Err(EvaluationRefusal::Input(_) | EvaluationRefusal::ForeignExpression) => {
                            return Err(checked_stop(
                                CheckedInvariantCause::GeneratedArgumentShapeMismatch,
                            ));
                        }
                    }
                    bounds.poll()?;
                    reserve_next(&mut states, &mut stack_lease)?;
                    states.push(callee.body.start(arguments, &callee.result, storage)?);
                }
                BodyStep::Return(Outcome::Completed(value)) => {
                    bounds.poll()?;
                    let expected = current.result;
                    states.pop();
                    if !expected.admits(&value, bounds, storage)? {
                        return Err(checked_stop(
                            CheckedInvariantCause::GeneratedUnexpectedOutcome,
                        ));
                    }
                    if states.is_empty() {
                        return Ok(value);
                    }
                    child_result = Some(value);
                }
                BodyStep::Return(Outcome::Stopped(stop)) => return Err(stop),
            }
        }
    }

    /// The IEEE item requirements the named function's body discharges
    /// (FR-009), or `None` if no such function is declared.
    pub fn ieee_requirements(&self, function: &str) -> Option<&[IeeeItemRequirement]> {
        self.function(function)
            .map(|declaration| declaration.ieee_requirements.as_slice())
    }

    /// The integer-division consumers the named function's body discharges
    /// (FR-009), or `None` if no such function is declared.
    pub fn integer_division_consumers(&self, function: &str) -> Option<&[IntegerDivisionConsumer]> {
        self.function(function)
            .map(|declaration| declaration.integer_division_consumers.as_slice())
    }
}

/// Shared context supplied to one generated body transition.
pub struct Frame<'a, 'm> {
    objects: &'a ObjectClosure,
    bounds: &'a Bounds,
    storage: &'m StorageBudget,
}

impl Frame<'_, '_> {
    /// The invocation's shared value policy and original cancellation handle.
    pub fn bounds(&self) -> &Bounds {
        self.bounds
    }

    /// The invocation's storage owner for bounded body operations.
    pub fn storage(&self) -> &StorageBudget {
        self.storage
    }

    /// The [`ObjectClosure`] this call was made against.
    pub fn objects(&self) -> &ObjectClosure {
        self.objects
    }
}
