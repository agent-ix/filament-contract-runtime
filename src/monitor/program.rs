// SPDX-License-Identifier: AGPL-3.0-or-later
//! The single retained executable representation, independent of compiler storage.

use alloc::{boxed::Box, string::String, vec::Vec};
use core::{alloc::Layout as AllocationLayout, cmp::Ordering, fmt, sync::atomic::AtomicUsize};

use filament_exact::{
    Bounds, MemberId, Needed, NodeKey, NodeRankTable, OrderingOperator, PhysicalStop, Rational,
    Stop, StorageBudget, StorageLease, Value, ValueArc, ValueType, VariantId,
};
use filament_semantic_value::declaration::{CheckedEquality, EnvironmentError, TypeEnvironment};
use ix_trace_rs::implements;

/// An address in the owned expression arena, never a source identity.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ExpressionId(pub usize);

/// An address in the owned function arena, never a source identity.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct FunctionId(pub usize);

/// An address of a lexical slot within one owning function, never a source identity.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct LocalId {
    /// Function whose invocation owns this slot.
    pub function: FunctionId,
    /// Compact position among that function's lexical binding declarations.
    pub position: usize,
}

/// One source type and its shared executable value type.
#[derive(Debug, Eq, PartialEq)]
pub struct TypeBinding {
    /// Complete admitted source key, including its package and structural path.
    pub key: NodeKey,
    /// Shared leaf type; this is not a monitor-specific type vocabulary.
    pub value_type: ValueType,
}

/// The four resolved function entries of the admitted plan root.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Entries {
    /// `() -> State`.
    pub init: FunctionId,
    /// `(State, Integer delta, Inputs) -> (State, Results)`.
    pub on_event: FunctionId,
    /// `(State, Integer boundary, Scope) -> (State, Results)`.
    pub on_watermark: FunctionId,
    /// `(State, Integer gap) -> (State, Results)`.
    pub on_gap: FunctionId,
}

/// One capacity premise and its exact admitted subformula owner.
#[derive(Debug, Eq, PartialEq)]
pub struct Buffer {
    /// Complete source subformula key.
    pub owner: NodeKey,
    /// Fixed maximum active element count, not a derived capacity formula.
    pub capacity: filament_exact::Integer,
}

/// Source selection, entry associations and exact premises retained by the program.
pub struct Layout {
    /// The complete identity-bearing plan-root key.
    pub root: NodeKey,
    /// The independently selected clause key.
    pub clause: NodeKey,
    /// Canonical bytes of the independently selected package lock.
    ///
    /// The compiler binds these bytes before construction; RT does not parse
    /// or replace the lock with a local package counter.
    pub package_lock: Box<[u8]>,
    /// Independently selected subject identity.
    pub subject: String,
    /// Exact source occurrence identity retained by the lowering boundary.
    pub occurrence: Box<[u8]>,
    /// The admitted timestamped-event profile identity.
    pub profile: String,
    /// Original canonical QSpec clock-binding value encoding, not a binding identity.
    pub clock_binding: Box<[u8]>,
    /// Original independently admitted order value encoding.
    pub admitted_order: Box<[u8]>,
    /// Original stable progress association (clock/subjects/sources/scope/execution).
    pub progress_context: Box<[u8]>,
    /// Typed persistent state, including its final exact Integer event position.
    ///
    /// The shared closed record retains `event_position` after `activations`;
    /// it is not duplicated as plan metadata or a host-width counter.
    pub state: TypeBinding,
    /// Typed event captures.
    pub inputs: TypeBinding,
    /// Typed admitted-progress scope.
    pub scope: TypeBinding,
    /// Typed sequence of obligation results.
    pub results: TypeBinding,
    /// The exact two-position `(State, Results)` entry result type.
    pub step_result: TypeBinding,
    /// Resolved entry addresses; their source keys remain in the function arena.
    pub entries: Entries,
    /// Nonempty hardware counter identity, distinct from the clause clock name.
    pub counter: String,
    /// The admitted base-Time unit's source key.
    pub tick_unit: NodeKey,
    /// Independently resolved base Time dimension key.
    ///
    /// The unit and its exact scale are retained in the shared type
    /// environment's unit table, rather than copied into another unit record.
    pub time_dimension: NodeKey,
    /// Declared counter width, from one through 64 bits.
    pub counter_width_bits: u8,
    /// Largest admitted consecutive modular difference.
    pub max_reading_gap: u64,
    /// Exact positive event rate in events per tick.
    pub max_event_rate: Rational,
    /// Exact nonnegative clock uncertainty in ticks.
    pub uncertainty: Rational,
    /// Capacity associations in the admitted subformula-key order.
    pub buffers: Vec<Buffer>,
    /// Exact nonnegative bound on live activation accumulators; zero is valid.
    pub activation_capacity: filament_exact::Integer,
}

