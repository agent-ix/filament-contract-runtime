// SPDX-License-Identifier: AGPL-3.0-or-later
//! Direct type boundary controls for the resolved exact kernel.
//!
//! ```compile_fail,E0624
//! use filament_exact::{Integer, NonZeroInteger};
//! let one = Integer::from(1_i64);
//! one.exact_div(NonZeroInteger::try_from(&one).unwrap());
//! ```
//!
//! ```compile_fail,E0624
//! use filament_exact::{Integer, NonZeroInteger};
//! let one = Integer::from(1_i64);
//! one.div_rem_truncating(NonZeroInteger::try_from(&one).unwrap());
//! ```
//!
//! ```compile_fail,E0624
//! use filament_exact::{Integer, NonZeroInteger};
//! let one = Integer::from(1_i64);
//! one.div_mod_floor(NonZeroInteger::try_from(&one).unwrap());
//! ```

//!
//! A real public fault cause is importable from the same resolved carrier:
//!
//! ```
//! use filament_exact::CheckedInvariantCause::UnknownCheckedFunction;
//! let _ = UnknownCheckedFunction;
//! ```
//!
//! The final carrier has no depth-exhaustion fault. Importing the name rather
//! than constructing it makes this independent of any historical payload:
//!
//! ```compile_fail,E0432
//! #[allow(unused_imports)]
//! use filament_exact::CheckedInvariantCause::CallDepthExceeded;
//! ```

#![forbid(unsafe_code)]

#[cfg(test)]
mod tests {
    use filament_exact::{
        divide, modulo, Bounds, Cancel, DivisionMember, DivisionProfile, Integer, IntegerDomain,
        NonZeroInteger, Outcome, PhysicalStop, SemanticStop, Stop, StorageBudget, StorageClass,
        Undefined, Value, ValueLimits, ZeroDivisor,
    };
    use ix_trace_rs::trace;

    // The positive carrier control and paired negative doctest are executed
    // by the existing MSRV kernel API gate, alongside the runtime cause tests.
    #[trace("FR-278-AC-1")]
    #[test]
    fn the_resolved_fault_carrier_has_the_public_function_cause() {
        let cause = filament_exact::CheckedInvariantCause::UnknownCheckedFunction;
        assert!(matches!(
            cause,
            filament_exact::CheckedInvariantCause::UnknownCheckedFunction
        ));
    }

    #[trace("FR-006-AC-3", "TC-017")]
    #[test]
    fn owned_native_leaf_copy_keeps_its_storage_until_drop() {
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
        let owner = StorageBudget::new(StorageClass::Retained, 64 * 1024);
        let fixtures = StorageBudget::new(StorageClass::Retained, 64 * 1024);
        let zero = StorageBudget::new(StorageClass::Retained, 0);
        for input in [
            Value::bytes(&[1, 2, 3], &bounds, &fixtures).unwrap(),
            Value::string("abc", &bounds, &fixtures).unwrap(),
        ] {
            assert!(matches!(
                input.checked_copy(&bounds, &zero),
                Err(Stop::Physical(PhysicalStop::WorkspaceLimit {
                    class: StorageClass::Retained,
                    ..
                }))
            ));
            assert_eq!(zero.live(), 0);
            let copied: Value = input.checked_copy(&bounds, &owner).unwrap();
            assert!(owner.live() > 0);
            match &copied {
                Value::Bytes(bytes) => assert_eq!(bytes.as_slice(), [1, 2, 3]),
                Value::String(string) => assert_eq!(string.as_str(), "abc"),
                _ => panic!("owned copy changed leaf kind"),
            }
            drop(copied);
            assert_eq!(owner.live(), 0);
        }
    }

    #[trace("NFR-002-AC-10", "TC-206")]
    #[test]
    fn public_bounded_division_preserves_zero_divisor_refusal_and_values() {
        let zero = Integer::zero();
        assert_eq!(NonZeroInteger::try_from(&zero), Err(ZeroDivisor));
        let ten = Integer::from(10_i64);
        let three = Integer::from(3_i64);
        assert!(NonZeroInteger::try_from(&three).is_ok());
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
        let storage = StorageBudget::new(StorageClass::Workspace, 64 * 1024);
        let domain = IntegerDomain::Mathematical;
        let stopped = Outcome::Stopped(Stop::Semantic(SemanticStop::Undefined(
            Undefined::DivisionByZero,
        )));
        for profile in [
            DivisionProfile::Truncating,
            DivisionProfile::Floor,
            DivisionProfile::Euclidean,
        ] {
            for (member, expected) in [
                (DivisionMember::Quotient, 3_i64),
                (DivisionMember::Remainder, 1_i64),
            ] {
                assert_eq!(
                    divide(profile, member, &ten, &zero, &domain, &bounds, &storage),
                    stopped
                );
                assert_eq!(
                    divide(profile, member, &ten, &three, &domain, &bounds, &storage),
                    Outcome::Completed(Integer::from(expected))
                );
            }
        }
        assert_eq!(modulo(&ten, &zero, &domain, &bounds, &storage), stopped);
        assert_eq!(
            modulo(&ten, &three, &domain, &bounds, &storage),
            Outcome::Completed(Integer::one())
        );
    }
}
