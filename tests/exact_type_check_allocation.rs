// SPDX-License-Identifier: AGPL-3.0-or-later
//! Real allocator denials and identity-free semantic controls at RT's exact
//! declared-type consumers. Producer-admitted monitor controls belong to the linked integration leg.
#![cfg(feature = "exact")]

use filament_contract_runtime::exact::{
    Body, BodyStep, CheckCause, CheckMode, CheckedPackage, CheckingLimits, Frame,
    FunctionDeclaration, Origin, PackageDeclarations,
};
use filament_exact::{
    CollectionKind, CollectionType, FloatType, IeeeWidth, IllTypedCause, Needed, Outcome,
    PhysicalStop, Stop, StorageClass, Value, ValueType,
};
use filament_semantic_value::declaration::{TypeCheckError, TypeEnvironment};
use fsv_failing_allocator::{arm, disarm, FailingAllocator};
use ix_trace_rs::trace;

#[global_allocator]
static ALLOCATOR: FailingAllocator = FailingAllocator;

fn body() -> Body {
    Body::new(0, |_| {
        |_: &Frame<'_, '_>, _: Option<Value>| {
            BodyStep::Return(Outcome::Completed(Value::Boolean(true)))
        }
    })
}

#[path = "support/bounded.rs"]
mod bounded;
use bounded::{bounds, storage};

#[trace("TC-194", "FR-273-AC-9", "FR-006-AC-3")]
#[test]
fn real_scheduler_allocation_failure_reclaims_the_owner_and_allows_retry() {
    use filament_semantic_value::object_closure::ObjectClosure;
    use std::{cell::Cell, rc::Rc};
    let factory_calls = Rc::new(Cell::new(0));
    let observed = Rc::clone(&factory_calls);
    let mut input = declarations(false);
    input.functions[0].body = Body::new(0, move |_| {
        observed.set(observed.get() + 1);
        let state = Rc::clone(&observed);
        move |_: &Frame<'_, '_>, _: Option<Value>| {
            assert!(state.get() > 0);
            BodyStep::Return(Outcome::Completed(Value::Boolean(true)))
        }
    });
    let limits = bounds();
    let owner = storage();
    let package = input
        .check(
            CheckMode::Linked,
            CheckingLimits::default(),
            &limits,
            &owner,
        )
        .unwrap();
    let objects = ObjectClosure::default();
    for fail_after in [0, 1] {
        arm(fail_after);
        let result = package.call("identity", vec![], &objects, &limits, &owner);
        let denied = disarm();
        let result = result.unwrap();
        let Outcome::Stopped(Stop::Physical(PhysicalStop::Allocation { requested_bytes })) =
            result.outcome
        else {
            panic!("expected physical allocation stop");
        };
        assert_request(requested_bytes, denied);
        assert_eq!(owner.live(), 0);
        assert_eq!(factory_calls.get(), fail_after);
    }
    assert!(matches!(
        package
            .call("identity", vec![], &objects, &limits, &owner)
            .unwrap()
            .outcome,
        Outcome::Completed(Value::Boolean(true))
    ));
    assert_eq!(owner.live(), 0);
}

fn declarations(parameter: bool) -> PackageDeclarations {
    PackageDeclarations {
        types: TypeEnvironment::default(),
        functions: vec![FunctionDeclaration {
            name: "identity".into(),
            parameters: if parameter {
                vec![(String::new(), ValueType::Boolean)]
            } else {
                vec![]
            },
            result: ValueType::Boolean,
            body: body(),
            measure_discharged: true,
            ieee_requirements: vec![],
            integer_division_consumers: vec![],
        }],
    }
}

fn checked() -> CheckedPackage {
    match declarations(false).check(
        CheckMode::Linked,
        CheckingLimits::default(),
        &bounds(),
        &storage(),
    ) {
        Ok(package) => package,
        Err(refusals) => panic!("valid package refused: {refusals:?}"),
    }
}

fn assert_request(requested_bytes: usize, denied: Option<usize>) {
    assert!(requested_bytes > 0);
    assert_eq!(denied, Some(requested_bytes));
}