/// One ordinary closed executable expression.
///
/// These operations describe lowered expression execution, not temporal
/// formula tags. Further supported operations require a coordinated capability
/// extension; an absent operation must not be replaced by a callback.
pub enum Operation {
    /// An already admitted immutable shared value.
    Literal(Value),
    /// A parameter of this exact owning function.
    Argument {
        /// Resolved owning function.
        function: FunctionId,
        /// Position in that function's declared parameter order.
        position: usize,
    },
    /// Read a lexical slot active in this exact owning invocation.
    Local(LocalId),
    /// Evaluate once and bind the operand while evaluating the scoped body.
    Let {
        /// Compact owning slot; it has exactly one declaration in the closure.
        binding: LocalId,
        /// Initializer expression, evaluated before the binding becomes active.
        value: ExpressionId,
        /// Scoped result expression.
        body: ExpressionId,
    },
    /// An ordinary checked call, with operands in declaration order.
    Call {
        /// Resolved callee.
        function: FunctionId,
        /// Ordered argument expressions.
        arguments: Vec<ExpressionId>,
    },
    /// Construct all required record members in declaration order.
    Record {
        /// Original admitted member identities and their operand expressions.
        fields: Vec<(MemberId, ExpressionId)>,
    },
    /// Construct a canonical tuple in declaration position order.
    Tuple {
        /// Ordered operands; the result annotation supplies the admitted tuple key.
        positions: Vec<ExpressionId>,
    },
    /// Construct an admitted sequence, evaluating elements in order.
    Sequence {
        /// Ordered element operands; the result annotation supplies CollectionType.
        elements: Vec<ExpressionId>,
    },
    /// Scoped left fold over sequence occurrence order.
    SequenceFold {
        /// Sequence receiver, evaluated first and once.
        sequence: ExpressionId,
        /// Declared identity, evaluated before visiting occurrences.
        initial: ExpressionId,
        /// Current-function accumulator slot.
        accumulator: LocalId,
        /// Distinct current-function element slot.
        item: LocalId,
        /// Scoped step expression.
        body: ExpressionId,
    },
    /// Scoped order-preserving map over sequence occurrences.
    SequenceMap {
        /// Sequence receiver, evaluated first and once.
        sequence: ExpressionId,
        /// Distinct current-function element slot.
        item: LocalId,
        /// Scoped expression whose result becomes the mapped element.
        body: ExpressionId,
    },
    /// Scoped order-preserving filter over sequence occurrences.
    SequenceFilter {
        /// Sequence receiver, evaluated first and once.
        sequence: ExpressionId,
        /// Distinct current-function element slot.
        item: LocalId,
        /// Scoped Boolean expression selecting retained occurrences.
        predicate: ExpressionId,
    },
    /// Count sequence occurrences as an exact shared Integer.
    SequenceSize {
        /// Sequence-valued operand.
        value: ExpressionId,
    },
    /// Flatten nested sequences in outer then inner occurrence order.
    SequenceFlatten {
        /// Sequence of sequences.
        value: ExpressionId,
    },
    /// Construct an originally verified native union member.
    Union {
        /// Full original member identity, resolved in the retained environment.
        variant: VariantId,
        /// Payload operands in declaration position order.
        positions: Vec<ExpressionId>,
    },
    /// Test one original full native union-member identity.
    UnionIs {
        /// Union-valued operand.
        value: ExpressionId,
        /// Original member identity.
        variant: VariantId,
    },
    /// Project a payload position on its source-admitted active branch.
    UnionPayload {
        /// Union-valued operand.
        value: ExpressionId,
        /// Original active member identity.
        variant: VariantId,
        /// Declared payload position.
        position: usize,
    },
    /// Delegate comparison to the original checked shared equality plan.
    Equality {
        /// Left operand, evaluated first.
        left: ExpressionId,
        /// Right operand.
        right: ExpressionId,
        /// Native checked operator, conversion, enum and unit facts.
        checked: Box<CheckedEquality>,
    },
    /// Select a required position from a canonical tuple value.
    TupleElement {
        /// Tuple-valued expression, evaluated once.
        value: ExpressionId,
        /// Original declared tuple position, not a record member identity.
        position: usize,
    },
    /// Read a required field using its original admitted record member identity.
    RecordField {
        /// Record-valued expression, evaluated once.
        value: ExpressionId,
        /// Original node-owned member, never a physical slot ordinal.
        member: MemberId,
    },
    /// Shared exact integer addition, evaluating left before right.
    IntegerAdd {
        /// Left integer operand.
        left: ExpressionId,
        /// Right integer operand.
        right: ExpressionId,
    },
    /// Shared exact integer subtraction, evaluating left before right.
    IntegerSubtract {
        /// Left integer operand.
        left: ExpressionId,
        /// Right integer operand.
        right: ExpressionId,
    },
    /// Shared exact integer multiplication, evaluating left before right.
    IntegerMultiply {
        /// Left integer operand.
        left: ExpressionId,
        /// Right integer operand.
        right: ExpressionId,
    },
    /// Shared exact integer negation.
    IntegerNegate {
        /// Integer operand, evaluated once.
        value: ExpressionId,
    },
    /// Shared exact integer ordering, evaluating left before right.
    IntegerOrder {
        /// Original shared relation, never a display string.
        operator: OrderingOperator,
        /// Left integer operand.
        left: ExpressionId,
        /// Right integer operand.
        right: ExpressionId,
    },
    /// Ordinary Boolean negation of one canonical Boolean operand.
    BooleanNot {
        /// The evaluated Boolean operand.
        value: ExpressionId,
    },
    /// Ordinary lazy Boolean conjunction, evaluated left before right.
    BooleanAnd {
        /// Left Boolean operand.
        left: ExpressionId,
        /// Right Boolean operand, evaluated only when left is true.
        right: ExpressionId,
    },
    /// Ordinary lazy Boolean disjunction, evaluated left before right.
    BooleanOr {
        /// Left Boolean operand.
        left: ExpressionId,
        /// Right Boolean operand, evaluated only when left is false.
        right: ExpressionId,
    },
    /// A lazy ordinary conditional; only the selected branch is evaluated.
    If {
        /// Boolean condition.
        condition: ExpressionId,
        /// Result when the condition is true.
        when_true: ExpressionId,
        /// Result when the condition is false.
        when_false: ExpressionId,
    },
}

