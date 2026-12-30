//! Shared bounded collection consumer controls.
#![cfg(feature = "exact")]
#[path = "support/bounded.rs"]
mod bounded;
use bounded::{bounds, storage, LIMITS};
use filament_exact::{
    compare_keys_bounded, construct_collection, form_collection, planned_equality, BoundViolation,
    Bounds, Cancel, CancelCause, CardinalityBound, CheckedInvariantCause, CollectionKind,
    CollectionType, Component, ConstructionCause, ConstructionRefusal, Decimal, DecimalType,
    Deferred, Integer, LimitKind, Needed, OptionValue, Outcome, Refusal, RoundingMode,
    SemanticStop, Stop, StorageBudget, StorageClass, Undefined, Value, ValueType,
};
use ix_trace_rs::trace;
use std::cell::Cell;
use std::sync::{Mutex, MutexGuard, PoisonError};

/// The kernel destroys values through one process-wide queue: a drop made while
/// another thread drains it returns before its storage is released. Every test
/// here holds this guard so that `live()` is exact right after a drop.
fn serial() -> MutexGuard<'static, ()> {
    static SERIAL: Mutex<()> = Mutex::new(());
    SERIAL.lock().unwrap_or_else(PoisonError::into_inner)
}

const KINDS: [CollectionKind; 4] = [
    CollectionKind::Sequence,
    CollectionKind::OrderedSet,
    CollectionKind::Set,
    CollectionKind::Bag,
];

fn ty(kind: CollectionKind, bound: Option<CardinalityBound>) -> CollectionType {
    CollectionType::new(
        kind,
        ValueType::Decimal(
            DecimalType::from_bounds(
                Integer::from(-10000_i64),
                Integer::from(10000_i64),
                0,
                3,
                RoundingMode::Exact,
                &bounds(),
            )
            .unwrap()
            .unwrap(),
        ),
        bound,
    )
}

fn decimal(coefficient: i64, scale: u32) -> Value {
    Value::Decimal(Decimal::from_coefficient(Integer::from(coefficient), scale, &bounds()).unwrap())
}

fn input() -> Vec<Value> {
    [(20, 1), (110, 2), (11, 1), (2, 0), (1100, 3)]
        .into_iter()
        .map(|(c, s)| decimal(c, s))
        .collect()
}

fn form(kind: CollectionKind, source: Vec<Value>) -> Value {
    form_collection(&ty(kind, None), source, &bounds(), &storage())
        .completed()
        .expect("admitted collection")
}

fn representations(value: &Value, expected: &[(i64, u32)]) {
    let Value::Collection(collection) = value else {
        panic!("collection")
    };
    assert_eq!(collection.elements().len(), expected.len());
    for (value, (coefficient, scale)) in collection.elements().iter().zip(expected) {
        let Value::Decimal(decimal) = value else {
            panic!("decimal")
        };
        assert_eq!(
            decimal.representation().coefficient(),
            &Integer::from(*coefficient)
        );
        assert_eq!(decimal.representation().scale(), *scale);
    }
}

#[test]
#[trace("FR-008-AC-11")]
fn retained_decimal_representations_and_equality_follow_each_collection_kind() {
    let _serial = serial();
    for (kind, expected, equal) in [
        (
            CollectionKind::Sequence,
            &[(20, 1), (110, 2), (11, 1), (2, 0), (1100, 3)][..],
            false,
        ),
        (CollectionKind::OrderedSet, &[(20, 1), (110, 2)][..], false),
        (CollectionKind::Set, &[(110, 2), (20, 1)][..], true),
        (
            CollectionKind::Bag,
            &[(110, 2), (110, 2), (110, 2), (20, 1), (20, 1)][..],
            true,
        ),
    ] {
        representations(&form(kind, input()), expected);
        assert_eq!(
            compare_keys_bounded(&decimal(20, 1), &decimal(110, 2), &bounds()).unwrap(),
            Some(std::cmp::Ordering::Greater)
        );
        let left = form(kind, vec![decimal(20, 1), decimal(110, 2)]);
        let right = form(kind, vec![decimal(110, 2), decimal(20, 1)]);
        assert_eq!(
            planned_equality(&left, &right, &bounds()),
            Outcome::Completed(equal)
        );
        let Value::Collection(source) = form(kind, input()) else {
            panic!("collection")
        };
        let candidates = source
            .elements()
            .iter()
            .map(|value| {
                let Value::Decimal(value) = value else {
                    panic!("decimal")
                };
                decimal(
                    value.representation().coefficient().to_u64().unwrap() as i64,
                    value.representation().scale(),
                )
            })
            .collect();
        // A further formation takes the first representative of each numeric equality class.
        let target = form(CollectionKind::OrderedSet, candidates);
        let expected = match kind {
            CollectionKind::Set | CollectionKind::Bag => &[(110, 2), (20, 1)][..],
            _ => &[(20, 1), (110, 2)][..],
        };
        representations(&target, expected);
    }
}