#[trace("TC-194", "FR-273-AC-14")]
#[test]
fn package_parameter_and_result_denials_preserve_native_request_then_retry() {
    for parameter in [true, false] {
        let input = declarations(parameter);
        // Duplicate-name diagnostic preparation reserves twice; the refusal
        // vector and its nonempty source name are prepared before the owner walk.
        let limits = bounds();
        let owner = storage();
        arm(4);
        let result = input.check(
            CheckMode::Linked,
            CheckingLimits::default(),
            &limits,
            &owner,
        );
        let denied = disarm();
        let refusals = match result {
            Err(refusals) => refusals,
            Ok(_) => panic!("denied type walk published a package"),
        };
        assert_eq!(refusals.len(), 1);
        assert_eq!(
            refusals[0].location.origin,
            Origin::Body {
                function: "identity".into(),
                index: 0
            }
        );
        assert!(refusals[0].location.path.is_empty());
        let CheckCause::TypeCheck(TypeCheckError::Stopped(Stop::Physical(
            PhysicalStop::Allocation {
                requested_bytes: request,
            },
        ))) = refusals[0].cause
        else {
            panic!("native reservation became semantic: {:?}", refusals[0]);
        };
        assert_request(request, denied);
        assert!(declarations(parameter)
            .check(
                CheckMode::Linked,
                CheckingLimits::default(),
                &bounds(),
                &storage()
            )
            .is_ok());
    }
}

#[trace("TC-194", "FR-273-AC-14")]
#[test]
fn expression_parameter_and_result_denials_preserve_native_request_then_retry() {
    let package = checked();
    for parameter in [true, false] {
        let parameters = if parameter {
            vec![(String::new(), ValueType::Boolean)]
        } else {
            vec![]
        };
        let root = body();
        let limits = bounds();
        let owner = storage();
        arm(0);
        let result =
            package.check_expression(parameters, ValueType::Boolean, root, &limits, &owner);
        let denied = disarm();
        let refusal = match result {
            Err(refusal) => refusal,
            Ok(_) => panic!("denied type walk published an expression"),
        };
        assert_eq!(refusal.location.origin, Origin::Expression);
        assert!(refusal.location.path.is_empty());
        let CheckCause::TypeCheck(TypeCheckError::Stopped(Stop::Physical(
            PhysicalStop::Allocation {
                requested_bytes: request,
            },
        ))) = refusal.cause
        else {
            panic!("native failure became semantic: {refusal:?}");
        };
        assert_request(request, denied);
        let parameters = if parameter {
            vec![(String::new(), ValueType::Boolean)]
        } else {
            vec![]
        };
        assert!(package
            .check_expression(
                parameters,
                ValueType::Boolean,
                body(),
                &bounds(),
                &storage()
            )
            .is_ok());
    }
}

#[trace("TC-194", "FR-273-AC-14")]
#[test]
fn exact_native_projection_retains_class_unit_and_amount() {
    for stop in [
        Stop::Physical(PhysicalStop::Allocation {
            requested_bytes: 19,
        }),
        Stop::Physical(PhysicalStop::Capacity {
            requested: Needed::Unrepresentable,
        }),
        Stop::Physical(PhysicalStop::WorkspaceLimit {
            class: StorageClass::Workspace,
            bound: 17,
            requested: Needed::Exact(18),
        }),
        Stop::Physical(PhysicalStop::WorkspaceLimit {
            class: StorageClass::Pending,
            bound: 17,
            requested: Needed::AtLeast(23),
        }),
    ] {
        let error = TypeCheckError::Stopped(stop);
        arm(0);
        let projected = CheckCause::from(error.clone());
        let denied = disarm();
        assert_eq!(denied, None);
        assert_eq!(projected, CheckCause::TypeCheck(error));
    }
}

fn sequence(value_type: ValueType) -> ValueType {
    ValueType::collection(
        CollectionType::new(CollectionKind::Sequence, value_type, None),
        &bounds(),
        &storage(),
    )
    .unwrap()
}