/// A source-keyed expression in the flat executable arena.
pub struct Expression {
    /// Exact admitted source identity.
    pub key: NodeKey,
    /// Child path within that node's body for an inline expression.
    pub body_path: Vec<usize>,
    /// Checked shared result type.
    pub value_type: ValueType,
    /// Executable operation and its resolved operands.
    pub operation: Operation,
}

/// A source-keyed function in the retained executable closure.
pub struct Function {
    /// Exact admitted entry or helper identity.
    pub key: NodeKey,
    /// Parameter types in declaration order.
    pub parameters: Vec<ValueType>,
    /// Checked result type.
    pub result: ValueType,
    /// Root expression in the program's arena.
    pub body: ExpressionId,
}

/// Consumed construction parts of the one owned representation.
///
/// Construction moves these arenas into `Program`; this is not another wire
/// format, a source parser, or a retained mirror of the checked package.
pub struct ProgramParts {
    /// Independently admitted selection and root associations.
    pub layout: Layout,
    /// Shared admitted nominal declarations.
    pub types: TypeEnvironment,
    /// Complete retained function closure.
    pub functions: Vec<Function>,
    /// Complete retained expression closure.
    pub expressions: Vec<Expression>,
}

/// Stable construction refusal category, before any initializer executes.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ProgramRefusalCode {
    /// A required selection or exact premise is absent or out of range.
    InvalidLayout,
    /// Two function keys or two expression locations in one execution context collide.
    DuplicateKey,
    /// A resolved arena address does not exist.
    InvalidReference,
    /// A type or operand does not match its checked declaration.
    TypeMismatch,
    /// An argument belongs to a different function invocation.
    ForeignArgument,
    /// The expression edges contain a cycle rather than a finite expression.
    ExpressionCycle,
    /// A lexical binding is absent, duplicate, sparse or foreign to its function.
    InvalidBinding,
    /// Runtime-owned validation or retained program storage could not be reserved.
    Storage,
    /// A shared type or value-membership walk stopped; its native cause is retained.
    Membership,
}

