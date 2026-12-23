//! FR-007 exact rounding, division and Euclidean `mod` through the public kernel API.
//!
//! IEEE exceptional, rational membership, and decimal normalization cases are kernel-owned.
#![cfg(feature = "exact")]

use filament_exact::{
    divide, evaluate_decimal, modulo, Decimal, DecimalOperation, DecimalType, DivisionMember,
    DivisionProfile, InexactTarget, Integer, IntegerDomain, IntegerInterval, Outcome, Rational,
    Refusal, RoundingMode, SemanticStop, Stop,
};
use ix_trace_rs::trace;

#[path = "support/bounded.rs"]
mod bounded;
use bounded::{bounds, storage};

fn int(value: i128) -> Integer {
    Integer::from(value)
}

fn ratio(numerator: i128, denominator: i128) -> Rational {
    Rational::from_parts(&int(numerator), &int(denominator), &bounds(), &storage()).unwrap()
}

fn int_domain(lower: i128, upper: i128) -> IntegerDomain {
    IntegerDomain::Bounded(
        IntegerInterval::construct(int(lower), int(upper), &bounds(), &storage()).unwrap(),
    )
}

fn decimal_target(mode: RoundingMode) -> DecimalType {
    DecimalType::from_bounds(int(-100), int(100), 0, 0, mode, &bounds(), &storage())
        .unwrap()
        .unwrap()
}

fn decimal_divide(
    numerator: i128,
    denominator: i128,
    mode: RoundingMode,
) -> Outcome<filament_exact::DecimalResult> {
    let left = Decimal::from_coefficient(int(numerator), 0, &bounds(), &storage()).unwrap();
    let right = Decimal::from_coefficient(int(denominator), 0, &bounds(), &storage()).unwrap();
    evaluate_decimal(
        DecimalOperation::Divide(&left, &right),
        &decimal_target(mode),
        &bounds(),
        &storage(),
    )
}

#[trace("TC-034", "FR-007-AC-8")]
#[test]
fn tc_034_rounding_modes_select_signed_tie_neighbours() {
    assert_eq!(RoundingMode::ALL.len(), 6);
    // Columns follow the exhaustive mode match below: Exact, TowardZero,
    // TowardPositive, TowardNegative, NearestEven, NearestAway.
    let cases = [
        (1, [None, Some(0), Some(1), Some(0), Some(0), Some(1)]),
        (-1, [None, Some(0), Some(0), Some(-1), Some(0), Some(-1)]),
        (3, [None, Some(1), Some(2), Some(1), Some(2), Some(2)]),
        (-3, [None, Some(-1), Some(-1), Some(-2), Some(-2), Some(-2)]),
    ];
    for mode in RoundingMode::ALL {
        let column = match mode {
            RoundingMode::Exact => 0,
            RoundingMode::TowardZero => 1,
            RoundingMode::TowardPositive => 2,
            RoundingMode::TowardNegative => 3,
            RoundingMode::NearestEven => 4,
            RoundingMode::NearestAway => 5,
        };
        for (numerator, expected) in cases {
            let Some(expected) = expected[column] else {
                assert!(
                    matches!(decimal_divide(numerator, 2, mode), Outcome::Stopped(Stop::Semantic(SemanticStop::Refused(Refusal::InexactDecimal { target: InexactTarget::Decimal(target) }))) if *target == decimal_target(mode))
                );
                continue;
            };
            let result = decimal_divide(numerator, 2, mode)
                .completed()
                .expect("rounded tie");
            assert_eq!(
                result.value().representation().coefficient(),
                &int(expected),
                "{mode:?}, {numerator}"
            );
        }
    }
}

#[trace("TC-034", "FR-007-AC-8")]
#[test]
fn tc_034_rounding_mode_spellings_and_default() {
    assert_eq!(RoundingMode::ALL.len(), 6);
    assert_eq!(RoundingMode::default(), RoundingMode::Exact);
    for mode in RoundingMode::ALL {
        let spelling = match mode {
            RoundingMode::Exact => "exact",
            RoundingMode::TowardZero => "toward-zero",
            RoundingMode::TowardPositive => "toward-positive",
            RoundingMode::TowardNegative => "toward-negative",
            RoundingMode::NearestEven => "nearest-even",
            RoundingMode::NearestAway => "nearest-away",
        };
        assert_eq!(mode.as_str(), spelling);
        assert_eq!(RoundingMode::from_code(spelling), Some(mode));
    }
}

#[trace("TC-034", "FR-007-AC-15")]
#[test]
fn tc_034_division_rounds_by_quotient_sign_and_records_exact_loss() {
    for (a, b, mode, coefficient, exact) in [
        (-1, -3, RoundingMode::TowardZero, 0, ratio(1, 3)),
        (1, -3, RoundingMode::TowardZero, 0, ratio(-1, 3)),
        (-1, -2, RoundingMode::NearestAway, 1, ratio(1, 2)),
    ] {
        let result = decimal_divide(a, b, mode)
            .completed()
            .expect("rounded quotient");
        assert_eq!(
            result.value().representation().coefficient(),
            &int(coefficient)
        );
        assert_eq!(
            result
                .loss()
                .expect("inexact quotient")
                .exact(&bounds(), &storage())
                .unwrap(),
            exact
        );
    }
}

#[trace("TC-034", "FR-007-AC-18")]
#[test]
fn tc_034_modulo_is_euclidean_in_all_sign_quadrants_and_refuses_outside_domain() {
    let domain = int_domain(0, 2);
    for (a, b, expected) in [(7, 3, 1), (-7, 3, 2), (7, -3, 1), (-7, -3, 2)] {
        assert_eq!(
            modulo(&int(a), &int(b), &domain, &bounds(), &storage()),
            Outcome::Completed(int(expected)),
        );
    }
    let refused = int_domain(0, 1);
    assert!(
        matches!(modulo(&int(-7), &int(3), &refused, &bounds(), &storage()), Outcome::Stopped(Stop::Semantic(SemanticStop::Refused(Refusal::ModuloOutOfDomain { domain }))) if domain.lower() == &int(0) && domain.upper() == &int(1))
    );
}

#[trace("TC-034", "FR-007-AC-19")]
#[test]
fn tc_034_division_profiles_admit_only_exposed_member() {
    assert_eq!(DivisionProfile::ALL.len(), 3);
    for profile in DivisionProfile::ALL {
        // A new profile variant must fail this exhaustive match at compile time.
        match profile {
            DivisionProfile::Truncating | DivisionProfile::Floor | DivisionProfile::Euclidean => {}
        }
        for (member, a, b, lower, upper, expected) in [
            (DivisionMember::Quotient, 10, 5, 1, 10, Some(2)),
            (DivisionMember::Remainder, -10, -1, -10, 5, Some(0)),
            (DivisionMember::Quotient, -10, -1, -10, 5, None),
            (DivisionMember::Remainder, 9, 10, 0, 5, None),
        ] {
            let domain = int_domain(lower, upper);
            let result = divide(
                profile,
                member,
                &int(a),
                &int(b),
                &domain,
                &bounds(),
                &storage(),
            );
            if let Some(expected) = expected {
                assert_eq!(result, Outcome::Completed(int(expected)));
            } else {
                assert!(
                    matches!(result, Outcome::Stopped(Stop::Semantic(SemanticStop::Refused(
                    Refusal::DivisionOutOfDomain { domain, member: actual }
                ))) if actual == member && domain.lower() == &int(lower) && domain.upper() == &int(upper))
                );
            }
        }
    }
}