#[trace("TC-194", "FR-273-AC-14")]
#[test]
fn exact_semantic_refusals_keep_cause_location_and_declaration_order() {
    let mut input = declarations(true);
    input.functions[0].parameters[0].1 =
        ValueType::option(ValueType::Population(None), &bounds(), &storage()).unwrap();
    input.functions[0].result = ValueType::Population(None);
    input.functions[0].measure_discharged = false;
    let mut second = declarations(false).functions.remove(0);
    second.name = "second".into();
    second.result = ValueType::Population(None);
    input.functions.push(second);
    let refusals = match input.check(
        CheckMode::Linked,
        CheckingLimits::default(),
        &bounds(),
        &storage(),
    ) {
        Err(refusals) => refusals,
        Ok(_) => panic!("semantically invalid package admitted"),
    };
    assert_eq!(
        refusals.iter().map(|r| r.cause.clone()).collect::<Vec<_>>(),
        vec![
            CheckCause::IllTyped(IllTypedCause::OperatorIneligible),
            CheckCause::IllTyped(IllTypedCause::OperatorIneligible),
            CheckCause::UndischargedMeasure,
            CheckCause::IllTyped(IllTypedCause::OperatorIneligible),
        ]
    );
    for (position, refusal) in refusals.into_iter().enumerate() {
        assert_eq!(
            refusal.location.origin,
            Origin::Body {
                function: if position < 3 {
                    "identity".into()
                } else {
                    "second".into()
                },
                index: usize::from(position >= 3)
            }
        );
        assert!(refusal.location.path.is_empty());
    }
    let package = checked();
    for (parameters, result, expected) in [
        (
            vec![(
                "x".into(),
                ValueType::option(ValueType::Population(None), &bounds(), &storage()).unwrap(),
            )],
            ValueType::Population(None),
            IllTypedCause::OperatorIneligible,
        ),
        (
            vec![],
            ValueType::Population(None),
            IllTypedCause::OperatorIneligible,
        ),
    ] {
        let refusal =
            match package.check_expression(parameters, result, body(), &bounds(), &storage()) {
                Err(refusal) => refusal,
                Ok(_) => panic!("semantically invalid expression admitted"),
            };
        assert_eq!(refusal.cause, CheckCause::IllTyped(expected));
        assert_eq!(refusal.location.origin, Origin::Expression);
        assert!(refusal.location.path.is_empty());
    }
}

fn ieee_collection(kind: CollectionKind) -> ValueType {
    ValueType::collection(
        CollectionType::new(
            kind,
            ValueType::option(
                ValueType::Float(FloatType::exact(IeeeWidth::Binary64)),
                &bounds(),
                &storage(),
            )
            .unwrap(),
            None,
        ),
        &bounds(),
        &storage(),
    )
    .unwrap()
}

#[trace("TC-194", "FR-273-AC-14")]
#[test]
fn nested_declared_types_and_ieee_sets_and_bags_keep_semantic_parity() {
    let nested = ValueType::option(
        sequence(ValueType::option(ValueType::Boolean, &bounds(), &storage()).unwrap()),
        &bounds(),
        &storage(),
    )
    .unwrap();
    let mut input = declarations(true);
    input.functions[0].parameters[0].1 = nested.checked_copy(&bounds(), &storage()).unwrap();
    input.functions[0].result = nested.checked_copy(&bounds(), &storage()).unwrap();
    assert!(input
        .check(
            CheckMode::Linked,
            CheckingLimits::default(),
            &bounds(),
            &storage()
        )
        .is_ok());
    let package = checked();
    assert!(package
        .check_expression(
            vec![(
                "nested".into(),
                nested.checked_copy(&bounds(), &storage()).unwrap()
            )],
            nested.checked_copy(&bounds(), &storage()).unwrap(),
            body(),
            &bounds(),
            &storage()
        )
        .is_ok());

    // Standard FR-149 admits IEEE leaves under every collection kind;
    // filament-semantic-value PR #105 implements that membership boundary.
    for kind in [
        CollectionKind::Set,
        CollectionKind::Bag,
        CollectionKind::OrderedSet,
    ] {
        let value_type = ieee_collection(kind);
        for parameter in [true, false] {
            let mut input = declarations(parameter);
            if parameter {
                input.functions[0].parameters[0].1 =
                    value_type.checked_copy(&bounds(), &storage()).unwrap();
            } else {
                input.functions[0].result = value_type.checked_copy(&bounds(), &storage()).unwrap();
            }
            assert!(input
                .check(
                    CheckMode::Linked,
                    CheckingLimits::default(),
                    &bounds(),
                    &storage()
                )
                .is_ok());
            let (parameters, result) = if parameter {
                (
                    vec![(
                        "ieee".into(),
                        value_type.checked_copy(&bounds(), &storage()).unwrap(),
                    )],
                    nested.checked_copy(&bounds(), &storage()).unwrap(),
                )
            } else {
                (
                    vec![(
                        "nested".into(),
                        nested.checked_copy(&bounds(), &storage()).unwrap(),
                    )],
                    value_type.checked_copy(&bounds(), &storage()).unwrap(),
                )
            };
            assert!(package
                .check_expression(parameters, result, body(), &bounds(), &storage())
                .is_ok());
        }
    }

    let value_type =
        ValueType::option(sequence(ValueType::Population(None)), &bounds(), &storage()).unwrap();
    let expected = IllTypedCause::OperatorIneligible;
    for parameter in [true, false] {
        let mut input = declarations(parameter);
        if parameter {
            input.functions[0].parameters[0].1 =
                value_type.checked_copy(&bounds(), &storage()).unwrap();
        } else {
            input.functions[0].result = value_type.checked_copy(&bounds(), &storage()).unwrap();
        }
        let refusals = match input.check(
            CheckMode::Linked,
            CheckingLimits::default(),
            &bounds(),
            &storage(),
        ) {
            Err(refusals) => refusals,
            Ok(_) => panic!("ineligible nested type admitted"),
        };
        assert_eq!(refusals.len(), 1);
        assert_eq!(refusals[0].cause, CheckCause::IllTyped(expected));
        assert_eq!(
            refusals[0].location.origin,
            Origin::Body {
                function: "identity".into(),
                index: 0
            }
        );
        assert!(refusals[0].location.path.is_empty());
        let (parameters, result) = if parameter {
            (
                vec![(
                    "nested".into(),
                    value_type.checked_copy(&bounds(), &storage()).unwrap(),
                )],
                nested.checked_copy(&bounds(), &storage()).unwrap(),
            )
        } else {
            (
                vec![(
                    "nested".into(),
                    nested.checked_copy(&bounds(), &storage()).unwrap(),
                )],
                value_type.checked_copy(&bounds(), &storage()).unwrap(),
            )
        };
        let refusal =
            match package.check_expression(parameters, result, body(), &bounds(), &storage()) {
                Err(refusal) => refusal,
                Ok(_) => panic!("ineligible nested expression type admitted"),
            };
        assert_eq!(refusal.cause, CheckCause::IllTyped(expected));
        assert_eq!(refusal.location.origin, Origin::Expression);
        assert!(refusal.location.path.is_empty());
    }
}