/// Typed construction refusal with the exact source node when available.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ProgramRefusal {
    /// Stable machine-readable cause.
    pub code: ProgramRefusalCode,
    /// Source node that failed validation.
    pub node: Option<NodeKey>,
    /// Native shared membership failure, including a typed kernel stop.
    pub membership_failure: Option<EnvironmentError>,
    /// Native failure of runtime-owned preparation storage.
    pub storage_failure: Option<Stop>,
}

impl ProgramRefusal {
    pub(super) fn stopped(stop: Stop, node: Option<&NodeKey>) -> Self {
        Self {
            code: ProgramRefusalCode::Membership,
            node: node.cloned(),
            membership_failure: Some(EnvironmentError::Stopped(stop)),
            storage_failure: None,
        }
    }

    pub(super) fn storage_stop(stop: Stop, node: Option<&NodeKey>) -> Self {
        Self {
            code: ProgramRefusalCode::Storage,
            node: node.cloned(),
            membership_failure: None,
            storage_failure: Some(stop),
        }
    }
}

impl fmt::Display for ProgramRefusal {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "monitor program refused: {:?}", self.code)
    }
}

impl core::error::Error for ProgramRefusal {}

/// A checked immutable program retained independently of driver preparation.
pub struct Program {
    pub(super) parts: ProgramParts,
    pub(super) bindings: super::bindings::Bindings,
    pub(super) fields: super::fields::Fields,
    pub(super) construction: super::construction::Construction,
    _storage: StorageLease,
}

pub(super) fn preparation_capacity(node: Option<&NodeKey>) -> ProgramRefusal {
    ProgramRefusal::storage_stop(
        Stop::Physical(PhysicalStop::Capacity {
            requested: Needed::Unrepresentable,
        }),
        node,
    )
}

/// Use the kernel's leased structural order for admitted keys. A lookup never
/// descends through a key again once its sharing address is indexed.
#[implements("interface-002-AC-3", "FR-276-AC-13")]
pub(super) fn preparation_rank(
    table: &NodeRankTable<'_, NodeKey>,
    key: &NodeKey,
    bounds: &Bounds,
) -> Result<usize, ProgramRefusal> {
    bounds
        .poll()
        .map_err(|stop| ProgramRefusal::stopped(stop, Some(key)))?;
    table.rank_index(key).ok_or_else(|| ProgramRefusal {
        code: ProgramRefusalCode::InvalidReference,
        node: Some(key.clone()),
        membership_failure: None,
        storage_failure: None,
    })
}

