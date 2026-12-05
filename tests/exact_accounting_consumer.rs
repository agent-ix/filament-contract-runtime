// SPDX-License-Identifier: AGPL-3.0-or-later
//! RT consumer checks for the public exact meter contract.
#![cfg(feature = "exact")]

use filament_exact::{
    evaluate_integer_arithmetic, modulo, Charge, ChargePoint, Incomplete, InjectedDenial, Integer,
    IntegerArithmetic, IntegerDomain, IntegerInterval, LimitKind, Meter, Outcome, Refusal,
    ScalarLimits,
};
use filament_specification::VALUE_ACCOUNTING_LIMIT_KIND_VECTORS;
use ix_trace_rs::trace;
use std::num::NonZeroU64;

#[trace("TC-016", "FR-006-AC-3")]
#[test]
fn consumed_kernel_limit_kinds_match_authoritative_scalar_limits_vocabulary() {
    let vectors: serde_json::Value = serde_json::from_str(VALUE_ACCOUNTING_LIMIT_KIND_VECTORS)
        .expect("QSpec limit-kind vectors are JSON");
    let declared = vectors["limit_kinds"]
        .as_array()
        .expect("QSpec limit kinds are an array");
    let declared: Vec<&str> = declared
        .iter()
        .map(|entry| entry.as_str().expect("QSpec limit kind is a string"))
        .collect();
    let kernel: Vec<&str> = LimitKind::ALL.iter().map(|kind| kind.as_str()).collect();
    assert_eq!(LimitKind::ALL.len(), 11);

    assert_eq!(
        kernel, declared,
        "kernel counters must match ScalarLimitsV1 field order"
    );
    for (&kind, &spelling) in LimitKind::ALL.iter().zip(&declared) {
        assert_eq!(LimitKind::from_code(spelling), Some(kind));
    }

    let undeclared = vectors["undeclared"]
        .as_array()
        .expect("QSpec undeclared spellings are an array");
    assert!(!undeclared.is_empty(), "QSpec has negative spellings");
    for entry in undeclared {
        let spelling = entry.as_str().expect("QSpec negative spelling is a string");
        assert!(
            !declared.contains(&spelling),
            "negative spelling {spelling:?} is declared"
        );
        assert_eq!(
            LimitKind::from_code(spelling),
            None,
            "{spelling:?} must be refused"
        );
    }
}

const UNLIMITED: ScalarLimits = ScalarLimits {
    integer_bits: u64::MAX,
    decimal_digits: u64::MAX,
    scale_expansion: u64::MAX,
    text_input_bytes: u64::MAX,
    text_scalars: u64::MAX,
    normalized_scalars: u64::MAX,
    unit_edges: u64::MAX,
    value_occurrences: u64::MAX,
    work_units: u64::MAX,
    result_units: u64::MAX,
    projection_bytes: u64::MAX,
};

/// The point labels these public meter requests; this test checks aggregation,
/// independent of a particular scalar operation's charge schedule.
const POINT: ChargePoint = ChargePoint::IntegerArithmeticOperands;

#[trace("TC-017", "FR-006-AC-3")]
#[test]
fn integer_multiplication_denies_130_bits_after_admitting_65_bit_operands() {
    let operand = Integer::one().shifted_left(64);
    let mut meter = Meter::new(ScalarLimits {
        integer_bits: 128,
        ..UNLIMITED
    });

    let outcome = evaluate_integer_arithmetic(
        IntegerArithmetic::Multiply(&operand, &operand),
        None,
        &mut meter,
    );

    assert_eq!(
        outcome,
        Outcome::Incomplete(Incomplete {
            limit_kind: LimitKind::IntegerBits,
            limit: 128,
            consumed: 65,
            next_charge: Integer::from(130_i64),
            charge_point: ChargePoint::IntegerArithmeticArithmetic,
        })
    );
    assert_eq!(meter.consumed(LimitKind::IntegerBits), 65);
    assert_eq!(meter.consumed(LimitKind::ValueOccurrences), 2);
    assert_eq!(meter.consumed(LimitKind::WorkUnits), 1);
    assert_eq!(meter.consumed(LimitKind::ResultUnits), 0);
    assert_eq!(meter.admission_count(), 1);
    let admitted = meter.admitted_charges();
    assert_eq!(admitted.len(), 1);
    assert_eq!(admitted[0].point, ChargePoint::IntegerArithmeticOperands);
    assert_eq!(admitted[0].integer_bits, Some(65));
}

