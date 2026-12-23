//! Lazy Boolean result admission and original stop propagation.
#![cfg(feature = "exact")]
#[path = "support/bounded.rs"]
mod bounded;
use bounded::{bounds, storage, LIMITS};
use filament_contract_runtime::scalar::{
    evaluate_boolean_short_circuit, ShortCircuitConnective as C,
};
use filament_exact::{
    Bounds, Cancel, CancelCause, CheckedInvariantCause, LimitKind, Needed, Outcome, Refusal,
    SemanticStop, Stop, Undefined, ValueLimits,
};
use ix_trace_rs::trace;
use std::cell::Cell;

#[test]
#[trace("TC-032", "FR-011-AC-3", "FR-011-AC-8")]
fn lazy_connective_skips_unselected_operand_and_preserves_selected_stop() {
    let limits = bounds();
    let owner = storage();
    let stops = [
        Stop::Semantic(SemanticStop::Undefined(Undefined::DivisionByZero)),
        Stop::Semantic(SemanticStop::Refused(Refusal::CheckedInvariant {
            cause: CheckedInvariantCause::PackageReentry,
        })),
        Stop::Cancelled {
            cause: CancelCause::Deadline,
        },
        Stop::ValueLimit {
            limit: LimitKind::ValueOccurrences,
            bound: 0,
            needed: Needed::Exact(1),
        },
    ];
    for (c, left, expected) in [
        (C::And, false, false),
        (C::Or, true, true),
        (C::Implies, false, true),
    ] {
        for stop in &stops {
            let ran = Cell::new(false);
            let actual = evaluate_boolean_short_circuit(
                c,
                left,
                || {
                    ran.set(true);
                    Outcome::Stopped(stop.clone())
                },
                &limits,
                &owner,
            );
            assert!(!ran.get());
            assert_eq!(actual, Outcome::Completed(expected));
        }
    }
    for (c, left) in [(C::And, true), (C::Or, false), (C::Implies, true)] {
        for stop in &stops {
            assert_eq!(
                evaluate_boolean_short_circuit(
                    c,
                    left,
                    || Outcome::Stopped(stop.clone()),
                    &limits,
                    &owner
                ),
                Outcome::Stopped(stop.clone())
            );
        }
        for right in [false, true] {
            assert_eq!(
                evaluate_boolean_short_circuit(
                    c,
                    left,
                    || Outcome::Completed(right),
                    &limits,
                    &owner
                ),
                Outcome::Completed(right)
            );
        }
    }
    let zero = Bounds::new(
        ValueLimits {
            value_occurrences: 0,
            ..LIMITS
        },
        Cancel::new(),
    );
    for left in [false, true] {
        let ran = Cell::new(false);
        assert_eq!(
            evaluate_boolean_short_circuit(
                C::And,
                left,
                || {
                    ran.set(true);
                    Outcome::Stopped(Stop::Semantic(SemanticStop::Undefined(
                        Undefined::DivisionByZero,
                    )))
                },
                &zero,
                &owner
            ),
            Outcome::Stopped(Stop::ValueLimit {
                limit: LimitKind::ValueOccurrences,
                bound: 0,
                needed: Needed::Exact(1)
            })
        );
        assert!(
            !ran.get(),
            "left operand must be admitted before right selection"
        );
    }
    assert_eq!(owner.live(), 0);
}