/// Compare flat occurrence paths or member names with cancellation between
/// elements. Structural NodeKeys use the kernel's rank table instead.
pub(super) fn preparation_order<T: Ord>(
    left: &[T],
    right: &[T],
    bounds: &Bounds,
    node: Option<&NodeKey>,
) -> Result<Ordering, ProgramRefusal> {
    for (left, right) in left.iter().zip(right) {
        bounds
            .poll()
            .map_err(|stop| ProgramRefusal::stopped(stop, node))?;
        let ordering = left.cmp(right);
        if !ordering.is_eq() {
            return Ok(ordering);
        }
    }
    bounds
        .poll()
        .map_err(|stop| ProgramRefusal::stopped(stop, node))?;
    Ok(left.len().cmp(&right.len()))
}

/// Swap `low` with the later `high` without the panicking path of
/// `slice::swap`.
fn exchange<T>(values: &mut [T], low: usize, high: usize) -> Result<(), ProgramRefusal> {
    let (head, tail) = values
        .split_at_mut_checked(high)
        .ok_or_else(|| preparation_capacity(None))?;
    let (Some(left), Some(right)) = (head.get_mut(low), tail.first_mut()) else {
        return Err(preparation_capacity(None));
    };
    core::mem::swap(left, right);
    Ok(())
}

/// Fallible, in-place heapsort over temporary admitted indexes. A stopped
/// comparator exits immediately; the temporary index is never published.
#[implements("interface-002-AC-3", "FR-276-AC-13")]
pub(super) fn preparation_sort<T>(
    values: &mut [T],
    mut compare: impl FnMut(&T, &T) -> Result<Ordering, ProgramRefusal>,
) -> Result<(), ProgramRefusal> {
    fn sift<T>(
        values: &mut [T],
        start: usize,
        end: usize,
        compare: &mut impl FnMut(&T, &T) -> Result<Ordering, ProgramRefusal>,
    ) -> Result<(), ProgramRefusal> {
        let mut root = start;
        while let Some(left) = root
            .checked_mul(2)
            .and_then(|index| index.checked_add(1))
            .filter(|index| *index < end)
        {
            let right = left.checked_add(1).filter(|index| *index < end);
            let mut child = left;
            if let Some(right) = right {
                if compare(
                    values.get(left).ok_or_else(|| preparation_capacity(None))?,
                    values
                        .get(right)
                        .ok_or_else(|| preparation_capacity(None))?,
                )?
                .is_lt()
                {
                    child = right;
                }
            }
            if !compare(
                values.get(root).ok_or_else(|| preparation_capacity(None))?,
                values
                    .get(child)
                    .ok_or_else(|| preparation_capacity(None))?,
            )?
            .is_lt()
            {
                break;
            }
            exchange(values, root, child)?;
            root = child;
        }
        Ok(())
    }
    let count = values.len();
    for root in (0..count.checked_div(2).unwrap_or(0)).rev() {
        sift(values, root, count, &mut compare)?;
    }
    for end in (1..count).rev() {
        exchange(values, 0, end)?;
        sift(values, 0, end, &mut compare)?;
    }
    Ok(())
}

pub(super) fn preparation_search<T>(
    values: &[T],
    mut compare: impl FnMut(&T) -> Result<Ordering, ProgramRefusal>,
) -> Result<Option<usize>, ProgramRefusal> {
    let mut lower = 0_usize;
    let mut upper = values.len();
    while lower < upper {
        let middle = lower.midpoint(upper);
        let value = values
            .get(middle)
            .ok_or_else(|| preparation_capacity(None))?;
        match compare(value)? {
            Ordering::Less => {
                lower = middle
                    .checked_add(1)
                    .ok_or_else(|| preparation_capacity(None))?
            }
            Ordering::Greater => upper = middle,
            Ordering::Equal => return Ok(Some(middle)),
        }
    }
    Ok(None)
}

#[cfg(test)]
mod tests {
    use super::*;
    use filament_exact::{Cancel, CancelCause, StorageClass, ValueLimits};
    use ix_trace_rs::trace;