#[trace("TC-194", "FR-273-AC-14")]
#[test]
fn nested_population_refusals_keep_order_among_admitted_ieee_types() {
    let population =
        ValueType::option(sequence(ValueType::Population(None)), &bounds(), &storage()).unwrap();
    let set = ieee_collection(CollectionKind::Set);
    let bag = ieee_collection(CollectionKind::Bag);
    let mut input = declarations(true);
    input.functions[0].parameters = vec![
        (
            "population".into(),
            population.checked_copy(&bounds(), &storage()).unwrap(),
        ),
        (
            "ieee".into(),
            set.checked_copy(&bounds(), &storage()).unwrap(),
        ),
    ];
    input.functions[0].result = bag.checked_copy(&bounds(), &storage()).unwrap();
    input.functions[0].measure_discharged = false;
    let refusals = match input.check(
        CheckMode::Linked,
        CheckingLimits::default(),
        &bounds(),
        &storage(),
    ) {
        Err(refusals) => refusals,
        Ok(_) => panic!("invalid declarations admitted"),
    };
    assert_eq!(
        refusals.iter().map(|r| r.cause.clone()).collect::<Vec<_>>(),
        vec![
            CheckCause::IllTyped(IllTypedCause::OperatorIneligible),
            CheckCause::UndischargedMeasure
        ]
    );
    for refusal in refusals {
        assert_eq!(
            refusal.location.origin,
            Origin::Body {
                function: "identity".into(),
                index: 0
            }
        );
        assert!(refusal.location.path.is_empty());
    }
    let package = checked();
    for (parameters, result, expected) in [
        (
            vec![
                (
                    "population".into(),
                    population.checked_copy(&bounds(), &storage()).unwrap(),
                ),
                (
                    "ieee".into(),
                    set.checked_copy(&bounds(), &storage()).unwrap(),
                ),
            ],
            bag.checked_copy(&bounds(), &storage()).unwrap(),
            IllTypedCause::OperatorIneligible,
        ),
        (
            vec![("ieee".into(), set)],
            population,
            IllTypedCause::OperatorIneligible,
        ),
    ] {
        let refusal =
            match package.check_expression(parameters, result, body(), &bounds(), &storage()) {
                Err(refusal) => refusal,
                Ok(_) => panic!("invalid expression admitted"),
            };
        assert_eq!(refusal.cause, CheckCause::IllTyped(expected));
        assert_eq!(refusal.location.origin, Origin::Expression);
        assert!(refusal.location.path.is_empty());
    }
}
