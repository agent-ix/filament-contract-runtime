//! The shared value-limit and live storage contract at the runtime dependency.
#![cfg(feature = "exact")]
#[path = "support/bounded.rs"]
mod bounded;
use bounded::{storage, LIMITS};
use filament_exact::{
    evaluate_integer_arithmetic, Bounds, Cancel, CancelCause, Integer, IntegerArithmetic,
    LimitKind, Needed, Outcome, PhysicalStop, Stop, StorageBudget, StorageClass, ValueLimits,
};
use ix_trace_rs::trace;

#[test]
#[trace("TC-016", "FR-006-AC-3")]
fn value_dimensions_have_closed_spellings() {
    let expected = [
        (LimitKind::IntegerBits, "integer_bits"),
        (LimitKind::DecimalDigits, "decimal_digits"),
        (LimitKind::ScaleExpansion, "scale_expansion"),
        (LimitKind::TextInputBytes, "text_input_bytes"),
        (LimitKind::TextScalars, "text_scalars"),
        (LimitKind::NormalizedScalars, "normalized_scalars"),
        (LimitKind::UnitEdges, "unit_edges"),
        (LimitKind::ValueOccurrences, "value_occurrences"),
    ];
    assert_eq!(LimitKind::ALL, expected.map(|(kind, _)| kind));
    for (kind, spelling) in expected {
        assert_eq!(kind.as_str(), spelling);
        assert_eq!(LimitKind::from_code(spelling), Some(kind));
    }
    assert_eq!(LimitKind::from_code("integer_bits "), None);
    assert_eq!(LimitKind::from_code("live_occurrences"), None);
}

#[test]
#[trace("TC-017", "FR-006-AC-3")]
fn actual_result_and_operand_are_checked_against_named_bound() {
    let owner = storage();
    let context = |bits| {
        Bounds::new(
            ValueLimits {
                integer_bits: bits,
                ..LIMITS
            },
            Cancel::new(),
        )
    };
    let a = Integer::from(3_i64);
    let b = Integer::from(3_i64);
    assert_eq!(
        evaluate_integer_arithmetic(
            IntegerArithmetic::Multiply(&a, &b),
            None,
            &context(4),
            &owner
        ),
        Outcome::Completed(Integer::from(9_i64))
    );
    assert!(matches!(
        evaluate_integer_arithmetic(
            IntegerArithmetic::Multiply(&a, &b),
            None,
            &context(3),
            &owner
        ),
        Outcome::Stopped(Stop::ValueLimit {
            limit: LimitKind::IntegerBits,
            bound: 3,
            needed: Needed::Exact(4) | Needed::AtLeast(4)
        })
    ));
    let too_large = Integer::from(8_i64);
    assert!(matches!(
        evaluate_integer_arithmetic(
            IntegerArithmetic::Subtract(&too_large, &too_large),
            None,
            &context(3),
            &owner
        ),
        Outcome::Stopped(Stop::ValueLimit {
            limit: LimitKind::IntegerBits,
            bound: 3,
            ..
        })
    ));
    assert_eq!(
        evaluate_integer_arithmetic(
            IntegerArithmetic::Subtract(&a, &b),
            None,
            &context(2),
            &owner
        ),
        Outcome::Completed(Integer::zero())
    );
}

#[test]
#[trace("TC-017", "FR-006-AC-3", "FR-006-AC-4")]
fn workspace_limit_and_cancel_are_distinct_from_value_limit_and_leases_release() {
    let owner = StorageBudget::new(StorageClass::Workspace, 8);
    let lease = owner.reserve(8).unwrap();
    assert!(matches!(
        owner.reserve(1),
        Err(Stop::Physical(PhysicalStop::WorkspaceLimit {
            class: StorageClass::Workspace,
            bound: 8,
            requested: Needed::Exact(9)
        }))
    ));
    assert_eq!(owner.live(), 8);
    drop(lease);
    assert_eq!(owner.live(), 0);
    let context = Bounds::new(LIMITS, Cancel::new());
    context.cancel().cancel(CancelCause::Deadline);
    assert_eq!(
        evaluate_integer_arithmetic(
            IntegerArithmetic::Negate(&Integer::one()),
            None,
            &context,
            &owner
        ),
        Outcome::Stopped(Stop::Cancelled {
            cause: CancelCause::Deadline
        })
    );
    assert_eq!(owner.live(), 0);
    assert!(owner.reserve(8).is_ok());
}