    #[trace("TC-209", "interface-002-AC-3", "FR-276-AC-13")]
    #[test]
    fn admitted_location_index_orders_duplicates_and_stops_during_sort() {
        let bounds = Bounds::new(
            ValueLimits {
                integer_bits: 64,
                decimal_digits: 64,
                scale_expansion: 64,
                text_input_bytes: 64,
                text_scalars: 64,
                normalized_scalars: 64,
                unit_edges: 64,
                value_occurrences: 64,
            },
            Cancel::new(),
        );
        let storage = StorageBudget::new(StorageClass::Workspace, 4096);
        let compare = |left: &(usize, &[usize]), right: &(usize, &[usize])| {
            bounds
                .poll()
                .map_err(|stop| ProgramRefusal::stopped(stop, None))?;
            let rank = left.0.cmp(&right.0);
            if rank.is_eq() {
                preparation_order(left.1, right.1, &bounds, None)
            } else {
                Ok(rank)
            }
        };
        let fixture: [(usize, &[usize]); 5] =
            [(2, &[1]), (0, &[2]), (2, &[0, 1]), (0, &[2]), (2, &[0])];
        let mut lease = preparation_lease(&storage, None).unwrap();
        let mut values = preparation_vec(fixture.len(), &mut lease, None).unwrap();
        values.extend(fixture);
        preparation_sort(&mut values, compare).unwrap();
        assert_eq!(
            values.as_slice(),
            &[
                (0, &[2][..]),
                (0, &[2][..]),
                (2, &[0][..]),
                (2, &[0, 1][..]),
                (2, &[1][..])
            ]
        );
        assert!(
            matches!(values.windows(2).next(), Some([left, right]) if compare(left, right).unwrap().is_eq())
        );
        values.clear();
        values.extend(fixture);
        let mut comparisons = 0_usize;
        let refusal = preparation_sort(&mut values, |left, right| {
            let order = compare(left, right)?;
            comparisons = comparisons.checked_add(1).unwrap();
            bounds.cancel().cancel(CancelCause::Requested);
            Ok(order)
        })
        .unwrap_err();
        assert_eq!(comparisons, 1);
        assert_eq!(
            refusal.membership_failure,
            Some(EnvironmentError::Stopped(Stop::Cancelled {
                cause: CancelCause::Requested
            }))
        );
        drop(values);
        drop(lease);
        assert_eq!(storage.live(), 0);
    }

    #[trace("TC-200", "FR-276-AC-13", "FR-276-AC-14")]
    #[test]
    fn program_preparation_admits_table_growth_and_reclaims_lease() {
        let short = StorageBudget::new(StorageClass::Workspace, 15);
        let mut short_lease = preparation_lease(&short, None).unwrap();
        let refusal = preparation_vec::<u64>(2, &mut short_lease, None).unwrap_err();
        assert_eq!(
            refusal.storage_failure,
            Some(Stop::Physical(PhysicalStop::WorkspaceLimit {
                class: StorageClass::Workspace,
                bound: 15,
                requested: Needed::Exact(16),
            }))
        );
        assert_eq!(short.live(), 0);
        let storage = StorageBudget::new(StorageClass::Workspace, 16);
        let mut lease = preparation_lease(&storage, None).unwrap();
        let mut table = preparation_vec::<u64>(1, &mut lease, None).unwrap();
        table.push(1);
        assert_eq!(storage.live(), 8);
        let refusal = reserve_preparation(&mut table, &mut lease, 3, None).unwrap_err();
        assert_eq!(refusal.code, ProgramRefusalCode::Storage);
        assert_eq!(
            refusal.storage_failure,
            Some(Stop::Physical(PhysicalStop::WorkspaceLimit {
                class: StorageClass::Workspace,
                bound: 16,
                requested: Needed::Exact(24),
            }))
        );
        assert_eq!(storage.live(), 8);
        assert_eq!(table, [1]);
        reserve_preparation(&mut table, &mut lease, 2, None).unwrap();
        table.push(2);
        assert_eq!(storage.live(), 16);
        drop(table);
        drop(lease);
        assert_eq!(storage.live(), 0);
        assert!(storage.reserve(16).is_ok());
    }