#[trace("TC-017", "FR-006-AC-3")]
#[test]
fn consumed_size_counters_keep_high_water_while_work_and_results_accumulate() {
    for kind in LimitKind::ALL {
        if kind.is_cumulative() {
            continue;
        }
        let mut meter = Meter::new(UNLIMITED);
        meter.charge(Charge::new(POINT).size(kind, 7)).unwrap();
        meter.charge(Charge::new(POINT).size(kind, 3)).unwrap();
        meter.charge(Charge::new(POINT).size(kind, 9)).unwrap();
        meter.charge(Charge::new(POINT).size(kind, 4)).unwrap();
        assert_eq!(meter.consumed(kind), 9, "{kind:?} must keep its maximum");
        assert_eq!(meter.consumed(LimitKind::WorkUnits), 4);
        assert_eq!(meter.admission_count(), 4);
    }

    let mut meter = Meter::new(UNLIMITED);
    for (work, results) in [(2_i64, 1_u64), (3, 2), (1, 1)] {
        meter
            .charge(
                Charge::new(POINT)
                    .work(Integer::from(work))
                    .results(results),
            )
            .unwrap();
    }
    assert_eq!(meter.consumed(LimitKind::WorkUnits), 6);
    assert_eq!(meter.consumed(LimitKind::ResultUnits), 4);
    assert_eq!(meter.admission_count(), 3);
}

#[trace("TC-017", "FR-006-AC-3")]
#[test]
fn first_short_counter_uses_field_order_and_exact_denied_amount() {
    let mut meter = Meter::new(ScalarLimits {
        integer_bits: 128,
        value_occurrences: 1,
        work_units: 2,
        result_units: 0,
        ..UNLIMITED
    });
    meter
        .charge(Charge::new(POINT).size(LimitKind::IntegerBits, 65))
        .unwrap();

    let before = LimitKind::ALL.map(|kind| meter.consumed(kind));
    let denied = meter.charge(
        Charge::new(POINT)
            .size(LimitKind::ValueOccurrences, 2)
            .size(LimitKind::IntegerBits, 129)
            .work(Integer::from(2_i64))
            .results(1),
    );
    assert_eq!(
        denied,
        Err(Incomplete {
            limit_kind: LimitKind::IntegerBits,
            limit: 128,
            consumed: 65,
            next_charge: Integer::from(129_i64),
            charge_point: POINT,
        })
    );
    assert_eq!(LimitKind::ALL.map(|kind| meter.consumed(kind)), before);
    assert_eq!(meter.admission_count(), 1);

    let denied = meter.charge(
        Charge::new(POINT)
            .size(LimitKind::ValueOccurrences, 2)
            .size(LimitKind::IntegerBits, 128),
    );
    assert_eq!(
        denied,
        Err(Incomplete {
            limit_kind: LimitKind::ValueOccurrences,
            limit: 1,
            consumed: 0,
            next_charge: Integer::from(2_i64),
            charge_point: POINT,
        })
    );
    assert_eq!(LimitKind::ALL.map(|kind| meter.consumed(kind)), before);
    assert_eq!(meter.admission_count(), 1);

    let denied = meter.charge(Charge::new(POINT).work(Integer::from(2_i64)).results(1));
    assert_eq!(
        denied,
        Err(Incomplete {
            limit_kind: LimitKind::WorkUnits,
            limit: 2,
            consumed: 1,
            next_charge: Integer::from(2_i64),
            charge_point: POINT,
        })
    );
    assert_eq!(LimitKind::ALL.map(|kind| meter.consumed(kind)), before);

    let denied = meter.charge(Charge::new(POINT).results(1));
    assert_eq!(
        denied,
        Err(Incomplete {
            limit_kind: LimitKind::ResultUnits,
            limit: 0,
            consumed: 0,
            next_charge: Integer::from(1_i64),
            charge_point: POINT,
        })
    );
    assert_eq!(LimitKind::ALL.map(|kind| meter.consumed(kind)), before);
    assert_eq!(meter.admission_count(), 1);
}

