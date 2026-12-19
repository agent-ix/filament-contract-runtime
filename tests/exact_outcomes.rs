//! Cancellation at the runtime-owned lazy Boolean boundary.
#![cfg(feature = "exact")]
#[path = "support/bounded.rs"]
mod bounded;
use bounded::{bounds, storage};
use filament_contract_runtime::scalar::{
    evaluate_boolean_short_circuit, ShortCircuitConnective as C,
};
use filament_exact::{CancelCause, Outcome, Stop};
use ix_trace_rs::trace;

#[test]
#[trace("TC-031", "FR-010-AC-1", "FR-010-AC-6")]
fn lazy_connective_observes_cancellation_before_and_after_right_operand() {
    let owner = storage();
    let limits = bounds();
    limits.cancel().cancel(CancelCause::Requested);
    assert_eq!(
        evaluate_boolean_short_circuit(
            C::And,
            true,
            || panic!("cancelled before callback"),
            &limits,
            &owner
        ),
        Outcome::Stopped(Stop::Cancelled {
            cause: CancelCause::Requested
        })
    );
    let limits = bounds();
    assert_eq!(
        evaluate_boolean_short_circuit(
            C::And,
            true,
            || {
                limits.cancel().cancel(CancelCause::Deadline);
                Outcome::Completed(true)
            },
            &limits,
            &owner
        ),
        Outcome::Stopped(Stop::Cancelled {
            cause: CancelCause::Deadline
        })
    );
    assert_eq!(owner.live(), 0);
}