    #[trace("TC-200", "FR-276-AC-13")]
    #[test]
    fn prepared_owner_admits_shared_allocation_and_releases_on_final_drop() {
        type Fixture = (Vec<u64>, StorageLease);
        let owner_bytes = prepared_owner_bytes::<Fixture>().unwrap();
        let required = u64::try_from(owner_bytes).unwrap().checked_add(16).unwrap();
        let too_small =
            StorageBudget::new(StorageClass::Workspace, required.checked_sub(1).unwrap());
        let mut lease = preparation_lease(&too_small, None).unwrap();
        let table = preparation_vec::<u64>(2, &mut lease, None).unwrap();
        let refusal = prepared_owner(lease, |lease| (table, lease)).unwrap_err();
        assert_eq!(
            refusal.storage_failure,
            Some(Stop::Physical(PhysicalStop::WorkspaceLimit {
                class: StorageClass::Workspace,
                bound: too_small.bound(),
                requested: Needed::Exact(required),
            }))
        );
        assert_eq!(too_small.live(), 0);
        let exact = StorageBudget::new(StorageClass::Workspace, required);
        let mut lease = preparation_lease(&exact, None).unwrap();
        let table = preparation_vec::<u64>(2, &mut lease, None).unwrap();
        let owner = prepared_owner(lease, |lease| (table, lease)).unwrap();
        let retained = owner.clone();
        drop(owner);
        assert_eq!(exact.live(), required);
        drop(retained);
        assert_eq!(exact.live(), 0);
    }

    #[trace("TC-200", "FR-276-AC-14")]
    #[test]
    fn program_preparation_capacity_is_distinct_from_budget_refusal() {
        let storage = StorageBudget::new(StorageClass::Workspace, 0);
        let mut lease = preparation_lease(&storage, None).unwrap();
        let refusal = preparation_vec::<u64>(usize::MAX, &mut lease, None).unwrap_err();
        assert_eq!(refusal.code, ProgramRefusalCode::Storage);
        assert_eq!(
            refusal.storage_failure,
            Some(Stop::Physical(PhysicalStop::Capacity {
                requested: Needed::from_size((usize::MAX as u128).saturating_mul(8)),
            }))
        );
        assert_eq!(lease.bytes(), 0);
        assert_eq!(storage.live(), 0);
        let refusal = preparation_allocation(24, None);
        assert_eq!(
            refusal.storage_failure,
            Some(Stop::Physical(PhysicalStop::Allocation {
                requested_bytes: 24
            }))
        );
    }
}

pub(super) fn preparation_lease(
    storage: &StorageBudget,
    node: Option<&NodeKey>,
) -> Result<StorageLease, ProgramRefusal> {
    storage
        .reserve(0)
        .map_err(|stop| ProgramRefusal::storage_stop(stop, node))
}

fn extend_preparation_lease(
    lease: &mut StorageLease,
    bytes: usize,
    node: Option<&NodeKey>,
) -> Result<(), ProgramRefusal> {
    let total = u64::try_from(bytes)
        .ok()
        .and_then(|bytes| lease.bytes().checked_add(bytes))
        .ok_or_else(|| preparation_capacity(node))?;
    lease
        .resize(total)
        .map_err(|stop| ProgramRefusal::storage_stop(stop, node))
}

fn preparation_allocation(bytes: usize, node: Option<&NodeKey>) -> ProgramRefusal {
    ProgramRefusal::storage_stop(
        Stop::Physical(PhysicalStop::Allocation {
            requested_bytes: bytes,
        }),
        node,
    )
}