#[test]
#[trace("FR-008-AC-3", "FR-008-AC-10")]
fn distinct_member_cardinality_and_semantic_result_limits_are_separate() {
    let _serial = serial();
    for kind in KINDS {
        let count = if matches!(kind, CollectionKind::Set | CollectionKind::OrderedSet) {
            2
        } else {
            5
        };
        let bound = CardinalityBound::new(3, 3).unwrap();
        let failed = form_collection(&ty(kind, Some(bound)), input(), &bounds(), &storage());
        assert!(
            matches!(failed, Outcome::Stopped(Stop::Semantic(SemanticStop::Refused(Refusal::CardinalityOutOfBound {
            violation, kind: actual_kind, count: actual, ..
        }))) if actual_kind == kind && actual == count && violation == if count < 3 {BoundViolation::BelowMinimum} else {BoundViolation::AboveMaximum})
        );
        let exact_count = count + 1;
        let owner = storage();
        let exact = Bounds::new(
            filament_exact::ValueLimits {
                value_occurrences: exact_count,
                ..LIMITS
            },
            Cancel::new(),
        );
        let short = Bounds::new(
            filament_exact::ValueLimits {
                value_occurrences: exact_count - 1,
                ..LIMITS
            },
            Cancel::new(),
        );
        let result = form_collection(
            &ty(kind, Some(CardinalityBound::new(count, count).unwrap())),
            input(),
            &exact,
            &owner,
        );
        let value = result.completed().expect("exact semantic bound");
        assert_eq!(value.occ(&exact).unwrap().to_u64(), Some(exact_count));
        drop(value);
        assert_eq!(owner.live(), 0);
        assert!(matches!(
            form_collection(&ty(kind, None), input(), &short, &owner),
            Outcome::Stopped(Stop::ValueLimit {
                limit: LimitKind::ValueOccurrences,
                ..
            })
        ));
        assert_eq!(owner.live(), 0);
    }
}