#[trace("TC-017", "FR-006-AC-3")]
#[test]
fn out_of_domain_modulo_refuses_before_result_retention() {
    let interval = IntegerInterval::new(Integer::from(0_i64), Integer::from(1_i64)).unwrap();
    let domain = IntegerDomain::Bounded(interval.clone());
    let mut meter = Meter::new(UNLIMITED);
    let outcome = modulo(
        &Integer::from(-7_i64),
        &Integer::from(3_i64),
        &domain,
        &mut meter,
    );

    assert_eq!(
        outcome,
        Outcome::Refused(Refusal::ModuloOutOfDomain {
            domain: Box::new(interval),
        })
    );
    assert_eq!(meter.consumed(LimitKind::ResultUnits), 0);
    assert_eq!(
        meter
            .admitted_charges()
            .iter()
            .map(|charge| charge.point)
            .collect::<Vec<_>>(),
        [
            ChargePoint::IntegerModulusOperands,
            ChargePoint::IntegerModulusArithmetic,
            ChargePoint::IntegerModulusDomain,
        ]
    );
}

#[trace("TC-017", "FR-006-AC-4")]
#[test]
fn every_named_charge_point_can_be_denied_without_mutating_meter() {
    for point in ChargePoint::ALL {
        let mut meter = Meter::new(UNLIMITED).with_injected_denial(InjectedDenial {
            point,
            occurrence: NonZeroU64::MIN,
        });
        let before_counters = LimitKind::ALL.map(|kind| meter.consumed(kind));
        let before_admissions = meter.admission_count();
        let before_log = meter.admitted_charges().to_vec();
        let denial = meter.charge(Charge::new(point).results(1));
        assert_eq!(
            denial,
            Err(Incomplete {
                limit_kind: LimitKind::WorkUnits,
                limit: 0,
                consumed: 0,
                next_charge: Integer::one(),
                charge_point: point,
            }),
            "{point:?}"
        );
        assert_eq!(
            LimitKind::ALL.map(|kind| meter.consumed(kind)),
            before_counters,
            "{point:?} changed counters"
        );
        assert_eq!(meter.admission_count(), before_admissions, "{point:?}");
        assert_eq!(meter.admitted_charges(), before_log, "{point:?}");
    }
}

#[trace("TC-017", "FR-006-AC-3", "FR-006-AC-4")]
#[test]
fn charge_log_truncation_preserves_counters_and_late_denials() {
    const CAPACITY: usize = 4096;
    let point = ChargePoint::FunctionCall;
    let mut meter = Meter::new(UNLIMITED);
    for _ in 0..CAPACITY {
        meter.charge(Charge::new(point)).unwrap();
    }
    assert_eq!(meter.admitted_charges().len(), CAPACITY);
    assert!(!meter.charge_log_truncated());
    meter.charge(Charge::new(point)).unwrap();
    assert_eq!(meter.admitted_charges().len(), CAPACITY);
    assert!(meter.charge_log_truncated());
    assert_eq!(meter.admission_count(), (CAPACITY + 1) as u64);
    assert_eq!(meter.consumed(LimitKind::WorkUnits), (CAPACITY + 1) as u64);

    let mut meter = meter.with_injected_denial(InjectedDenial {
        point,
        occurrence: NonZeroU64::MIN,
    });
    let before_counters = LimitKind::ALL.map(|kind| meter.consumed(kind));
    let before_admissions = meter.admission_count();
    let before_log_len = meter.admitted_charges().len();
    let before_truncated = meter.charge_log_truncated();
    assert_eq!(
        meter.charge(Charge::new(point)),
        Err(Incomplete {
            limit_kind: LimitKind::WorkUnits,
            limit: (CAPACITY + 1) as u64,
            consumed: (CAPACITY + 1) as u64,
            next_charge: Integer::one(),
            charge_point: point,
        })
    );
    assert_eq!(
        LimitKind::ALL.map(|kind| meter.consumed(kind)),
        before_counters
    );
    assert_eq!(meter.admission_count(), before_admissions);
    assert_eq!(meter.admitted_charges().len(), before_log_len);
    assert_eq!(meter.charge_log_truncated(), before_truncated);
}