/// Reserve the full representable vector allocation before asking the allocator.
/// Each lease covers either the retained tables or one temporary validation table.
pub(super) fn reserve_preparation<T>(
    values: &mut Vec<T>,
    lease: &mut StorageLease,
    capacity: usize,
    node: Option<&NodeKey>,
) -> Result<(), ProgramRefusal> {
    if capacity <= values.capacity() {
        return Ok(());
    }
    let layout = AllocationLayout::array::<T>(capacity).map_err(|_| {
        ProgramRefusal::storage_stop(
            Stop::Physical(PhysicalStop::Capacity {
                requested: Needed::from_size(
                    (capacity as u128).saturating_mul(core::mem::size_of::<T>() as u128),
                ),
            }),
            node,
        )
    })?;
    let old = lease.bytes();
    let previous =
        AllocationLayout::array::<T>(values.capacity()).map_err(|_| preparation_capacity(node))?;
    let added = layout
        .size()
        .checked_sub(previous.size())
        .ok_or_else(|| preparation_capacity(node))?;
    extend_preparation_lease(lease, added, node)?;
    let additional = capacity
        .checked_sub(values.len())
        .ok_or_else(|| preparation_capacity(node))?;
    if values.try_reserve_exact(additional).is_err() {
        lease
            .resize(old)
            .map_err(|stop| ProgramRefusal::storage_stop(stop, node))?;
        return Err(preparation_allocation(layout.size(), node));
    }
    Ok(())
}

pub(super) fn preparation_vec<T>(
    count: usize,
    lease: &mut StorageLease,
    node: Option<&NodeKey>,
) -> Result<Vec<T>, ProgramRefusal> {
    let mut values = Vec::new();
    reserve_preparation(&mut values, lease, count, node)?;
    Ok(values)
}

fn prepared_owner_bytes<T>() -> Result<usize, ProgramRefusal> {
    let (layout, _) = AllocationLayout::new::<AtomicUsize>()
        .extend(AllocationLayout::new::<T>())
        .map_err(|_| preparation_capacity(None))?;
    Ok(layout.pad_to_align().size())
}

fn prepared_owner<T>(
    mut lease: StorageLease,
    retain: impl FnOnce(StorageLease) -> T,
) -> Result<ValueArc<T>, ProgramRefusal> {
    let bytes = prepared_owner_bytes::<T>()?;
    extend_preparation_lease(&mut lease, bytes, None)?;
    ValueArc::try_new(retain(lease)).map_err(|_| preparation_allocation(bytes, None))
}

impl Program {
    /// Check the closed executable representation and retain its complete owner.
    ///
    /// Source selection and temporal admission belong to the compiler. This
    /// checks executable integrity without running any entry. The supplied
    /// storage owner covers validation scratch and the newly owned tables.
    #[implements("FR-276-AC-13", "FR-276-AC-14")]
    pub fn try_new(
        parts: ProgramParts,
        bounds: &Bounds,
        storage: &StorageBudget,
    ) -> Result<ValueArc<Self>, ProgramRefusal> {
        bounds
            .poll()
            .map_err(|stop| ProgramRefusal::stopped(stop, None))?;
        super::validation::validate(&parts, bounds, storage)?;
        let mut retained = preparation_lease(storage, None)?;
        let bindings = super::bindings::Bindings::prepare(&parts, bounds, storage, &mut retained)?;
        let fields = super::fields::Fields::prepare(&parts, bounds, storage, &mut retained)?;
        let construction =
            super::construction::Construction::prepare(&parts, bounds, storage, &mut retained)?;
        bounds
            .poll()
            .map_err(|stop| ProgramRefusal::stopped(stop, None))?;
        prepared_owner(retained, |retained| Self {
            parts,
            bindings,
            fields,
            construction,
            _storage: retained,
        })
    }

    /// Inspect the exact retained selection and root premises.
    pub fn layout(&self) -> &Layout {
        &self.parts.layout
    }

    /// Inspect the retained shared declaration environment.
    pub fn types(&self) -> &TypeEnvironment {
        &self.parts.types
    }

    /// Resolve a function address without inventing a replacement function.
    pub fn function(&self, id: FunctionId) -> Option<&Function> {
        self.parts.functions.get(id.0)
    }

    /// Resolve an expression address without inventing a replacement body.
    pub fn expression(&self, id: ExpressionId) -> Option<&Expression> {
        self.parts.expressions.get(id.0)
    }
}