#[test]
#[trace("FR-008-AC-3")]
fn type_mismatch_and_deferred_stops_retain_typed_cause_and_skip_later_elements() {
    let _serial = serial();
    for kind in KINDS {
        let mut values = input();
        values[3] = Value::Integer(Integer::one());
        values[4] = Value::Boolean(true);
        assert!(matches!(
            form_collection(&ty(kind, None), values, &bounds(), &storage()),
            Outcome::Stopped(Stop::Semantic(SemanticStop::Construction(
                ConstructionRefusal {
                    component: Component::Element(3),
                    cause: ConstructionCause::TypeMismatch,
                }
            )))
        ));
        for cancel in [false, true] {
            let calls = Cell::new(0);
            let limits = bounds();
            let owner = storage();
            let stops = vec![
                Box::new(|_: &Bounds| {
                    calls.set(1);
                    Outcome::Completed(decimal(20, 1))
                }) as Deferred<'_>,
                Box::new(|bounds: &Bounds| {
                    assert_eq!(calls.get(), 1);
                    calls.set(2);
                    if cancel {
                        bounds.cancel().cancel(CancelCause::Deadline);
                        Outcome::Stopped(Stop::Cancelled {
                            cause: CancelCause::Deadline,
                        })
                    } else {
                        Outcome::Stopped(Stop::Semantic(SemanticStop::Undefined(
                            Undefined::DivisionByZero,
                        )))
                    }
                }),
                Box::new(|_: &Bounds| {
                    calls.set(3);
                    Outcome::Completed(decimal(3, 0))
                }),
            ];
            let result = construct_collection(&ty(kind, None), stops, &limits, &owner);
            let expected = if cancel {
                Stop::Cancelled {
                    cause: CancelCause::Deadline,
                }
            } else {
                Stop::Semantic(SemanticStop::Undefined(Undefined::DivisionByZero))
            };
            assert!(matches!(result, Outcome::Stopped(reason) if reason == expected));
            assert_eq!(calls.get(), 2);
            assert_eq!(owner.live(), 0);
        }
        let wrong: Vec<Deferred<'_>> = vec![Box::new(|_| Outcome::Completed(Value::Boolean(true)))];
        assert!(matches!(
            construct_collection(&ty(kind, None), wrong, &bounds(), &storage()),
            Outcome::Stopped(Stop::Semantic(SemanticStop::Refused(
                Refusal::CheckedInvariant {
                    cause: CheckedInvariantCause::CollectionElementNotAdmitted
                }
            )))
        ));
    }
}

#[test]
#[trace("FR-008-AC-10", "FR-006-AC-3")]
fn collection_storage_denial_is_physical_and_retry_succeeds() {
    let _serial = serial();
    let limits = bounds();
    let owner = StorageBudget::new(StorageClass::Builder, 0);
    let large_input = || {
        std::iter::repeat_with(|| decimal(20, 1))
            .take(32)
            .collect::<Vec<_>>()
    };
    assert!(matches!(
        form_collection(
            &ty(CollectionKind::Sequence, None),
            large_input(),
            &limits,
            &owner
        ),
        Outcome::Stopped(Stop::Physical(
            filament_exact::PhysicalStop::WorkspaceLimit {
                class: StorageClass::Builder,
                bound: 0,
                requested: Needed::Exact(_)
            }
        ))
    ));
    assert_eq!(owner.live(), 0);
    assert!(matches!(
        form_collection(
            &ty(CollectionKind::Sequence, None),
            large_input(),
            &limits,
            &storage()
        ),
        Outcome::Completed(_)
    ));
}

fn option(payload: Option<i64>) -> Value {
    OptionValue::construct(
        ValueType::Integer,
        payload.map(|value| Value::Integer(Integer::from(value))),
        &bounds(),
        &storage(),
    )
    .completed()
    .unwrap()
}

#[test]
#[trace("FR-008-AC-4")]
fn option_keys_rank_none_before_present_and_set_bag_order_is_canonical() {
    let _serial = serial();
    let limits = bounds();
    let owner = storage();
    assert_eq!(
        compare_keys_bounded(&option(None), &option(Some(1)), &limits).unwrap(),
        Some(std::cmp::Ordering::Less)
    );
    for kind in [CollectionKind::Set, CollectionKind::Bag] {
        let element = ValueType::option(ValueType::Integer, &limits, &owner).unwrap();
        let ty = CollectionType::new(kind, element, None);
        let value = form_collection(
            &ty,
            vec![option(Some(2)), option(None), option(Some(1)), option(None)],
            &limits,
            &owner,
        )
        .completed()
        .unwrap();
        let Value::Collection(collection) = value else {
            panic!("collection")
        };
        let count = if kind == CollectionKind::Set { 1 } else { 2 };
        assert!(collection
            .elements()
            .iter()
            .take(count)
            .all(|v| matches!(v,Value::Option(opt) if opt.payload().is_none())));
        assert_eq!(collection.elements().len(), count + 2);
        assert!(
            matches!(collection.elements().get(count), Some(Value::Option(opt)) if matches!(opt.payload(), Some(Value::Integer(v)) if v == &Integer::one()))
        );
    }
}
