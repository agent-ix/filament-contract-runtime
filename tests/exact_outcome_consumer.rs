//! Typed kernel outcomes forwarded by the runtime's lazy Boolean operator.
#![cfg(feature = "exact")]
#[path = "support/bounded.rs"]
mod bounded;
use bounded::{bounds, storage, LIMITS};
use filament_contract_runtime::scalar::{evaluate_boolean_short_circuit, ShortCircuitConnective};
use filament_exact::{
    Bounds, Cancel, CancelCause, CheckedInvariantCause, LimitKind, Needed, Outcome, PhysicalStop,
    Refusal, SemanticStop, Stop, Undefined, ValueLimits,
};
use filament_semantic_value::{semantic_node::IDENTITY_LIMITS, unit::UnitGraph};
use ix_trace_rs::trace;
use std::collections::BTreeMap;

#[test]
#[trace("TC-016", "FR-006-AC-1")]
fn completed_false_is_distinct_from_every_stop_family() {
    let limits = bounds();
    let owner = storage();
    let false_value = evaluate_boolean_short_circuit(
        ShortCircuitConnective::And,
        false,
        || panic!("short circuit"),
        &limits,
        &owner,
    );
    let true_value = evaluate_boolean_short_circuit(
        ShortCircuitConnective::Or,
        true,
        || panic!("short circuit"),
        &limits,
        &owner,
    );
    assert_eq!(false_value, Outcome::Completed(false));
    assert_eq!(true_value, Outcome::Completed(true));
    let stops = [
        Stop::Semantic(SemanticStop::Undefined(Undefined::DivisionByZero)),
        Stop::Semantic(SemanticStop::Refused(Refusal::CheckedInvariant {
            cause: CheckedInvariantCause::ForeignCheckedExpression,
        })),
        Stop::ValueLimit {
            limit: LimitKind::ValueOccurrences,
            bound: 0,
            needed: Needed::Exact(1),
        },
        Stop::Cancelled {
            cause: CancelCause::Requested,
        },
        Stop::Physical(PhysicalStop::Allocation {
            requested_bytes: 32,
        }),
    ];
    for stop in stops {
        let result = evaluate_boolean_short_circuit(
            ShortCircuitConnective::And,
            true,
            || Outcome::Stopped(stop.clone()),
            &limits,
            &owner,
        );
        assert_ne!(result, false_value);
        assert_ne!(result, true_value);
        assert_eq!(result, Outcome::Stopped(stop));
        assert_eq!(result.completed(), None);
    }
    let zero = Bounds::new(
        ValueLimits {
            value_occurrences: 0,
            ..LIMITS
        },
        Cancel::new(),
    );
    assert_eq!(
        evaluate_boolean_short_circuit(
            ShortCircuitConnective::And,
            false,
            || panic!("short circuit"),
            &zero,
            &owner
        ),
        Outcome::Stopped(Stop::ValueLimit {
            limit: LimitKind::ValueOccurrences,
            bound: 0,
            needed: Needed::Exact(1)
        })
    );
}

#[test]
#[trace("TC-016", "FR-006-AC-1")]
fn bounded_quantity_refusal_keeps_owner_payload_when_forwarded() {
    use filament_exact::{
        admit_quantity_result, Integer, Quantity, QuantityResultInterval, Rational,
    };
    let limits = bounds();
    let owner = storage();
    let graph =
        UnitGraph::from_checked_nodes(&BTreeMap::new(), &BTreeMap::new(), &limits, &owner).unwrap();
    let compound = graph.compound_unit(&[], &limits, &owner).unwrap();
    let unit = || {
        compound
            .id(IDENTITY_LIMITS, &limits, &owner)
            .unwrap()
            .unwrap()
    };
    let ratio =
        |n| Rational::from_parts(&Integer::from(n), &Integer::one(), &limits, &owner).unwrap();
    let target = QuantityResultInterval::new(unit(), ratio(0_i64), ratio(1_i64));
    let result = admit_quantity_result(
        Quantity::new(ratio(2_i64), unit()),
        &target,
        &limits,
        &owner,
    )
    .unwrap();
    let Outcome::Stopped(Stop::Semantic(SemanticStop::Refused(
        reason @ Refusal::BoundedQuantityOutOfDomain { .. },
    ))) = result
    else {
        panic!("outside target must refuse");
    };
    let Refusal::BoundedQuantityOutOfDomain { target: retained } = &reason else {
        unreachable!()
    };
    assert_eq!(&**retained, &target);
    let stop = Stop::Semantic(SemanticStop::Refused(reason));
    assert_eq!(
        evaluate_boolean_short_circuit(
            ShortCircuitConnective::And,
            true,
            || Outcome::Stopped(stop.clone()),
            &limits,
            &owner
        ),
        Outcome::Stopped(stop)
    );
}
